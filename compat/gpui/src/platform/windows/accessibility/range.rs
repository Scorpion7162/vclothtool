use super::*;
use std::{ops::Range, sync::Mutex};
use unicode_segmentation::UnicodeSegmentation;
use windows::{
    Win32::{
        Globalization::{FIND_FROMEND, FIND_FROMSTART, FindStringOrdinal},
        System::Variant::VT_UNKNOWN,
    },
    core::Ref,
};

#[implement(ITextRangeProvider)]
struct TextRange {
    child: IRawElementProviderSimple,
    tree: Arc<RwLock<Tree>>,
    serial: u64,
    bytes: Mutex<Range<usize>>,
}

pub(super) fn make(
    child: IRawElementProviderSimple,
    tree: Arc<RwLock<Tree>>,
    serial: u64,
    range: Range<usize>,
) -> ITextRangeProvider {
    TextRange {
        child,
        tree,
        serial,
        bytes: Mutex::new(range),
    }
    .into()
}

fn endpoint(range: &Range<usize>, which: TextPatternRangeEndpoint) -> Result<usize> {
    if which == TextPatternRangeEndpoint_Start {
        Ok(range.start)
    } else if which == TextPatternRangeEndpoint_End {
        Ok(range.end)
    } else {
        Err(E_INVALIDARG.into())
    }
}

// Crossing the other endpoint collapses the range at the new position.
fn moved(range: Range<usize>, which: TextPatternRangeEndpoint, to: usize) -> Result<Range<usize>> {
    if which == TextPatternRangeEndpoint_Start {
        Ok(to..range.end.max(to))
    } else if which == TextPatternRangeEndpoint_End {
        Ok(range.start.min(to)..to)
    } else {
        Err(E_INVALIDARG.into())
    }
}

// Keep filenames together as in the editor. A word includes trailing space.
// Unsupported units use the next larger unit (format to word, page to document).
#[allow(non_upper_case_globals)]
fn boundaries(text: &str, unit: TextUnit) -> Result<Vec<usize>> {
    let mut stops = vec![0];
    match unit {
        TextUnit_Character => stops.extend(text.grapheme_indices(true).skip(1).map(|(i, _)| i)),
        TextUnit_Format | TextUnit_Word => {
            let mut space = false;
            for (i, cluster) in text.grapheme_indices(true) {
                let whitespace = cluster.starts_with(char::is_whitespace);
                if space && !whitespace {
                    stops.push(i);
                }
                space = whitespace;
            }
        }
        TextUnit_Line | TextUnit_Paragraph => {
            stops.extend(text.match_indices('\n').map(|(i, _)| i + 1))
        }
        TextUnit_Page | TextUnit_Document => {}
        _ => return Err(E_INVALIDARG.into()),
    }
    if stops.last() != Some(&text.len()) {
        stops.push(text.len());
    }
    Ok(stops)
}

// A caret can move all the way to the end. A nonempty range needs one unit
// remaining at its destination. Clamp before counting, even for i32::MIN.
fn advance(stops: &[usize], start: usize, count: i32, expand: bool) -> (Range<usize>, i32) {
    let last = stops.len() - 1;
    let width = usize::from(expand && last != 0);
    let from = if !expand && count < 0 {
        stops.partition_point(|&p| p < start)
    } else {
        stops.partition_point(|&p| p <= start) - 1
    }
    .min(last - width);
    let to = from.saturating_add_signed(count as isize).min(last - width);
    (
        stops[to]..stops[to + width],
        (to as isize - from as isize) as i32,
    )
}

impl TextRange_Impl {
    fn stops(&self, text: &str, unit: TextUnit) -> Result<Vec<usize>> {
        if unit == TextUnit_Line {
            let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
            let node = tree.node(self.serial)?;
            // Use the shaped visual rows only when they describe this exact snapshot.
            if node.value.as_ref().map(crate::SharedString::as_str) == Some(text)
                && !node.text_rows.is_empty()
            {
                let mut starts = vec![0];
                for row in &node.text_rows {
                    if row.start > starts[starts.len() - 1] && text.is_char_boundary(row.start) {
                        starts.push(row.start);
                    }
                }
                if starts.last() != Some(&text.len()) {
                    starts.push(text.len());
                }
                return Ok(starts);
            }
        }
        boundaries(text, unit)
    }

    fn snapshot(&self) -> Result<(crate::SharedString, Range<usize>)> {
        let text = self
            .tree
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .node(self.serial)?
            .value
            .clone()
            .ok_or_else(unavailable)?;
        let mut bytes = self.bytes.lock().unwrap_or_else(|e| e.into_inner());
        // The editor might have replaced a long value with a shorter one,
        // or a multi-byte character may now straddle an old endpoint.
        bytes.start = text.floor_char_boundary(bytes.start.min(text.len()));
        bytes.end = text.floor_char_boundary(bytes.end.min(text.len()));
        Ok((text, bytes.clone()))
    }

    fn store(&self, bytes: Range<usize>) {
        *self.bytes.lock().unwrap_or_else(|e| e.into_inner()) = bytes;
    }

    fn sibling(&self, bytes: Range<usize>) -> ITextRangeProvider {
        make(self.child.clone(), self.tree.clone(), self.serial, bytes)
    }

    fn target(&self, other: Ref<'_, ITextRangeProvider>) -> Result<Range<usize>> {
        let range = other
            .ok()?
            .cast_object_ref::<TextRange>()
            .map_err(|_| Error::from(E_INVALIDARG))?;
        if range.serial != self.serial || !Arc::ptr_eq(&self.tree, &range.tree) {
            return Err(E_INVALIDARG.into());
        }
        Ok(range.snapshot()?.1)
    }
}

impl ITextRangeProvider_Impl for TextRange_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        Ok(self.sibling(self.snapshot()?.1))
    }

    fn Compare(&self, other: Ref<'_, ITextRangeProvider>) -> Result<BOOL> {
        Ok((self.snapshot()?.1 == self.target(other)?).into())
    }

    fn CompareEndpoints(
        &self,
        which: TextPatternRangeEndpoint,
        other: Ref<'_, ITextRangeProvider>,
        target: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        let a = endpoint(&self.snapshot()?.1, which)?;
        let b = endpoint(&self.target(other)?, target)?;
        Ok(a.cmp(&b) as i32)
    }

    fn ExpandToEnclosingUnit(&self, unit: TextUnit) -> Result<()> {
        let (text, bytes) = self.snapshot()?;
        self.store(advance(&self.stops(&text, unit)?, bytes.start, 0, true).0);
        Ok(())
    }

    fn FindAttribute(
        &self,
        id: UIA_TEXTATTRIBUTE_ID,
        value: &VARIANT,
        _: BOOL,
    ) -> Result<ITextRangeProvider> {
        if (id == UIA_IsReadOnlyAttributeId || id == UIA_IsHiddenAttributeId)
            && bool::try_from(&self.GetAttributeValue(id)?)? == bool::try_from(value)?
        {
            self.Clone()
        } else {
            Err(Error::empty())
        }
    }

    fn FindText(
        &self,
        needle: &BSTR,
        backward: BOOL,
        ignore_case: BOOL,
    ) -> Result<ITextRangeProvider> {
        let (text, bytes) = self.snapshot()?;
        let haystack: Vec<u16> = text[bytes.clone()].encode_utf16().collect();
        if needle.is_empty() || needle.len() > haystack.len() || haystack.len() > i32::MAX as usize
        {
            return Err(Error::empty());
        }
        let direction = if backward.as_bool() {
            FIND_FROMEND
        } else {
            FIND_FROMSTART
        };
        let offset =
            unsafe { FindStringOrdinal(direction, &haystack, needle, ignore_case.as_bool()) };
        if offset < 0 {
            return Err(Error::empty());
        }
        let offset = offset as usize;
        // Convert the actual match, since case folding can change UTF-8 length.
        let byte_len = |s: &[u16]| -> Result<usize> {
            char::decode_utf16(s.iter().copied()).try_fold(0, |n, ch| {
                Ok(n + ch.map_err(|_| Error::from(E_INVALIDARG))?.len_utf8())
            })
        };
        let start = bytes.start + byte_len(&haystack[..offset])?;
        let end = start + byte_len(&haystack[offset..offset + needle.len()])?;
        Ok(self.sibling(start..end))
    }

    fn GetAttributeValue(&self, id: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        let writable = self
            .tree
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .node(self.serial)?
            .writable;
        if id == UIA_IsReadOnlyAttributeId {
            Ok(VARIANT::from(!writable))
        } else if id == UIA_IsHiddenAttributeId {
            Ok(VARIANT::from(false))
        } else {
            Ok(VARIANT::from(unsafe { UiaGetReservedNotSupportedValue()? }))
        }
    }

    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        let (_, bytes) = self.snapshot()?;
        range_bounds(&self.child, bytes.start, bytes.end)
    }

    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        self.snapshot()?;
        Ok(self.child.clone())
    }

    fn GetText(&self, max: i32) -> Result<BSTR> {
        let (text, bytes) = self.snapshot()?;
        let slice = &text[bytes];
        if max < -1 {
            return Err(E_INVALIDARG.into());
        }
        if max == -1 || max as usize >= slice.len() {
            return Ok(BSTR::from(slice));
        }
        let mut left = max as usize;
        for (index, ch) in slice.char_indices() {
            if ch.len_utf16() > left {
                return Ok(BSTR::from(&slice[..index]));
            }
            left -= ch.len_utf16();
        }
        Ok(BSTR::from(slice))
    }

    fn Move(&self, unit: TextUnit, count: i32) -> Result<i32> {
        let (text, bytes) = self.snapshot()?;
        if count == 0 {
            return Ok(0);
        }
        let (new, moved) = advance(
            &self.stops(&text, unit)?,
            bytes.start,
            count,
            !bytes.is_empty(),
        );
        self.store(new);
        Ok(moved)
    }

    fn MoveEndpointByUnit(
        &self,
        which: TextPatternRangeEndpoint,
        unit: TextUnit,
        count: i32,
    ) -> Result<i32> {
        let (text, bytes) = self.snapshot()?;
        let start = endpoint(&bytes, which)?;
        if count == 0 {
            return Ok(0);
        }
        let (new, steps) = advance(&self.stops(&text, unit)?, start, count, false);
        self.store(moved(bytes, which, new.start)?);
        Ok(steps)
    }

    fn MoveEndpointByRange(
        &self,
        which: TextPatternRangeEndpoint,
        other: Ref<'_, ITextRangeProvider>,
        target: TextPatternRangeEndpoint,
    ) -> Result<()> {
        let to = endpoint(&self.target(other)?, target)?;
        self.store(moved(self.snapshot()?.1, which, to)?);
        Ok(())
    }

    fn Select(&self) -> Result<()> {
        let (text, bytes) = self.snapshot()?;
        // FindText can match just the base of an accented character. Never
        // leave its combining marks behind when replacing that selection.
        let stops = boundaries(&text, TextUnit_Character)?;
        let start = stops[stops.partition_point(|&at| at <= bytes.start) - 1];
        let end = if bytes.is_empty() {
            start
        } else {
            stops[stops.partition_point(|&at| at < bytes.end)]
        };
        request_selection(&self.child, text, start, end, None)
    }

    fn AddToSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn ScrollIntoView(&self, top: BOOL) -> Result<()> {
        let (text, range) = self.snapshot()?;
        request_selection(
            &self.child,
            text,
            range.start,
            range.end,
            Some(top.as_bool()),
        )
    }

    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        self.snapshot()?;
        let empty = unsafe { SafeArrayCreateVector(VT_UNKNOWN, 0, 0) };
        if empty.is_null() {
            Err(E_OUTOFMEMORY.into())
        } else {
            Ok(empty)
        }
    }
}

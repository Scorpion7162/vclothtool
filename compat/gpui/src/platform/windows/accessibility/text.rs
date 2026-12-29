use super::*;
use std::ops::Range;
use windows::{
    Win32::System::Variant::{VT_R8, VT_UNKNOWN},
    core::Ref,
};

fn ranges(items: impl ExactSizeIterator<Item = ITextRangeProvider>) -> Result<*mut SAFEARRAY> {
    unsafe {
        let array = SafeArrayCreateVector(VT_UNKNOWN, 0, items.len() as u32);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        // VT_UNKNOWN takes the interface pointer directly and retains a reference.
        for (i, range) in items.enumerate() {
            if let Err(e) = SafeArrayPutElement(array, &(i as i32), range.as_raw()) {
                let _ = SafeArrayDestroy(array);
                return Err(e);
            }
        }
        Ok(array)
    }
}

pub(super) fn request_selection(
    child: &IRawElementProviderSimple,
    text: crate::SharedString,
    anchor: usize,
    caret: usize,
    scroll_to_top: Option<bool>,
) -> Result<()> {
    let target = child.cast_object_ref::<Child>()?;
    if scroll_to_top.is_some() {
        let node = target.control()?;
        if !node.multiline {
            if node.value.as_ref() != Some(&text) {
                return Err(unavailable());
            }
            return if text.is_empty()
                || node
                    .visible_text
                    .iter()
                    .any(|r| r.start <= anchor && caret <= r.end)
            {
                Ok(())
            } else {
                Err(E_NOTIMPL.into())
            };
        }
    }
    target.enqueue(
        false,
        None,
        Some(crate::AccessibleSelection {
            text,
            anchor,
            caret,
            scroll_to_top,
        }),
    )
}

pub(super) fn range_bounds(
    child: &IRawElementProviderSimple,
    start: usize,
    end: usize,
) -> Result<*mut SAFEARRAY> {
    let child = child.cast_object_ref::<Child>()?;
    let offset = origin(child.hwnd)?;
    let tree = child.tree.read().unwrap_or_else(|e| e.into_inner());
    let node = tree.node(child.serial)?;
    let bounds = rectangle(node, tree.scale, offset);
    let mut values = Vec::new();
    let mut append = |interval: Range<usize>, positions: &[(usize, crate::Pixels)], top, height| {
        let from = start.max(interval.start);
        let to = end.min(interval.end);
        if from > to || (from == to && start != end) {
            return;
        }
        let x = |at: usize| {
            positions
                .iter()
                .min_by_key(|p| p.0.abs_diff(at))
                .map(|p| offset.x as f64 + f64::from(f32::from(p.1) * tree.scale))
        };
        if let Some((a, b)) = x(from).zip(x(to)) {
            let right = bounds.left + bounds.width;
            let left = a.min(b).clamp(bounds.left, (right - 1.).max(bounds.left));
            let width = (a - b).abs().max(1.).min(right - left);
            values.extend([left, top, width, height]);
        }
    };
    if !node.text_rows.is_empty() {
        let end_of_row = node.caret_at_row_end && node.selection.is_some_and(|(_, c)| c == start);
        let caret_row = if start != end {
            None
        } else {
            let contains = |row: &crate::AccessibleTextRow| {
                let p = &node.text_positions[row.positions.clone()];
                p.first()
                    .zip(p.last())
                    .is_some_and(|(a, b)| (a.0..=b.0).contains(&start))
            };
            if end_of_row {
                node.text_rows.iter().position(contains)
            } else {
                node.text_rows.iter().rposition(contains)
            }
        };
        for (index, row) in node.text_rows.iter().enumerate() {
            if start == end && caret_row != Some(index) {
                continue;
            }
            let positions = &node.text_positions[row.positions.clone()];
            if let (Some(first), Some(last)) = (positions.first(), positions.last()) {
                let top = offset.y as f64 + f64::from(f32::from(row.bounds.top()) * tree.scale);
                let height = f64::from(f32::from(row.bounds.size.height) * tree.scale);
                append(first.0..last.0, positions, top, height);
            }
        }
    } else if node.value.as_ref().is_some_and(|v| v.is_empty()) {
        append(0..0, &node.text_positions, bounds.top, bounds.height);
    } else {
        for interval in &node.visible_text {
            append(
                interval.clone(),
                &node.text_positions,
                bounds.top,
                bounds.height,
            );
        }
    }
    drop(tree);
    unsafe {
        let array = SafeArrayCreateVector(VT_R8, 0, values.len() as u32);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for (i, v) in values.iter().enumerate() {
            if let Err(e) = SafeArrayPutElement(array, &(i as i32), std::ptr::from_ref(v).cast()) {
                let _ = SafeArrayDestroy(array);
                return Err(e);
            }
        }
        Ok(array)
    }
}

impl Child_Impl {
    fn text_range(&self, bytes: Range<usize>) -> ITextRangeProvider {
        range::make(self.to_interface(), self.tree.clone(), self.serial, bytes)
    }
}

impl ITextProvider_Impl for Child_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let (anchor, caret) = self.control()?.selection.ok_or_else(unavailable)?;
        ranges(std::iter::once(
            self.text_range(anchor.min(caret)..anchor.max(caret)),
        ))
    }

    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        let mut node = self.control()?;
        if node.visible_text.is_empty() && node.value.as_ref().is_some_and(|v| v.is_empty()) {
            node.visible_text.push(0..0);
        }
        ranges(node.visible_text.into_iter().map(|r| self.text_range(r)))
    }

    fn RangeFromChild(&self, _: Ref<'_, IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        Err(E_INVALIDARG.into())
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(E_INVALIDARG.into());
        }
        let offset = origin(self.hwnd)?;
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        let node = tree.node(self.serial)?;
        let x = (point.x - offset.x as f64) / f64::from(tree.scale);
        let distance = |p: crate::Pixels| (f64::from(f32::from(p)) - x).abs();
        let y = (point.y - offset.y as f64) / f64::from(tree.scale);
        let positions = node
            .text_rows
            .iter()
            .filter(|row| !row.positions.is_empty())
            .min_by(|a, b| {
                let distance = |row: &crate::AccessibleTextRow| {
                    let top = f64::from(f32::from(row.bounds.top()));
                    let bottom = f64::from(f32::from(row.bounds.bottom()));
                    (y - y.clamp(top, bottom)).abs()
                };
                distance(a).total_cmp(&distance(b))
            })
            .map_or(node.text_positions.as_slice(), |row| {
                &node.text_positions[row.positions.clone()]
            });
        let at = positions
            .iter()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
            .map_or(0, |p| p.0);
        Ok(self.text_range(at..at))
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        let text = self.control()?.value.ok_or_else(unavailable)?;
        Ok(self.text_range(0..text.len()))
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        self.control()?.selection.ok_or_else(unavailable)?;
        Ok(SupportedTextSelection_Single)
    }
}

impl ITextProvider2_Impl for Child_Impl {
    fn RangeFromAnnotation(
        &self,
        _: Ref<'_, IRawElementProviderSimple>,
    ) -> Result<ITextRangeProvider> {
        Err(E_INVALIDARG.into())
    }

    fn GetCaretRange(&self, active: *mut BOOL) -> Result<ITextRangeProvider> {
        if active.is_null() {
            return Err(E_POINTER.into());
        }
        let node = self.control()?;
        let (_, caret) = node.selection.ok_or_else(unavailable)?;
        unsafe {
            active.write((node.typing && !node.disabled && enabled(self.hwnd)).into());
        }
        Ok(self.text_range(caret..caret))
    }
}

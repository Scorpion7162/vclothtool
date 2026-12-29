mod range;
mod text;
use std::sync::{Arc, RwLock};
use text::{range_bounds, request_selection};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
            Variant::{VARIANT, VT_I4},
        },
        UI::Accessibility::*,
    },
    core::{BSTR, Error, IUnknown, IUnknownImpl, Result, implement},
};

// UI Automation can query a provider on a different thread. Never enter GPUI or
// retain a view from a COM callback. The snapshot belongs to this HWND only.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Provider {
    hwnd: isize,
    tree: Arc<RwLock<Tree>>,
    status: Arc<RwLock<String>>,
    help: &'static str,
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        // UIA expects S_OK with a null interface for unsupported patterns.
        Err(Error::empty())
    }

    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_ItemStatusPropertyId => VARIANT::from(
                self.status
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_str(),
            ),
            UIA_HelpTextPropertyId => VARIANT::from(self.help),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as _)) }
    }
}

use crate::{AccessibleControl, AccessibleRequest};
use windows::{
    Win32::{
        Graphics::Gdi::ClientToScreen,
        UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::PostMessageW},
    },
    core::{BOOL, HRESULT, Interface, PCWSTR},
};

fn unavailable() -> Error {
    HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()
}
fn enabled(hwnd: isize) -> bool {
    unsafe { IsWindowEnabled(HWND(hwnd as _)).as_bool() }
}
fn disabled() -> Error {
    HRESULT(UIA_E_ELEMENTNOTENABLED as i32).into()
}

// A new incarnation prevents a held COM reference from acting on a later
// dialog with the same labels. Zero is reserved for the live status element.
#[derive(Default)]
struct Tree {
    scale: f32,
    nodes: Vec<(u64, AccessibleControl)>,
    serial: u64,
    pending: std::collections::VecDeque<(usize, u64, AccessibleRequest)>,
    ticket: usize,
}

struct Change {
    serial: u64,
    event: Event,
}
enum Event {
    Property(UIA_PROPERTY_ID, VARIANT, VARIANT),
    Text(UIA_EVENT_ID),
}

fn record_changes(
    changes: &mut Vec<Change>,
    serial: u64,
    old: &AccessibleControl,
    new: &AccessibleControl,
) {
    if new.selection.is_some() {
        if old.value != new.value {
            changes.push(Change {
                serial,
                event: Event::Text(UIA_Text_TextChangedEventId),
            });
        }
        if old.selection != new.selection {
            changes.push(Change {
                serial,
                event: Event::Text(UIA_Text_TextSelectionChangedEventId),
            });
        }
    }
    if old.disabled != new.disabled {
        changes.push(Change {
            serial,
            event: Event::Property(
                UIA_IsEnabledPropertyId,
                VARIANT::from(!old.disabled),
                VARIANT::from(!new.disabled),
            ),
        });
    }
    if let (Some(before), Some(after)) = (old.checked, new.checked)
        && before != after
    {
        changes.push(Change {
            serial,
            event: Event::Property(
                UIA_ToggleToggleStatePropertyId,
                VARIANT::from(i32::from(before)),
                VARIANT::from(i32::from(after)),
            ),
        });
    }
    if let (Some(before), Some(after)) = (&old.value, &new.value)
        && before != after
    {
        changes.push(Change {
            serial,
            event: Event::Property(
                UIA_ValueValuePropertyId,
                VARIANT::from(before.as_ref()),
                VARIANT::from(after.as_ref()),
            ),
        });
    }
}

impl Tree {
    fn node(&self, serial: u64) -> Result<&AccessibleControl> {
        self.nodes
            .iter()
            .find(|n| n.0 == serial)
            .map(|n| &n.1)
            .ok_or_else(unavailable)
    }

    fn focus(&self) -> Option<u64> {
        self.nodes
            .iter()
            .rev()
            .find(|n| n.1.focused && !n.1.disabled)
            .map(|n| n.0)
    }

    fn offset(&self, serial: u64, forward: bool) -> Result<u64> {
        let index = if serial == 0 {
            0
        } else {
            self.nodes
                .iter()
                .position(|n| n.0 == serial)
                .ok_or_else(unavailable)?
                + 1
        };
        if forward {
            self.nodes.get(index).map(|n| n.0).ok_or_else(Error::empty)
        } else if index == 1 {
            Ok(0)
        } else {
            index
                .checked_sub(2)
                .map(|i| self.nodes[i].0)
                .ok_or_else(Error::empty)
        }
    }

    fn replace(
        &mut self,
        controls: Vec<AccessibleControl>,
        scale: f32,
        changes: &mut Vec<Change>,
    ) -> bool {
        self.scale = scale;
        if self
            .nodes
            .iter()
            .map(|n| &n.1.id)
            .eq(controls.iter().map(|n| &n.id))
        {
            for (node, new) in self.nodes.iter_mut().zip(controls) {
                record_changes(changes, node.0, &node.1, &new);
                node.1 = new;
            }
            return false;
        }
        let previous: std::collections::HashMap<_, _> = self
            .nodes
            .drain(..)
            .map(|(serial, node)| (node.id, (serial, node)))
            .collect();
        for node in controls {
            let serial = if let Some((serial, old)) = previous.get(&node.id) {
                record_changes(changes, *serial, old, &node);
                *serial
            } else {
                self.serial += 1;
                self.serial
            };
            self.nodes.push((serial, node));
        }
        true
    }
}

fn supports(node: &AccessibleControl, request: &AccessibleRequest) -> bool {
    if let Some(selection) = &request.selection {
        node.selection.is_some()
            && node.value.as_ref() == Some(&selection.text)
            && selection.text.is_char_boundary(selection.anchor)
            && selection.text.is_char_boundary(selection.caret)
    } else if request.value.is_some() {
        node.writable && node.value.is_some()
    } else {
        node.invokable || (request.focus && node.writable)
    }
}

fn origin(hwnd: isize) -> Result<POINT> {
    let mut point = POINT::default();
    unsafe {
        ClientToScreen(HWND(hwnd as _), &mut point).ok()?;
    }
    Ok(point)
}

fn rectangle(node: &AccessibleControl, scale: f32, offset: POINT) -> UiaRect {
    let device = |p: crate::Pixels| f64::from(f32::from(p) * scale);
    UiaRect {
        left: offset.x as f64 + device(node.bounds.origin.x),
        top: offset.y as f64 + device(node.bounds.origin.y),
        width: device(node.bounds.size.width),
        height: device(node.bounds.size.height),
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    IValueProvider,
    ITextProvider2
)]
struct Child {
    hwnd: isize,
    root: IRawElementProviderFragmentRoot,
    parent: IRawElementProviderFragment,
    text: Arc<RwLock<String>>,
    tree: Arc<RwLock<Tree>>,
    serial: u64,
}

impl Child_Impl {
    fn control(&self) -> Result<AccessibleControl> {
        self.tree
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .node(self.serial)
            .cloned()
    }

    fn request(&self, focus: bool, value: Option<crate::SharedString>) -> Result<()> {
        self.enqueue(focus, value, None)
    }

    fn enqueue(
        &self,
        focus: bool,
        value: Option<crate::SharedString>,
        selection: Option<crate::AccessibleSelection>,
    ) -> Result<()> {
        let hwnd = HWND(self.hwnd as _);
        if !unsafe { IsWindowEnabled(hwnd) }.as_bool() {
            return Err(disabled());
        }
        let mut tree = self.tree.write().unwrap_or_else(|e| e.into_inner());
        let node = tree.node(self.serial)?;
        if node.disabled {
            return Err(disabled());
        }
        let request = AccessibleRequest {
            id: node.id,
            focus,
            value,
            selection,
        };
        if !supports(node, &request) || tree.pending.len() >= 32 {
            return Err(E_NOTIMPL.into());
        }
        tree.ticket = tree.ticket.wrapping_add(1);
        let ticket = tree.ticket;
        // Send only a ticket. The UI thread rechecks the current tree and
        // dispatches to a real listener, never an externally supplied pointer.
        unsafe {
            PostMessageW(
                Some(hwnd),
                super::events::WM_GPUI_ACCESSIBLE,
                WPARAM(ticket),
                LPARAM(0),
            )?;
        }
        tree.pending.push_back((ticket, self.serial, request));
        Ok(())
    }
}

impl IInvokeProvider_Impl for Child_Impl {
    fn Invoke(&self) -> Result<()> {
        self.request(false, None)
    }
}

impl IToggleProvider_Impl for Child_Impl {
    fn Toggle(&self) -> Result<()> {
        self.request(false, None)
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.control()?.checked.ok_or_else(unavailable)? {
            ToggleState_On
        } else {
            ToggleState_Off
        })
    }
}

impl IValueProvider_Impl for Child_Impl {
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        // Bound the UTF-16 text retained in the pending request queue.
        if value.is_null() || unsafe { value.len() } > 32_768 {
            return Err(E_INVALIDARG.into());
        }
        let text = unsafe { value.to_string() }.map_err(|_| Error::from(E_INVALIDARG))?;
        if text.contains(['\r', '\n']) && !self.control()?.multiline {
            return Err(E_INVALIDARG.into());
        }
        self.request(false, Some(text.into()))
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(
            self.control()?.value.ok_or_else(unavailable)?.as_ref(),
        ))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok((!self.control()?.writable).into())
    }
}

impl IRawElementProviderSimple_Impl for Child_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        if self.serial == 0 {
            return Err(Error::empty());
        }
        let node = self.control()?;
        if pattern == UIA_TogglePatternId && node.invokable && node.checked.is_some() {
            self.to_interface::<IToggleProvider>().cast()
        } else if (pattern == UIA_TextPatternId || pattern == UIA_TextPattern2Id)
            && node.selection.is_some()
            && node.value.is_some()
        {
            self.to_interface::<ITextProvider2>().cast()
        } else if pattern == UIA_ValuePatternId && node.value.is_some() {
            self.to_interface::<IValueProvider>().cast()
        } else if pattern == UIA_InvokePatternId && node.invokable && node.checked.is_none() {
            self.to_interface::<IInvokeProvider>().cast()
        } else {
            Err(Error::empty())
        }
    }

    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        if self.serial == 0 {
            return Ok(match id {
                UIA_NamePropertyId => {
                    VARIANT::from(self.text.read().unwrap_or_else(|e| e.into_inner()).as_str())
                }
                UIA_ControlTypePropertyId => VARIANT::from(UIA_TextControlTypeId.0),
                UIA_AutomationIdPropertyId => VARIANT::from("KeyboardContext"),
                UIA_IsControlElementPropertyId
                | UIA_IsContentElementPropertyId
                | UIA_IsEnabledPropertyId => VARIANT::from(true),
                _ => VARIANT::default(),
            });
        }
        let node = self.control()?;
        Ok(match id {
            UIA_NamePropertyId => VARIANT::from(node.name.as_ref()),
            UIA_AutomationIdPropertyId => VARIANT::from(format!("gpui-{:x}", node.id).as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(
                if node.value.is_some() {
                    UIA_EditControlTypeId
                } else if node.checked.is_some() {
                    UIA_CheckBoxControlTypeId
                } else if node.invokable || node.disabled {
                    UIA_ButtonControlTypeId
                } else {
                    UIA_TextControlTypeId
                }
                .0,
            ),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsEnabledPropertyId => VARIANT::from(!node.disabled && enabled(self.hwnd)),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(
                (node.invokable || node.writable) && !node.disabled && enabled(self.hwnd),
            ),
            UIA_HasKeyboardFocusPropertyId => {
                VARIANT::from(node.focused && !node.disabled && enabled(self.hwnd))
            }
            UIA_IsOffscreenPropertyId => VARIANT::from(false),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Child_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(self.parent.clone());
        }
        if direction != NavigateDirection_NextSibling
            && direction != NavigateDirection_PreviousSibling
        {
            return Err(Error::empty());
        }
        let serial = self
            .tree
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .offset(self.serial, direction == NavigateDirection_NextSibling)?;
        Ok(Child {
            hwnd: self.hwnd,
            serial,
            parent: self.parent.clone(),
            root: self.root.clone(),
            tree: self.tree.clone(),
            text: self.text.clone(),
        }
        .into())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 3);
            if id.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            for (index, value) in [
                UiaAppendRuntimeId as i32,
                self.serial as i32,
                (self.serial >> 32) as i32,
            ]
            .into_iter()
            .enumerate()
            {
                if let Err(err) =
                    SafeArrayPutElement(id, &(index as i32), std::ptr::from_ref(&value).cast())
                {
                    let _ = SafeArrayDestroy(id);
                    return Err(err);
                }
            }
            Ok(id)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.serial == 0 {
            return Ok(UiaRect::default());
        }
        let offset = origin(self.hwnd)?;
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        Ok(rectangle(tree.node(self.serial)?, tree.scale, offset))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        self.request(true, None)
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.root.clone())
    }
}

impl Provider_Impl {
    fn child(&self, serial: u64) -> IRawElementProviderFragment {
        Child {
            hwnd: self.hwnd,
            serial,
            root: self.to_interface(),
            parent: self.to_interface(),
            tree: self.tree.clone(),
            text: self.status.clone(),
        }
        .into()
    }
}

impl IRawElementProviderFragment_Impl for Provider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_FirstChild {
            Ok(self.child(0))
        } else if direction == NavigateDirection_LastChild {
            let serial = self
                .tree
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .nodes
                .last()
                .map_or(0, |n| n.0);
            Ok(self.child(serial))
        } else {
            Err(Error::empty())
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let offset = origin(self.hwnd)?;
        let tree = self.tree.read().unwrap_or_else(|e| e.into_inner());
        let hit = tree.nodes.iter().rev().find(|(_, node)| {
            let r = rectangle(node, tree.scale, offset);
            x >= r.left && y >= r.top && x < r.left + r.width && y < r.top + r.height
        });
        hit.map(|n| self.child(n.0)).ok_or_else(Error::empty)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        if !enabled(self.hwnd) {
            return Err(Error::empty());
        }
        let focus = self.tree.read().unwrap_or_else(|e| e.into_inner()).focus();
        focus
            .map(|serial| self.child(serial))
            .ok_or_else(Error::empty)
    }
}

pub(super) struct Accessibility {
    // Studio describes the next frame before layout. Keep its announcement
    // local until the matching controls and bounds have been published.
    next_status: std::cell::Cell<Option<String>>,
    hwnd: isize,
    provider: IRawElementProviderSimple,
    status: Arc<RwLock<String>>,
    tree: Arc<RwLock<Tree>>,
}

impl Accessibility {
    pub(super) fn new(hwnd: HWND, help: &'static str) -> Self {
        let status = Arc::default();
        let tree = Arc::default();
        let provider = Provider {
            hwnd: hwnd.0 as isize,
            tree: Arc::clone(&tree),
            status: Arc::clone(&status),
            help,
        }
        .into();
        Self {
            next_status: Default::default(),
            hwnd: hwnd.0 as isize,
            provider,
            status,
            tree,
        }
    }

    pub(super) fn take_request(&self, ticket: usize) -> Option<AccessibleRequest> {
        let mut tree = self.tree.write().unwrap_or_else(|e| e.into_inner());
        let index = tree.pending.iter().position(|entry| entry.0 == ticket)?;
        let (_, serial, request) = tree.pending.remove(index)?;
        let node = tree.node(serial).ok()?;
        (supports(node, &request) && !node.disabled).then_some(request)
    }

    pub(super) fn set_controls(&self, controls: Vec<AccessibleControl>, scale: f32) {
        let mut tree = self.tree.write().unwrap_or_else(|e| e.into_inner());
        let previous = tree.focus();
        let mut changes = Vec::new();
        let changed = tree.replace(controls, scale, &mut changes);
        let focus = tree.focus();
        drop(tree);
        if let Some(text) = self.next_status.take() {
            self.announce(text);
        }
        if !changed && previous == focus && changes.is_empty() {
            return;
        }
        unsafe {
            if !UiaClientsAreListening().as_bool() {
                return;
            }
            if changed {
                let _ = UiaRaiseStructureChangedEvent(
                    &self.provider,
                    StructureChangeType_ChildrenInvalidated,
                    std::ptr::null_mut(),
                    0,
                );
            }
            // A search edit can also replace all matching rows in this frame.
            // Announce the value on the surviving input after the structural change.
            if !changes.is_empty()
                && let Ok(root) = self.provider.cast::<IRawElementProviderFragmentRoot>()
                && let Ok(parent) = self.provider.cast::<IRawElementProviderFragment>()
            {
                for change in changes {
                    let child: IRawElementProviderSimple = Child {
                        hwnd: self.hwnd,
                        root: root.clone(),
                        parent: parent.clone(),
                        text: self.status.clone(),
                        tree: self.tree.clone(),
                        serial: change.serial,
                    }
                    .into();
                    match change.event {
                        Event::Property(property, before, after) => {
                            let _ = UiaRaiseAutomationPropertyChangedEvent(
                                &child, property, &before, &after,
                            );
                        }
                        Event::Text(event) => {
                            let _ = UiaRaiseAutomationEvent(&child, event);
                        }
                    }
                }
            }
            if previous != focus
                && focus.is_some()
                && let Ok(root) = self.provider.cast::<IRawElementProviderFragmentRoot>()
                && let Ok(child) = root
                    .GetFocus()
                    .and_then(|c| c.cast::<IRawElementProviderSimple>())
            {
                let _ = UiaRaiseAutomationEvent(&child, UIA_AutomationFocusChangedEventId);
            }
        }
    }

    pub(super) fn respond(&self, hwnd: HWND, w: WPARAM, l: LPARAM) -> Option<isize> {
        (l.0 as i32 == UiaRootObjectId)
            .then(|| unsafe { UiaReturnRawElementProvider(hwnd, w, l, &self.provider).0 })
    }

    pub(super) fn queue_status(&self, text: String) {
        self.next_status.set(Some(text));
    }

    fn announce(&self, text: String) {
        let mut current = self.status.write().unwrap_or_else(|e| e.into_inner());
        if *current == text {
            return;
        }
        let old = std::mem::replace(&mut *current, text.clone());
        drop(current);
        unsafe {
            if UiaClientsAreListening().as_bool() {
                let _ = UiaRaiseAutomationPropertyChangedEvent(
                    &self.provider,
                    UIA_ItemStatusPropertyId,
                    &VARIANT::from(old.as_str()),
                    &VARIANT::from(text.as_str()),
                );
                let _ = UiaRaiseNotificationEvent(
                    &self.provider,
                    NotificationKind_Other,
                    NotificationProcessing_MostRecent,
                    &BSTR::from(text.as_str()),
                    &BSTR::from("GPUI.Focus"),
                );
            }
        }
    }

    pub(super) fn disconnect(&self) {
        self.tree
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .nodes
            .clear();
        unsafe {
            let _ = UiaDisconnectProvider(&self.provider);
        }
    }
}

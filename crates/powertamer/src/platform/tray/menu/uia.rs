//! UI Automation reads a menu snapshot with live geometry and posts actions to the owner thread.

use super::draw::Layout;
use super::model::{Item, label_parts};
use std::cell::Cell;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{E_OUTOFMEMORY, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows_core::{Error, HRESULT, IUnknown, IUnknownImpl, Interface, Result, implement};
use windows_sys::Win32::Foundation::{HWND as RawHwnd, POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub(super) const WM_FOCUS_ITEM: u32 = WM_APP + 1;
pub(super) const WM_INVOKE_ITEM: u32 = WM_APP + 2;

static NEXT_MENU: AtomicUsize = AtomicUsize::new(1);
const NO_ITEM: usize = usize::MAX;

pub(super) struct Automation {
    data: Arc<Snapshot>,
    root: IRawElementProviderSimple,
    opened: Cell<bool>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Geometry {
    pub(super) origin: POINT,
    pub(super) monitor: RECT,
    pub(super) taskbar: RECT,
}

impl Geometry {
    fn visible(self, rect: RECT) -> [RECT; 4] {
        let origin = self.origin;
        let screen = RECT {
            left: (origin.x + rect.left).max(self.monitor.left),
            top: (origin.y + rect.top).max(self.monitor.top),
            right: (origin.x + rect.right).min(self.monitor.right),
            bottom: (origin.y + rect.bottom).min(self.monitor.bottom),
        };
        let empty = RECT::default();
        let taskbar = self.taskbar;
        let overlap = RECT {
            left: screen.left.max(taskbar.left),
            top: screen.top.max(taskbar.top),
            right: screen.right.min(taskbar.right),
            bottom: screen.bottom.min(taskbar.bottom),
        };
        if !nonempty(overlap) {
            return [screen, empty, empty, empty];
        }
        // The taskbar can cover only part of the width on some layouts.
        [
            RECT {
                bottom: overlap.top,
                ..screen
            },
            RECT {
                top: overlap.bottom,
                ..screen
            },
            RECT {
                top: overlap.top,
                bottom: overlap.bottom,
                right: overlap.left,
                ..screen
            },
            RECT {
                top: overlap.top,
                bottom: overlap.bottom,
                left: overlap.right,
                ..screen
            },
        ]
    }

    fn contains(self, rect: RECT, x: f64, y: f64) -> bool {
        self.visible(rect).iter().any(|r| {
            x >= f64::from(r.left)
                && x < f64::from(r.right)
                && y >= f64::from(r.top)
                && y < f64::from(r.bottom)
        })
    }

    fn bounds(self, rect: RECT) -> UiaRect {
        let Some(r) = self
            .visible(rect)
            .into_iter()
            .filter(|r| nonempty(*r))
            .reduce(|a, b| RECT {
                left: a.left.min(b.left),
                top: a.top.min(b.top),
                right: a.right.max(b.right),
                bottom: a.bottom.max(b.bottom),
            })
        else {
            return UiaRect::default();
        };
        UiaRect {
            left: f64::from(r.left),
            top: f64::from(r.top),
            width: f64::from(r.right - r.left),
            height: f64::from(r.bottom - r.top),
        }
    }
}

fn nonempty(rect: RECT) -> bool {
    rect.left < rect.right && rect.top < rect.bottom
}

impl Automation {
    pub(super) fn new(
        hwnd: RawHwnd,
        geometry: Geometry,
        items: &[Item],
        layout: &Layout,
        name: String,
        focused: Option<usize>,
    ) -> Self {
        let children = items
            .iter()
            .zip(&layout.rows)
            .map(|(item, &rect)| {
                let (name, access_key) = label_parts(&item.label);
                Child {
                    name,
                    access_key: access_key.map(|key| key.to_uppercase().collect()),
                    enabled: item.enabled,
                    check: item.checked,
                    has_action: item.action.is_some(),
                    rect,
                }
            })
            .collect();
        let data = Arc::new(Snapshot {
            name,
            hwnd: hwnd as usize,
            id: NEXT_MENU.fetch_add(1, Ordering::Relaxed),
            alive: AtomicBool::new(false),
            focused: AtomicUsize::new(focused.unwrap_or(NO_ITEM)),
            geometry: Mutex::new(geometry),
            client: RECT {
                right: layout.width,
                bottom: layout.height,
                ..Default::default()
            },
            children,
        });
        let root = data.element(None).into();
        Self {
            data,
            root,
            opened: Cell::new(false),
        }
    }

    pub(super) fn get_object(&self, wparam: usize, lparam: isize) -> Option<isize> {
        if lparam as i32 != UiaRootObjectId || !self.data.alive.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: The live window owns this provider and UIA retains its own COM reference.
        Some(unsafe {
            UiaReturnRawElementProvider(
                self.data.hwnd(),
                WPARAM(wparam),
                LPARAM(lparam),
                &self.root,
            )
            .0
        })
    }

    pub(super) fn accepts(&self, menu_id: usize) -> bool {
        self.data.id == menu_id && self.data.alive.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn token(&self) -> usize {
        self.data.id
    }

    pub(super) fn moved(&self, origin: POINT) {
        self.data
            .geometry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .origin = origin;
    }

    pub(super) fn contains_client_point(&self, point: POINT) -> bool {
        let geometry = self.data.geometry();
        geometry.contains(
            self.data.client,
            f64::from(geometry.origin.x + point.x),
            f64::from(geometry.origin.y + point.y),
        )
    }

    pub(super) fn opened(&self) {
        self.data.alive.store(true, Ordering::Release);
        self.opened.set(true);
        raise(&self.root, UIA_MenuOpenedEventId);
        let focused = self.data.focused.load(Ordering::Acquire);
        self.raise(
            (focused != NO_ITEM).then_some(focused),
            UIA_AutomationFocusChangedEventId,
        );
    }

    pub(super) fn focus(&self, index: Option<usize>) {
        self.data
            .focused
            .store(index.unwrap_or(NO_ITEM), Ordering::Release);
        self.raise(index, UIA_AutomationFocusChangedEventId);
    }

    pub(super) fn closed(&self, invoked: Option<usize>) {
        self.data.alive.store(false, Ordering::Release);
        if self.opened.replace(false) {
            if let Some(index) = invoked {
                let child: IRawElementProviderSimple = self.data.element(Some(index)).into();
                raise(&child, UIA_Invoke_InvokedEventId);
            }
            raise(&self.root, UIA_MenuClosedEventId);
        }
    }

    fn raise(&self, index: Option<usize>, event: UIA_EVENT_ID) {
        if !self.data.alive.load(Ordering::Acquire) {
            return;
        }
        if let Some(index) = index {
            // SAFETY: Checks for event listeners without passing any window state.
            if unsafe { UiaClientsAreListening().as_bool() } {
                let child: IRawElementProviderSimple = self.data.element(Some(index)).into();
                raise(&child, event);
            }
        } else {
            raise(&self.root, event);
        }
    }
}

impl Drop for Automation {
    fn drop(&mut self) {
        self.closed(None);
        // SAFETY: The provider is owned here. UIA may retain it past the window's lifetime.
        let _ = unsafe { UiaDisconnectProvider(&self.root) };
    }
}

fn raise(provider: &IRawElementProviderSimple, event: UIA_EVENT_ID) {
    // SAFETY: The provider is live throughout event delivery.
    unsafe {
        if UiaClientsAreListening().as_bool() {
            let _ = UiaRaiseAutomationEvent(provider, event);
        }
    }
}

struct Child {
    name: String,
    access_key: Option<String>,
    enabled: bool,
    check: Option<bool>,
    has_action: bool,
    rect: RECT,
}

struct Snapshot {
    name: String,
    hwnd: usize,
    id: usize,
    alive: AtomicBool,
    focused: AtomicUsize,
    geometry: Mutex<Geometry>,
    client: RECT,
    children: Vec<Child>,
}

impl Snapshot {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as RawHwnd)
    }

    fn check_alive(&self) -> Result<()> {
        if self.alive.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(uia_error(UIA_E_ELEMENTNOTAVAILABLE))
        }
    }

    fn element(self: &Arc<Self>, index: Option<usize>) -> Element {
        Element {
            data: Arc::clone(self),
            index,
        }
    }

    fn geometry(&self) -> Geometry {
        *self.geometry.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IInvokeProvider,
    IToggleProvider
)]
struct Element {
    data: Arc<Snapshot>,
    index: Option<usize>,
}

impl Element {
    fn child(&self) -> Option<&Child> {
        self.index.map(|index| &self.data.children[index])
    }

    fn bounds(&self) -> UiaRect {
        self.data
            .geometry()
            .bounds(self.child().map_or(self.data.client, |child| child.rect))
    }

    fn post(&self, message: u32) -> Result<()> {
        self.data.check_alive()?;
        if self.child().is_some_and(|child| !child.enabled) {
            return Err(uia_error(UIA_E_ELEMENTNOTENABLED));
        }
        // SAFETY: The message carries integers only. The window verifies the open instance
        // token, so an action queued during teardown can't reach a different menu.
        let posted = unsafe {
            PostMessageW(
                self.data.hwnd().0,
                message,
                self.data.id,
                self.index.map_or(0, |index| index as isize + 1),
            )
        };
        if posted == 0 {
            Err(uia_error(UIA_E_ELEMENTNOTAVAILABLE))
        } else {
            Ok(())
        }
    }
}

#[allow(non_snake_case, non_upper_case_globals)]
impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.data.check_alive()?;
        match pattern {
            UIA_InvokePatternId if self.child().is_some_and(|child| child.has_action) => {
                self.to_interface::<IInvokeProvider>().cast()
            }
            UIA_TogglePatternId if self.child().is_some_and(|child| child.check.is_some()) => {
                self.to_interface::<IToggleProvider>().cast()
            }
            _ => Err(Error::empty()),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.data.check_alive()?;
        let child = self.child();
        let focused = self.data.focused.load(Ordering::Acquire);
        Ok(match property {
            UIA_ControlTypePropertyId if child.is_some() => UIA_MenuItemControlTypeId.0.into(),
            UIA_ControlTypePropertyId => UIA_MenuControlTypeId.0.into(),
            UIA_NamePropertyId => child
                .map_or(self.data.name.as_str(), |child| &child.name)
                .into(),
            UIA_AccessKeyPropertyId => child
                .and_then(|child| child.access_key.as_deref())
                .unwrap_or("")
                .into(),
            UIA_IsEnabledPropertyId | UIA_IsKeyboardFocusablePropertyId => {
                child.is_none_or(|child| child.enabled).into()
            }
            UIA_HasKeyboardFocusPropertyId => (focused == self.index.unwrap_or(NO_ITEM)).into(),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
            UIA_IsOffscreenPropertyId => (self.bounds().height == 0.0).into(),
            UIA_IsInvokePatternAvailablePropertyId => {
                child.is_some_and(|child| child.has_action).into()
            }
            UIA_IsTogglePatternAvailablePropertyId => {
                child.is_some_and(|child| child.check.is_some()).into()
            }
            UIA_ToggleToggleStatePropertyId => child
                .and_then(|child| child.check)
                .map_or_else(VARIANT::default, |checked| toggle_state(checked).0.into()),
            // Native menus expose grayed rows as menu items. Layout dividers have no child.
            UIA_PositionInSetPropertyId => self
                .index
                .map_or_else(VARIANT::default, |index| (index as i32 + 1).into()),
            UIA_SizeOfSetPropertyId if child.is_some() => (self.data.children.len() as i32).into(),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.data.check_alive()?;
        if self.index.is_some() {
            return Err(Error::empty());
        }
        // SAFETY: The root is hosted by this popup HWND for the lifetime of the snapshot.
        unsafe { UiaHostProviderFromHwnd(self.data.hwnd()) }
    }
}

#[allow(non_snake_case, non_upper_case_globals)]
impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.data.check_alive()?;
        let len = self.data.children.len();
        let index = match (self.index, direction) {
            (None, NavigateDirection_FirstChild) if len > 0 => Some(0),
            (None, NavigateDirection_LastChild) => len.checked_sub(1),
            (Some(_), NavigateDirection_Parent) => return Ok(self.data.element(None).into()),
            (Some(index), NavigateDirection_NextSibling) if index + 1 < len => Some(index + 1),
            (Some(index), NavigateDirection_PreviousSibling) => index.checked_sub(1),
            _ => None,
        };
        index
            .map(|index| self.data.element(Some(index)).into())
            .ok_or_else(Error::empty)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.data.check_alive()?;
        // UIA supplies the runtime ID of the HWND root.
        let Some(index) = self.index else {
            return Ok(null_mut());
        };
        let id = [UiaAppendRuntimeId as i32, index as i32 + 1];
        // SAFETY: The array owns two i32 slots. UIA takes ownership on success.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, id.len() as u32);
            if array.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            for (i, value) in id.iter().enumerate() {
                if let Err(error) =
                    SafeArrayPutElement(array, &(i as i32), (value as *const i32).cast())
                {
                    let _ = SafeArrayDestroy(array);
                    return Err(error);
                }
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.data.check_alive()?;
        Ok(self.bounds())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.data.check_alive()?;
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.post(WM_FOCUS_ITEM)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.data.check_alive()?;
        Ok(if self.index.is_none() {
            self.to_interface()
        } else {
            self.data.element(None).into()
        })
    }
}

#[allow(non_snake_case, non_upper_case_globals)]
impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        self.data.check_alive()?;
        let geometry = self.data.geometry();
        let contains = |rect| geometry.contains(rect, x, y);
        if !contains(self.data.client) {
            return Err(Error::empty());
        }
        let index = self
            .data
            .children
            .iter()
            .position(|child| contains(child.rect));
        Ok(self.data.element(index).into())
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.data.check_alive()?;
        let index = self.data.focused.load(Ordering::Acquire);
        Ok(self
            .data
            .element((index != NO_ITEM).then_some(index))
            .into())
    }
}

#[allow(non_snake_case, non_upper_case_globals)]
impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        if !self.child().is_some_and(|child| child.has_action) {
            return Err(uia_error(UIA_E_NOTSUPPORTED));
        }
        self.post(WM_INVOKE_ITEM)
    }
}

#[allow(non_snake_case, non_upper_case_globals)]
impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.ToggleState()?;
        self.post(WM_INVOKE_ITEM)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.data.check_alive()?;
        let checked = self
            .child()
            .and_then(|child| child.check)
            .ok_or_else(|| uia_error(UIA_E_NOTSUPPORTED))?;
        Ok(toggle_state(checked))
    }
}

fn toggle_state(checked: bool) -> ToggleState {
    if checked {
        ToggleState_On
    } else {
        ToggleState_Off
    }
}

fn uia_error(code: u32) -> Error {
    Error::from_hresult(HRESULT(code as i32))
}

#[cfg(test)]
mod tests {
    use super::super::Slide;
    use super::*;
    use crate::tray::{AutostartItem, MonitorStatus, TrayState};
    use std::time::Instant;

    fn geometry_fixture(origin: POINT) -> Arc<Snapshot> {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let child = |top, bottom| Child {
            name: "Row".into(),
            access_key: None,
            enabled: true,
            check: None,
            has_action: true,
            rect: rect(10, top, 190, bottom),
        };
        Arc::new(Snapshot {
            name: "Menu".into(),
            hwnd: 0,
            id: 1,
            alive: AtomicBool::new(true),
            focused: AtomicUsize::new(NO_ITEM),
            geometry: Mutex::new(Geometry {
                origin,
                monitor: rect(-400, 0, 0, 240),
                taskbar: rect(-400, 200, 0, 240),
            }),
            client: rect(0, 0, 200, 100),
            children: vec![child(50, 75), child(90, 100)],
        })
    }

    fn rect_values(rect: UiaRect) -> [f64; 4] {
        [rect.left, rect.top, rect.width, rect.height]
    }

    #[test]
    fn animated_bounds_and_hit_testing_follow_the_visible_rows_at_each_frame() {
        let start = Instant::now();
        let slide = Slide {
            start,
            distance: 40,
            origin: POINT { x: -200, y: 100 },
            width: 200,
            height: 100,
            behind: null_mut(),
        };
        let snapshot = geometry_fixture(slide.position(slide.distance));
        let root: IRawElementProviderFragmentRoot = snapshot.element(None).into();
        let root_fragment: IRawElementProviderFragment = snapshot.element(None).into();
        let first: IRawElementProviderFragment = snapshot.element(Some(0)).into();
        let last: IRawElementProviderFragment = snapshot.element(Some(1)).into();

        for (elapsed, top, first_height, last_height) in [
            (std::time::Duration::ZERO, 140.0, 10.0, 0.0),
            (Slide::DURATION / 2, 105.0, 25.0, 5.0),
            (Slide::DURATION, 100.0, 25.0, 10.0),
        ] {
            snapshot
                .geometry
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .origin = slide.position(slide.offset(start + elapsed));
            // SAFETY: Each method call uses the test's live in-process providers.
            unsafe {
                let menu = [-200.0, top, 200.0, 200.0 - top];
                let first_row = [-190.0, top + 50.0, 180.0, first_height];
                assert_eq!(
                    rect_values(root_fragment.BoundingRectangle().unwrap()),
                    menu
                );
                assert_eq!(rect_values(first.BoundingRectangle().unwrap()), first_row);
                assert_eq!(
                    rect_values(
                        root.ElementProviderFromPoint(-180.0, top + 50.0)
                            .unwrap()
                            .BoundingRectangle()
                            .unwrap()
                    ),
                    first_row
                );
                assert_eq!(
                    rect_values(
                        root.ElementProviderFromPoint(-195.0, top + 50.0)
                            .unwrap()
                            .BoundingRectangle()
                            .unwrap()
                    ),
                    menu
                );
                assert!(root.ElementProviderFromPoint(-180.0, top - 1.0).is_err());
                assert!(root.ElementProviderFromPoint(-180.0, 200.0).is_err());
                let bounds = rect_values(last.BoundingRectangle().unwrap());
                if last_height == 0.0 {
                    assert_eq!(bounds, [0.0; 4]);
                    assert!(root.ElementProviderFromPoint(-180.0, top + 90.0).is_err());
                } else {
                    assert_eq!(bounds, [-190.0, top + 90.0, 180.0, last_height]);
                    assert_eq!(
                        rect_values(
                            root.ElementProviderFromPoint(-180.0, 199.0)
                                .unwrap()
                                .BoundingRectangle()
                                .unwrap()
                        ),
                        bounds
                    );
                }
            }
        }
    }

    #[test]
    fn immediate_open_exposes_final_bounds_and_half_open_hit_edges() {
        let snapshot = geometry_fixture(POINT { x: -200, y: 100 });
        let root: IRawElementProviderFragmentRoot = snapshot.element(None).into();
        let fragment: IRawElementProviderFragment = snapshot.element(None).into();
        // SAFETY: Each method call uses the test's live in-process providers.
        unsafe {
            let menu = [-200.0, 100.0, 200.0, 100.0];
            assert_eq!(rect_values(fragment.BoundingRectangle().unwrap()), menu);
            assert_eq!(
                rect_values(
                    root.ElementProviderFromPoint(-190.0, 190.0)
                        .unwrap()
                        .BoundingRectangle()
                        .unwrap()
                ),
                [-190.0, 190.0, 180.0, 10.0]
            );
            assert_eq!(
                rect_values(
                    root.ElementProviderFromPoint(-10.0, 190.0)
                        .unwrap()
                        .BoundingRectangle()
                        .unwrap()
                ),
                menu
            );
            assert!(root.ElementProviderFromPoint(0.0, 190.0).is_err());
            assert!(root.ElementProviderFromPoint(-190.0, 200.0).is_err());
        }
    }

    #[test]
    fn set_properties_include_grayed_rows_and_exclude_layout_dividers() {
        let items = super::super::model::items(
            &TrayState::from_core(MonitorStatus::default(), false, false, true),
            false,
            AutostartItem::default(),
            super::super::model::MenuNotices::default(),
            false,
            |key, _| key.to_owned(),
        );
        let work = RECT {
            right: 1600,
            bottom: 1200,
            ..Default::default()
        };
        let layout = Layout::measure(null_mut(), 96, work, &items).unwrap();
        // Rows are spaced by their margins; dividers add a wider gap.
        let gaps: Vec<_> = layout
            .rows
            .windows(2)
            .map(|pair| pair[1].top - pair[0].bottom)
            .collect();
        let margin = gaps.iter().copied().min().unwrap();
        assert_eq!(gaps.iter().filter(|&&gap| gap > margin).count(), 2);
        assert!(
            items
                .iter()
                .any(|item| item.action.is_none() && !item.enabled)
        );
        assert!(
            items
                .iter()
                .any(|item| item.action.is_some() && !item.enabled)
        );

        let automation = Automation::new(
            null_mut(),
            Geometry::default(),
            &items,
            &layout,
            "Menu".into(),
            None,
        );
        automation.opened();
        let root = automation
            .root
            .cast::<IRawElementProviderFragment>()
            .unwrap();
        // SAFETY: The fixture calls the local provider interfaces without posting window messages.
        unsafe {
            let mut child = root.Navigate(NavigateDirection_FirstChild).unwrap();
            for (index, item) in items.iter().enumerate() {
                let props = child.cast::<IRawElementProviderSimple>().unwrap();
                let property = |id| props.GetPropertyValue(id).unwrap();
                assert_eq!(
                    bool::try_from(&property(UIA_IsEnabledPropertyId)).unwrap(),
                    item.enabled
                );
                assert_eq!(
                    i32::try_from(&property(UIA_PositionInSetPropertyId)).unwrap(),
                    index as i32 + 1
                );
                assert_eq!(
                    i32::try_from(&property(UIA_SizeOfSetPropertyId)).unwrap(),
                    items.len() as i32
                );
                if index + 1 < items.len() {
                    child = child.Navigate(NavigateDirection_NextSibling).unwrap();
                }
            }
        }
    }

    #[test]
    fn providers_expose_menu_order_focus_toggle_and_enabled_state() {
        let snapshot = Arc::new(Snapshot {
            name: "Menu".into(),
            hwnd: 0,
            id: 1,
            alive: AtomicBool::new(true),
            focused: AtomicUsize::new(1),
            geometry: Mutex::new(Geometry::default()),
            client: RECT::default(),
            children: vec![
                Child {
                    name: "Status".into(),
                    access_key: None,
                    enabled: false,
                    check: None,
                    has_action: false,
                    rect: RECT::default(),
                },
                Child {
                    name: "Checked item".into(),
                    access_key: Some("C".into()),
                    enabled: true,
                    check: Some(true),
                    has_action: true,
                    rect: RECT::default(),
                },
            ],
        });
        let root: IRawElementProviderFragment = snapshot.element(None).into();
        // SAFETY: These are the test's local COM objects. No actions are posted to a window.
        unsafe {
            let root_props = root.cast::<IRawElementProviderSimple>().unwrap();
            let kind = |provider: &IRawElementProviderSimple| {
                i32::try_from(
                    &provider
                        .GetPropertyValue(UIA_ControlTypePropertyId)
                        .unwrap(),
                )
                .unwrap()
            };
            assert_eq!(kind(&root_props), UIA_MenuControlTypeId.0);

            let status = root.Navigate(NavigateDirection_FirstChild).unwrap();
            let status_props = status.cast::<IRawElementProviderSimple>().unwrap();
            let prop =
                |provider: &IRawElementProviderSimple, id| provider.GetPropertyValue(id).unwrap();
            assert_eq!(kind(&status_props), UIA_MenuItemControlTypeId.0);
            assert!(!bool::try_from(&prop(&status_props, UIA_IsEnabledPropertyId)).unwrap());
            assert!(
                !bool::try_from(&prop(&status_props, UIA_IsInvokePatternAvailablePropertyId))
                    .unwrap()
            );

            let checked = status.Navigate(NavigateDirection_NextSibling).unwrap();
            let checked_props = checked.cast::<IRawElementProviderSimple>().unwrap();
            assert_eq!(
                i32::try_from(&prop(&checked_props, UIA_PositionInSetPropertyId)).unwrap(),
                2
            );
            assert!(bool::try_from(&prop(&checked_props, UIA_HasKeyboardFocusPropertyId)).unwrap());
            let toggle = checked_props
                .GetPatternProvider(UIA_TogglePatternId)
                .unwrap()
                .cast::<IToggleProvider>()
                .unwrap();
            assert_eq!(toggle.ToggleState().unwrap(), ToggleState_On);

            snapshot.alive.store(false, Ordering::Release);
            assert_eq!(
                toggle.ToggleState().unwrap_err().code().0 as u32,
                UIA_E_ELEMENTNOTAVAILABLE
            );
        }
    }
}

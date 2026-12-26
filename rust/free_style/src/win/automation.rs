//! The part of Windows UI Automation that FreeStyle calls. Each call may wait for the other app, at most the time set at the start.

use std::marker::PhantomData;
use std::thread;
use std::time::Duration;

use fuse_contracts::{PixelPoint, WindowHandle};
use windows::Win32::Foundation::{E_FAIL, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationTreeWalker,
    UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_HasKeyboardFocusPropertyId, UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_ValueValuePropertyId,
};
use windows::core::{BSTR, Result};

use super::hwnd;

/// COM on this thread, until dropped.
struct Com(PhantomData<*const ()>);

impl Com {
    fn enter() -> Result<Self> {
        // SAFETY: balanced by `drop`, on this thread: the marker keeps the value from being sent to another.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: ends what `enter` began.
        unsafe { CoUninitialize() };
    }
}

pub struct Automation {
    uia: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
    /// What is read of an element together with finding it.
    cache: IUIAutomationCacheRequest,
    // Last, because fields are dropped in this order and the objects above need it.
    _com: Com,
}

// SAFETY, for every call below: the objects are alive as long as their wrappers, stay on the thread that made them, and Windows checks
// the arguments. An app that answers wrongly or not at all gives an error.

impl Automation {
    pub fn start(timeout: Duration) -> Result<Self> {
        let com = Com::enter()?;
        unsafe {
            let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // Otherwise looking at a control may move the user's keyboard focus.
            uia.SetAutoSetFocus(false)?;
            let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX).max(1);
            uia.SetConnectionTimeout(ms)?;
            uia.SetTransactionTimeout(ms)?;
            let cache = once_ready(|| uia.CreateCacheRequest())?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_HasKeyboardFocusPropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            let walker = once_ready(|| uia.ControlViewWalker())?;
            Ok(Self { uia, walker, cache, _com: com })
        }
    }

    pub fn at(&self, at: PixelPoint) -> Result<Option<Element>> {
        element(unsafe { self.uia.ElementFromPointBuildCache(POINT { x: at.x, y: at.y }, &self.cache) })
    }
    /// The element that has the keyboard.
    pub fn focused(&self) -> Result<Option<Element>> {
        element(unsafe { self.uia.GetFocusedElementBuildCache(&self.cache) })
    }
    pub fn window(&self, window: WindowHandle) -> Result<Option<Element>> {
        element(unsafe { self.uia.ElementFromHandleBuildCache(hwnd(window), &self.cache) })
    }
    pub fn parent(&self, of: &Element) -> Result<Option<Element>> {
        element(unsafe { self.walker.GetParentElementBuildCache(&of.0, &self.cache) })
    }
    pub fn first_child(&self, of: &Element) -> Result<Option<Element>> {
        element(unsafe { self.walker.GetFirstChildElementBuildCache(&of.0, &self.cache) })
    }
    pub fn next_sibling(&self, of: &Element) -> Result<Option<Element>> {
        element(unsafe { self.walker.GetNextSiblingElementBuildCache(&of.0, &self.cache) })
    }
}

/// UI Automation refuses with E_FAIL while another thread of Fuse is just waking it up, which takes a few milliseconds.
fn once_ready<T>(ask: impl Fn() -> Result<T>) -> Result<T> {
    for _ in 0..20 {
        match ask() {
            Err(e) if e.code() == E_FAIL => thread::sleep(Duration::from_millis(5)),
            answer => return answer,
        }
    }
    ask()
}

/// UI Automation answers "nothing there" with success and no object, which the bindings turn into an error without a code.
fn element(answer: Result<IUIAutomationElement>) -> Result<Option<Element>> {
    match answer {
        Ok(found) => Ok(Some(Element(found))),
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(e),
    }
}

pub struct Element(IUIAutomationElement);

impl Element {
    // As they were when the element was found.
    pub fn kind(&self) -> Result<&'static str> {
        Ok(kind_of(unsafe { self.0.CachedControlType() }?.0))
    }
    pub fn name(&self) -> Result<String> {
        Ok(String::from_utf16_lossy(&unsafe { self.0.CachedName() }?))
    }
    pub fn is_password(&self) -> Result<bool> {
        Ok(unsafe { self.0.CachedIsPassword() }?.as_bool())
    }
    pub fn has_keyboard(&self) -> Result<bool> {
        Ok(unsafe { self.0.CachedHasKeyboardFocus() }?.as_bool())
    }
    /// Whether it says that pressing it does something.
    pub fn can_invoke(&self) -> Result<bool> {
        let answer = unsafe { self.0.GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId) }?;
        Ok(bool::try_from(&answer).unwrap_or(false))
    }
    pub fn covers(&self, at: PixelPoint) -> Result<bool> {
        let r = unsafe { self.0.CachedBoundingRectangle() }?;
        let has_size = r.right > r.left && r.bottom > r.top;
        Ok(has_size && (r.left..=r.right).contains(&at.x) && (r.top..=r.bottom).contains(&at.y))
    }

    /// What it holds right now: the address of a page, or the text of an address bar.
    pub fn value(&self) -> Result<Option<String>> {
        let value = unsafe { self.0.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }?;
        Ok(BSTR::try_from(&value).ok().map(|text| String::from_utf16_lossy(&text)))
    }
}

fn kind_of(control_type: i32) -> &'static str {
    const KINDS: [&str; 39] = [
        "Button",
        "Calendar",
        "CheckBox",
        "ComboBox",
        "Edit",
        "Hyperlink",
        "Image",
        "ListItem",
        "List",
        "Menu",
        "MenuBar",
        "MenuItem",
        "ProgressBar",
        "RadioButton",
        "ScrollBar",
        "Slider",
        "Spinner",
        "StatusBar",
        "Tab",
        "TabItem",
        "Text",
        "ToolBar",
        "ToolTip",
        "Tree",
        "TreeItem",
        "Custom",
        "Group",
        "Thumb",
        "DataGrid",
        "DataItem",
        "Document",
        "SplitButton",
        "Window",
        "Pane",
        "Header",
        "HeaderItem",
        "Table",
        "TitleBar",
        "Separator",
    ];
    // An unknown kind must not pass for one that holds content only.
    usize::try_from(control_type - 50000).ok().and_then(|i| KINDS.get(i)).copied().unwrap_or("Unknown")
}

#[cfg(test)]
#[test]
fn kinds_have_the_numbers_of_windows() {
    let kinds = [50000, 50004, 50007, 50019, 50026, 50030, 50033, 50038, 50040, 0].map(kind_of);
    assert_eq!(kinds, ["Button", "Edit", "ListItem", "TabItem", "Group", "Document", "Pane", "Separator", "Unknown", "Unknown"]);
}

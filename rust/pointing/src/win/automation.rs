//! The part of Windows UI Automation that Fuse calls. Each call may wait for the other app, at most the time set at the start.

use std::marker::PhantomData;
use std::thread;
use std::time::Duration;

use fuse_contracts::{PixelRect, WindowHandle};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationCondition, IUIAutomationElement, IUIAutomationElementArray,
    ToggleState_On, TreeScope_Children, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId,
    UIA_NamePropertyId, UIA_SelectionItemIsSelectedPropertyId, UIA_ToggleToggleStatePropertyId, UIA_ValueValuePropertyId,
};
use windows::core::{BSTR, Error, Result};

use super::{hwnd, rect};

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

/// Reads elements with everything Fuse wants to know about them in one call.
pub struct Automation {
    uia: IUIAutomation2,
    cache: IUIAutomationCacheRequest,
    controls: IUIAutomationCondition,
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
            // Otherwise reading a control may move the user's keyboard focus.
            uia.SetAutoSetFocus(false)?;
            let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX).max(1);
            uia.SetConnectionTimeout(ms)?;
            uia.SetTransactionTimeout(ms)?;
            let cache = once_ready(|| uia.CreateCacheRequest())?;
            for property in [
                UIA_BoundingRectanglePropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_ToggleToggleStatePropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            let controls = once_ready(|| uia.ControlViewCondition())?;
            Ok(Self { uia, cache, controls, _com: com })
        }
    }

    pub fn window(&self, window: WindowHandle) -> Result<Option<Element>> {
        Ok(unless_nothing(unsafe { self.uia.ElementFromHandleBuildCache(hwnd(window), &self.cache) })?.map(Element))
    }

    pub fn children(&self, of: &Element) -> Result<Children> {
        let found = unless_nothing(unsafe { of.0.FindAllBuildCache(TreeScope_Children, &self.controls, &self.cache) })?;
        let count = found.as_ref().map_or(Ok(0), |all| unsafe { all.Length() })?;
        Ok(Children { found, count })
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
fn unless_nothing<T>(answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Ok(found) => Ok(Some(found)),
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(e),
    }
}

pub struct Children {
    found: Option<IUIAutomationElementArray>,
    count: i32,
}

impl Children {
    pub fn is_empty(&self) -> bool {
        self.count <= 0
    }
    pub fn iter(&self) -> impl Iterator<Item = Result<Element>> {
        self.found.iter().flat_map(|all| (0..self.count).map(|i| unsafe { all.GetElement(i) }.map(Element)))
    }
}

pub struct Element(IUIAutomationElement);

impl Element {
    // As they were when the element was read.
    pub fn control_type(&self) -> Result<i32> {
        Ok(unsafe { self.0.CachedControlType() }?.0)
    }
    pub fn bounds(&self) -> Result<PixelRect> {
        Ok(rect(unsafe { self.0.CachedBoundingRectangle() }?))
    }
    pub fn name(&self) -> Result<String> {
        Ok(String::from_utf16_lossy(&unsafe { self.0.CachedName() }?))
    }
    pub fn is_offscreen(&self) -> Result<bool> {
        Ok(unsafe { self.0.CachedIsOffscreen() }?.as_bool())
    }
    /// Selected or pressed. Most controls can be neither, and then say so with a value of another kind.
    pub fn is_on(&self) -> Result<bool> {
        let selected = unsafe { self.0.GetCachedPropertyValue(UIA_SelectionItemIsSelectedPropertyId) }?;
        if bool::try_from(&selected).unwrap_or(false) {
            return Ok(true);
        }
        let toggled = unsafe { self.0.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId) }?;
        Ok(i32::try_from(&toggled).is_ok_and(|state| state == ToggleState_On.0))
    }

    /// What it holds right now: for a page, its address. Never ask this of a field, which holds what the user typed.
    pub fn value(&self) -> Result<Option<String>> {
        let value = unsafe { self.0.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }?;
        Ok(BSTR::try_from(&value).ok().map(|text| String::from_utf16_lossy(&text)).filter(|text| !text.is_empty()))
    }
}

/// For the log.
pub fn explain(e: &Error) -> String {
    format!("0x{:08X} {}", e.code().0, e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_that_start_at_the_same_moment_all_start() {
        let start = || Automation::start(Duration::from_secs(1)).map(|_| ()).map_err(|e| explain(&e));
        for _ in 0..5 {
            let threads: Vec<_> = (0..4).map(|_| std::thread::spawn(start)).collect();
            assert!(threads.into_iter().all(|t| t.join().unwrap() == Ok(())));
        }
    }
}

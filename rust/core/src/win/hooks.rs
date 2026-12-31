//! The low-level keyboard and mouse hooks, the message loop they live on, and sending input.
//!
//! Sending input from inside a hook makes Windows call the hooks again before it returns, and while it waits for another program's
//! hook even the user's next event can arrive. So a [`HookListener`] must hold no lock or borrow while it calls [`send_keys`] or
//! [`send_mouse`].

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use fuse_contracts::{OWN_INPUT_MARKER, PixelPoint};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, LASTINPUTINFO, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_DESKTOPSWITCH, GetCursorPos, GetMessageW, GetSystemMetrics, HHOOK,
    KBDLLHOOKSTRUCT, KillTimer, LLKHF_EXTENDED, LLKHF_UP, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SM_SWAPBUTTON, SetTimer, SetWindowsHookExW, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_TIMER, WM_XBUTTONDOWN,
};
use windows::core::{Error, Owned};

use crate::keys::KeyStroke;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Move,
    LeftDown,
    LeftUp,
    RightDown,
    MiddleDown,
    SideDown,
    Wheel,
    SidewaysWheel,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct MouseEvent {
    pub kind: MouseKind,
    pub at: PixelPoint,
    /// How far the wheel turned, or which side button.
    pub amount: i32,
}

/// Hears every key and mouse event on the hook thread. True hides the event from other apps.
/// `is_own` says that Fuse sent it itself.
pub trait HookListener {
    fn key(&self, key: KeyStroke, is_own: bool) -> bool;
    fn mouse(&self, event: MouseEvent, is_own: bool) -> bool;
    /// The lock screen, Ctrl+Alt+Del or an elevation prompt took the keyboard, or gave it back.
    fn desktop_switched(&self);
}

thread_local! {
    /// Windows gives a hook no context of its own, so the hooks of a thread find their listener here.
    static LISTENER: RefCell<Option<Rc<dyn HookListener>>> = const { RefCell::new(None) };
}

fn listener() -> Option<Rc<dyn HookListener>> {
    LISTENER.try_with(|listener| listener.borrow().clone()).ok().flatten()
}

/// Keeps a listener in place on this thread until dropped.
pub struct Listening(PhantomData<*const ()>);

pub fn listen(to: Rc<dyn HookListener>) -> Listening {
    LISTENER.set(Some(to));
    Listening(PhantomData)
}

impl Drop for Listening {
    fn drop(&mut self) {
        // Taken out first and dropped after the borrow: the listener owns hooks of its own.
        drop(LISTENER.take());
    }
}

/// Both hooks, removed when dropped. They only work while their thread runs [`next_message`].
pub struct InputHooks {
    _keyboard: Owned<HHOOK>,
    _mouse: Owned<HHOOK>,
}

impl InputHooks {
    pub fn install() -> Result<Self, Error> {
        // SAFETY: the procedures are functions of this module, valid as long as the process; each handle is ours to free.
        unsafe {
            let module = GetModuleHandleW(None)?.into();
            let keyboard = Owned::new(SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module), 0)?);
            let mouse = Owned::new(SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module), 0)?);
            Ok(Self { _keyboard: keyboard, _mouse: mouse })
        }
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for these codes Windows passes a KBDLLHOOKSTRUCT that lives as long as the call.
        let data = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let has = |flag| data.flags.0 & flag != 0;
        let key = KeyStroke { vk: data.vkCode as u16, scan: data.scanCode as u16, extended: has(LLKHF_EXTENDED.0), up: has(LLKHF_UP.0) };
        if listener().is_some_and(|l| l.key(key, data.dwExtraInfo == OWN_INPUT_MARKER)) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes on exactly what Windows gave.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for these codes Windows passes a MSLLHOOKSTRUCT that lives as long as the call.
        let data = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let kind = match wparam.0 as u32 {
            WM_MOUSEMOVE => MouseKind::Move,
            WM_LBUTTONDOWN => MouseKind::LeftDown,
            WM_LBUTTONUP => MouseKind::LeftUp,
            WM_RBUTTONDOWN => MouseKind::RightDown,
            WM_MBUTTONDOWN => MouseKind::MiddleDown,
            WM_XBUTTONDOWN => MouseKind::SideDown,
            WM_MOUSEWHEEL => MouseKind::Wheel,
            WM_MOUSEHWHEEL => MouseKind::SidewaysWheel,
            _ => MouseKind::Other,
        };
        let event = MouseEvent { kind, at: PixelPoint::new(data.pt.x, data.pt.y), amount: data.mouseData.cast_signed() >> 16 };
        if listener().is_some_and(|l| l.mouse(event, data.dwExtraInfo == OWN_INPUT_MARKER)) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes on exactly what Windows gave.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Tells the listener when the lock screen, Ctrl+Alt+Del or an elevation prompt comes or goes. Removed when dropped.
pub struct DesktopSwitchHook(#[expect(dead_code, reason = "held for its Drop")] Owned<HWINEVENTHOOK>);

impl DesktopSwitchHook {
    pub fn install() -> Result<Self, String> {
        // SAFETY: the procedure is a function of this module; the handle is ours to free.
        let hook = unsafe {
            Owned::new(SetWinEventHook(
                EVENT_SYSTEM_DESKTOPSWITCH,
                EVENT_SYSTEM_DESKTOPSWITCH,
                None,
                Some(on_desktop_switch),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            ))
        };
        if hook.is_invalid() { Err("SetWinEventHook failed.".into()) } else { Ok(Self(hook)) }
    }
}

unsafe extern "system" fn on_desktop_switch(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(listener) = listener() {
        listener.desktop_switched();
    }
}

/// A repeating timer of this thread's message loop, stopped when dropped.
pub struct Timer {
    id: usize,
    _on_this_thread: PhantomData<*const ()>,
}

impl Timer {
    pub fn start(ms: u32) -> Result<Self, Error> {
        // SAFETY: no window and no callback: the timer only posts messages to this thread.
        match unsafe { SetTimer(None, 0, ms, None) } {
            0 => Err(Error::from_thread()),
            id => Ok(Self { id, _on_this_thread: PhantomData }),
        }
    }
    pub fn id(&self) -> usize {
        self.id
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: the timer is this thread's own. It can only fail when the timer is gone already.
        let _ = unsafe { KillTimer(None, self.id) };
    }
}

/// What reaches the message loop of the hook thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// Sent with [`post`].
    Posted(u32),
    Timer(usize),
    Other,
}

/// Waits for the next message, running the hooks meanwhile. None once the thread was asked to [`quit`].
pub fn next_message() -> Option<Message> {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writes; what is dispatched is what Windows gave.
    unsafe {
        if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
            return None;
        }
        Some(match message.message {
            WM_TIMER => Message::Timer(message.wParam.0),
            posted @ WM_APP.. => Message::Posted(posted - WM_APP),
            _ => {
                DispatchMessageW(&message);
                Message::Other
            }
        })
    }
}

/// Gives this thread its message queue, so that others can post to it, and raises its priority: the whole keyboard waits for it.
pub fn become_hook_thread() -> u32 {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writes. A refused priority leaves the normal one, which works too.
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        GetCurrentThreadId()
    }
}

/// Sends a number to a thread's message loop, where it arrives as [`Message::Posted`].
pub fn post(thread: u32, number: u32) -> Result<(), Error> {
    // SAFETY: carries no pointers.
    unsafe { PostThreadMessageW(thread, WM_APP + number, WPARAM(0), LPARAM(0)) }
}

pub fn quit(thread: u32) -> Result<(), Error> {
    // SAFETY: carries no pointers.
    unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) }
}

/// Windows removes a slow hook without telling anyone. User input the hooks did not see is the only sign.
pub fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is valid for writes and says its size.
    unsafe { GetLastInputInfo(&mut info) }.as_bool().then_some(info.dwTime)
}

pub fn is_key_down(vk: u16) -> bool {
    // SAFETY: takes no pointers.
    unsafe { GetAsyncKeyState(vk.into()) < 0 }
}

pub fn cursor() -> PixelPoint {
    let mut at = POINT::default();
    // SAFETY: `at` is valid for writes. It fails only while another desktop has the cursor; then it stays at the corner.
    let _ = unsafe { GetCursorPos(&mut at) };
    PixelPoint::new(at.x, at.y)
}

/// Types keys, marked as Fuse's own.
pub fn send_keys(keys: &[KeyStroke]) -> Result<(), Error> {
    let inputs: Vec<INPUT> = keys.iter().copied().map(key_input).collect();
    send(&inputs)
}

fn key_input(key: KeyStroke) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if key.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key.up {
        flags |= KEYEVENTF_KEYUP;
    }
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(key.vk), wScan: key.scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT_MARKER };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// Sends a button press or a wheel turn again, marked as Fuse's own. Other events are not sent.
pub fn send_mouse(event: MouseEvent) -> Result<(), Error> {
    // SAFETY: takes no pointers.
    let is_swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let Some((flags, amount)) = replay_of(event, is_swapped) else { return Ok(()) };
    let mi = MOUSEINPUT { mouseData: amount.cast_unsigned(), dwFlags: flags, dwExtraInfo: OWN_INPUT_MARKER, ..Default::default() };
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }])
}

/// Messages name the button after the user's swap, `SendInput` the one before it, so with swapped buttons left and right change places.
fn replay_of(event: MouseEvent, is_swapped: bool) -> Option<(MOUSE_EVENT_FLAGS, i32)> {
    Some(match event.kind {
        MouseKind::LeftDown => (if is_swapped { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_LEFTDOWN }, 0),
        MouseKind::RightDown => (if is_swapped { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_RIGHTDOWN }, 0),
        MouseKind::MiddleDown => (MOUSEEVENTF_MIDDLEDOWN, 0),
        MouseKind::SideDown => (MOUSEEVENTF_XDOWN, event.amount),
        MouseKind::Wheel => (MOUSEEVENTF_WHEEL, event.amount),
        MouseKind::SidewaysWheel => (MOUSEEVENTF_HWHEEL, event.amount),
        MouseKind::Move | MouseKind::LeftUp | MouseKind::Other => return None,
    })
}

fn send(inputs: &[INPUT]) -> Result<(), Error> {
    // SAFETY: each input is of the type its union says.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() { Ok(()) } else { Err(Error::from_thread()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replayed_press_is_the_button_the_user_pressed() {
        for (kind, is_swapped, flags) in [
            (MouseKind::LeftDown, false, MOUSEEVENTF_LEFTDOWN),
            (MouseKind::RightDown, false, MOUSEEVENTF_RIGHTDOWN),
            (MouseKind::LeftDown, true, MOUSEEVENTF_RIGHTDOWN),
            (MouseKind::RightDown, true, MOUSEEVENTF_LEFTDOWN),
            (MouseKind::MiddleDown, true, MOUSEEVENTF_MIDDLEDOWN),
        ] {
            let event = MouseEvent { kind, at: PixelPoint::default(), amount: 0 };
            assert_eq!(replay_of(event, is_swapped), Some((flags, 0)), "{kind:?}, swapped: {is_swapped}");
        }
    }
}

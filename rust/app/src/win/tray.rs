//! The icon by the clock.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use fuse_ui::{SystemGuard, later, message_window, on_system};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::{
    ExtractIconExW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, HICON, IDI_APPLICATION, LoadIconW, MF_STRING, PostMessageW,
    RegisterWindowMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CONTEXTMENU,
    WM_LBUTTONDBLCLK, WM_NULL,
};
use windows::core::{HSTRING, w};

const TOLD: u32 = WM_APP + 2;
const ID: u32 = 1;

pub struct MenuItem {
    pub text: String,
    pub run: Box<dyn FnOnce()>,
}

impl MenuItem {
    pub fn new(text: impl Into<String>, run: impl FnOnce() + 'static) -> Self {
        Self { text: text.into(), run: Box::new(run) }
    }
}

/// Only on the UI thread.
pub struct Tray {
    shared: Rc<Shared>,
    _listening: SystemGuard,
}

struct Shared {
    icon: HICON,
    /// Windows' own icon must not be destroyed.
    is_own_icon: bool,
    text: RefCell<String>,
}

impl Tray {
    /// `menu` is asked each time it opens, and told whether Shift is held.
    pub fn new(text: &str, menu: impl Fn(bool) -> Vec<MenuItem> + 'static, on_double_click: impl Fn() + 'static) -> Self {
        let (icon, is_own_icon) = own_icon();
        let shared = Rc::new(Shared { icon, is_own_icon, text: RefCell::new(text.into()) });
        shared.add();
        // SAFETY: the string is a constant.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let (told, on_double_click) = (shared.clone(), Rc::new(on_double_click));
        let listening = on_system(move |message, w, l| match message {
            TOLD => match l.0 as u32 & 0xFFFF {
                WM_CONTEXTMENU => {
                    // SAFETY: a plain question.
                    let is_shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                    if let Some(run) = choose(menu(is_shift), at(w)) {
                        later(run);
                    }
                }
                WM_LBUTTONDBLCLK => {
                    let run = on_double_click.clone();
                    later(move || run());
                }
                _ => {}
            },
            // Explorer started again, or only now, and knows no icons.
            _ if message == taskbar_created => told.add(),
            _ => {}
        });
        Self { shared, _listening: listening }
    }

    /// Shown when the mouse points at the icon.
    pub fn describe(&self, text: &str) {
        *self.shared.text.borrow_mut() = text.into();
        self.shared.tell(NIM_MODIFY, self.shared.data());
    }

    /// A short message by the clock, for something that happened in the background.
    pub fn notify(&self, text: &str, is_problem: bool) {
        let mut data = self.shared.data();
        data.uFlags |= NIF_INFO;
        put(&mut data.szInfoTitle, "Fuse");
        put(&mut data.szInfo, text);
        data.dwInfoFlags = if is_problem { NIIF_WARNING } else { NIIF_INFO };
        self.shared.tell(NIM_MODIFY, data);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // Otherwise it stays by the clock until the mouse passes over it.
        self.shared.tell(NIM_DELETE, self.shared.data());
    }
}

impl Shared {
    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: message_window(),
            uID: ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TOLD,
            hIcon: self.icon,
            ..Default::default()
        };
        put(&mut data.szTip, &self.text.borrow());
        data
    }

    /// Fails while there is no taskbar yet; it is asked again when there is.
    fn add(&self) {
        let mut data = self.data();
        self.tell(NIM_ADD, data);
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        self.tell(NIM_SETVERSION, data);
    }

    fn tell(&self, what: NOTIFY_ICON_MESSAGE, data: NOTIFYICONDATAW) {
        // SAFETY: `data` says its size and outlives the call.
        let _ = unsafe { Shell_NotifyIconW(what, &data) };
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        if self.is_own_icon {
            // SAFETY: ours, and used by nobody any more.
            let _ = unsafe { DestroyIcon(self.icon) };
        }
    }
}

/// Cut to what fits, with a zero at the end.
fn put(into: &mut [u16], text: &str) {
    into.fill(0);
    let mut used = 0;
    for c in text.chars() {
        let next = used + c.len_utf16();
        if next >= into.len() {
            break;
        }
        c.encode_utf16(&mut into[used..next]);
        used = next;
    }
}

/// Where the icon was clicked, or where it is when the keyboard was used.
fn at(place: WPARAM) -> POINT {
    POINT { x: (place.0 & 0xFFFF) as u16 as i16 as i32, y: (place.0 >> 16 & 0xFFFF) as u16 as i16 as i32 }
}

fn own_icon() -> (HICON, bool) {
    let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::new());
    let mut icon = HICON::default();
    // SAFETY: the string outlives the call and `icon` is valid for writes.
    unsafe { ExtractIconExW(&HSTRING::from(program.as_path()), 0, None, Some(&mut icon), 1) };
    if !icon.is_invalid() {
        return (icon, true);
    }
    // SAFETY: a constant of Windows.
    (unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default(), false)
}

fn choose(items: Vec<MenuItem>, at: POINT) -> Option<Box<dyn FnOnce()>> {
    let window: HWND = message_window();
    // SAFETY: the menu is ours and destroyed once; the strings outlive the calls. Being in front lets a click elsewhere close the menu, and
    // the empty message lets it open again right after.
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (index, item) in items.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING, index + 1, &HSTRING::from(&item.text));
        }
        let _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0
    };
    items.into_iter().nth(usize::try_from(chosen).ok()?.checked_sub(1)?).map(|item| item.run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_to_what_windows_takes_and_never_inside_a_letter() {
        let mut room = [7u16; 4];
        put(&mut room, "ab");
        assert_eq!(room, [97, 98, 0, 0]);
        put(&mut room, "ab😀");
        assert_eq!(room, [97, 98, 0, 0]);
        put(&mut room, "abcdef");
        assert_eq!(room, [97, 98, 99, 0]);
    }

    #[test]
    fn a_place_left_of_the_main_screen_is_negative() {
        let place = at(WPARAM(0x0010_FFF6));
        assert_eq!((place.x, place.y), (-10, 16));
    }
}

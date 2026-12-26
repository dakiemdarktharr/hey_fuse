//! Microsoft Edge WebView2 inside one of Fuse's ordinary windows. It is a window of its own there: Fuse cannot draw over it, and only says
//! where it is.

mod com;

use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::rc::{Rc, Weak};

use fuse_contracts::Outcome;
use fuse_ui::{El, Key, Ordinary, Point, Rect, Size, drawing};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoTaskMemFree, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{BOOL, Error, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result, s};

use self::com::*;
use crate::windows::dialogs::Com;

/// Little room on many system drives; a design page is looked at once.
const ARGUMENTS: &str = "--disk-cache-size=62914560";

/// Opens an address in the user's own browser.
pub type OpenElsewhere = Box<dyn Fn(&str) -> Outcome<()>>;

pub struct Web {
    /// Where the page is in its window.
    pub el: El,
    window: OnceCell<Weak<Ordinary>>,
    browser: RefCell<Option<Rc<Browser>>>,
    is_closed: Cell<bool>,
    has_keyboard: Rc<Cell<bool>>,
    /// It had the keyboard when the user went to another window.
    had_keyboard: Cell<bool>,
    /// The last thing to go: the browser needs it until then.
    com: OnceCell<Com>,
}

/// One that has started.
pub struct Browser {
    controller: Controller,
    core: Core,
}

/// What a browser may do. Everything is off unless it says so.
#[derive(Clone, Copy, Default)]
pub struct Allowed {
    pub menus: bool,
    pub zoom: bool,
    /// Offers what the user wrote in other forms. Passwords are never kept.
    pub autofill: bool,
    /// The page tells Fuse things.
    pub messages: bool,
    /// Parts of the page move the window.
    pub title_bar: bool,
}

/// Text as part of a web address.
pub fn percent_encoded(text: &str) -> String {
    let mut address = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            address.push(b as char);
        } else {
            address += &format!("%{b:02X}");
        }
    }
    address
}

fn yes(is_on: bool) -> BOOL {
    is_on.into()
}

/// Text the browser made for us, freed after reading.
fn taken(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: text the browser gave away, closed by a zero, and read before it is freed.
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0 as _));
        copy
    }
}
fn asked(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> Option<String> {
    let mut text = PWSTR::null();
    get(&mut text).ok()?;
    Some(taken(text))
}

/// The loader Microsoft gives with WebView2, which stands beside the program. Kept for as long as the program runs.
fn loader() -> Result<CreateEnvironment> {
    let beside = || Some(std::env::current_exe().ok()?.parent()?.join("WebView2Loader.dll"));
    #[cfg(test)]
    let beside = || std::env::var_os("FUSE_WEBVIEW2_LOADER").map(std::path::PathBuf::from).or_else(beside);
    let file = beside().ok_or_else(|| Error::from_hresult(ERROR_FILE_NOT_FOUND.to_hresult()))?;
    // SAFETY: a full path, so no other folder is looked in, and the function has had this shape since it was published.
    unsafe {
        let library =
            LoadLibraryExW(&HSTRING::from(file.as_path()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let create = GetProcAddress(library, s!("CreateCoreWebView2EnvironmentWithOptions")).ok_or_else(Error::from_thread)?;
        Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnvironment>(create))
    }
}

impl Web {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            el: drawing(Size::default(), |_, _| {}).id("Web"),
            window: OnceCell::new(),
            browser: RefCell::default(),
            is_closed: Cell::default(),
            has_keyboard: Rc::default(),
            had_keyboard: Cell::default(),
            com: OnceCell::new(),
        })
    }

    /// Starts the browser in this window, which must be a real one, and puts `rules` on it before it shows anything. `done` hears how it
    /// went, unless it was closed meanwhile.
    ///
    /// Everything of Fuse's gives the same folder: two browsers with different options cannot share one.
    pub fn start(
        self: &Rc<Self>,
        window: &Rc<Ordinary>,
        folder: &Path,
        rules: impl FnOnce(&Rc<Browser>) -> Result<()> + 'static,
        done: impl FnOnce(Result<Rc<Browser>>) + 'static,
    ) {
        let me = self.clone();
        // Whoever is first to fail or finish takes it.
        let done = Rc::new(Cell::new(Some(done)));
        let last = done.clone();
        let finish = Rc::new(move |made: Result<Rc<Browser>>| {
            if let Some(done) = last.take().filter(|_| !me.is_closed.get()) {
                done(made);
            }
        });
        if let Err(error) = self.begin(window, folder, rules, finish.clone()) {
            finish(Err(error));
        }
    }

    fn begin(
        self: &Rc<Self>,
        window: &Rc<Ordinary>,
        folder: &Path,
        rules: impl FnOnce(&Rc<Browser>) -> Result<()> + 'static,
        finish: Rc<dyn Fn(Result<Rc<Browser>>)>,
    ) -> Result<()> {
        let hwnd = window.hwnd().ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))?;
        let create = loader()?;
        if self.com.get().is_none() {
            let _ = self.com.set(Com::start()?);
        }
        let _ = self.window.set(Rc::downgrade(window));
        self.follow(window);

        let (me, rules) = (self.clone(), Cell::new(Some(rules)));
        let told = finish.clone();
        let controller_made = ControllerMade::calling(move |error, made| {
            // SAFETY: null, or the controller that was asked for.
            let controller = unsafe { borrowed::<Controller>(&made) };
            let started =
                error.ok().and_then(|()| controller.cloned().ok_or_else(|| Error::from_hresult(E_POINTER))).and_then(|controller| {
                    let made = me.take(controller.clone(), rules.take());
                    if made.is_err() {
                        // SAFETY: a plain call. Nothing half ready stays.
                        let _ = unsafe { controller.close() };
                    }
                    made
                });
            told(started);
        });
        let environment_made = EnvironmentMade::calling(move |error, made| {
            // SAFETY: null, or the environment that was asked for; the window is ours, or gone, which only makes the call fail.
            let asked = error.ok().and_then(|()| unsafe {
                let environment = borrowed::<Environment>(&made).ok_or_else(|| Error::from_hresult(E_POINTER))?;
                environment.create_controller(hwnd, controller_made.as_raw())
            });
            if let Err(error) = asked {
                finish(Err(error));
            }
        });
        let options: IOptions = Options { arguments: ARGUMENTS }.into();
        // SAFETY: the loader copies the path, and holds the objects for as long as it needs them.
        unsafe { create(PCWSTR::null(), PCWSTR(HSTRING::from(folder).as_ptr()), options.as_raw(), environment_made.as_raw()) }.ok()
    }

    fn take(self: &Rc<Self>, controller: Controller, rules: Option<impl FnOnce(&Rc<Browser>) -> Result<()>>) -> Result<Rc<Browser>> {
        if self.is_closed.get() {
            return Err(Error::from_hresult(E_ABORT));
        }
        let mut core = None;
        // SAFETY: the results live through the calls, and the callbacks are held by the browser.
        let browser = unsafe {
            controller.get_core(&mut core)?;
            controller.cast::<Controller2>()?.put_default_background_color(Argb { a: 255, r: 0, g: 0, b: 0 })?;
            let mut token = 0;
            let (got, lost) = (self.has_keyboard.clone(), self.has_keyboard.clone());
            let got = OnFocus::calling(move |_, _| got.set(true));
            let lost = OnFocus::calling(move |_, _| lost.set(false));
            controller.add_got_focus(got.as_raw(), &mut token)?;
            controller.add_lost_focus(lost.as_raw(), &mut token)?;
            Rc::new(Browser { controller, core: core.ok_or_else(|| Error::from_hresult(E_POINTER))? })
        };
        if let Some(rules) = rules {
            rules(&browser)?;
        }
        *self.browser.borrow_mut() = Some(browser.clone());
        self.settle();
        Ok(browser)
    }

    /// Goes where its place in the window goes, and gets the keyboard back with the window.
    fn follow(self: &Rc<Self>, window: &Ordinary) {
        let me = Rc::downgrade(self);
        window.host().on_laid_out(move || {
            if let Some(me) = me.upgrade() {
                me.settle();
            }
        });
        let me = Rc::downgrade(self);
        window.on_activated(move |is_active| {
            let Some(me) = me.upgrade() else { return };
            if !is_active {
                me.had_keyboard.set(me.has_keyboard.get());
            } else if me.had_keyboard.get() {
                // After Windows has given it to the window itself.
                fuse_ui::later(move || me.focus());
            }
        });
    }

    /// Puts the browser where its element is now.
    pub fn settle(&self) {
        let (Some(browser), Some(window)) = (self.browser(), self.window.get().and_then(Weak::upgrade)) else { return };
        let (s, r) = (window.scale(), self.el.to_window().bounds(Rect::at(Point::default(), self.el.size())));
        let px = |v: f64| (v * s).round() as i32;
        let bounds = RECT { left: px(r.x), top: px(r.y), right: px(r.right()), bottom: px(r.bottom()) };
        // SAFETY: plain calls. They fail only when the browser has crashed, which shows as an empty place.
        unsafe {
            let _ = browser.controller.put_bounds(bounds);
            let _ = browser.controller.put_is_visible(yes(self.el.is_shown()));
        }
    }
    /// The window is elsewhere on the screen: the page's own lists and menus go along.
    pub fn moved(&self) {
        if let Some(browser) = self.browser() {
            // SAFETY: a plain call.
            let _ = unsafe { browser.controller.parent_moved() };
        }
    }
    pub fn focus(&self) {
        if let Some(browser) = self.browser().filter(|_| self.el.is_shown()) {
            // SAFETY: a plain call.
            let _ = unsafe { browser.controller.move_focus(FOCUS_BY_PROGRAM) };
        }
    }
    /// None until it has started, and once it is closed.
    pub fn browser(&self) -> Option<Rc<Browser>> {
        self.browser.borrow().clone()
    }
    /// Ends the browser's processes and frees their memory.
    pub fn close(&self) {
        self.is_closed.set(true);
        let browser = self.browser.borrow_mut().take();
        if let Some(browser) = browser {
            // SAFETY: a plain call, and nothing is asked of it afterwards.
            let _ = unsafe { browser.controller.close() };
        }
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        self.close();
    }
}

impl Browser {
    /// Developer tools, Fuse's own objects and the line at the bottom are never there.
    pub fn allow(&self, what: Allowed) -> Result<()> {
        let mut settings = None;
        // SAFETY: the result lives through the call.
        unsafe {
            self.core.get_settings(&mut settings)?;
            let settings = settings.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            settings.put_are_dev_tools_enabled(yes(false))?;
            settings.put_are_host_objects_allowed(yes(false))?;
            settings.put_is_status_bar_enabled(yes(false))?;
            settings.put_is_web_message_enabled(yes(what.messages))?;
            settings.put_are_default_context_menus_enabled(yes(what.menus))?;
            settings.put_is_zoom_control_enabled(yes(what.zoom))?;
            let forms = settings.cast::<Settings4>()?;
            forms.put_is_password_autosave_enabled(yes(false))?;
            forms.put_is_general_autofill_enabled(yes(what.autofill))?;
            if what.title_bar {
                settings.cast::<Settings9>()?.put_is_non_client_region_support_enabled(yes(true))?;
            }
        }
        Ok(())
    }

    /// Only addresses `may` agrees to are opened, by the page or by anyone.
    pub fn only_open(&self, may: impl Fn(&str) -> bool + 'static) -> Result<()> {
        let told = OnNavigation::calling(move |_, event| {
            // SAFETY: the browser's event, for as long as this call lasts.
            unsafe {
                let Some(event) = borrowed::<NavigationStarting>(&event) else { return };
                // An address that cannot be read is not opened.
                let is_fine = asked(|to| event.get_uri(to)).is_some_and(|address| may(&address));
                let _ = event.put_cancel(yes(!is_fine));
            }
        });
        // SAFETY: the browser holds the callback; the number is not needed.
        unsafe { self.core.add_navigation_starting(told.as_raw(), &mut 0) }
    }
    /// A page that wants another window gets none. `instead` hears which address it was for.
    pub fn no_new_windows(&self, instead: impl Fn(&str) + 'static) -> Result<()> {
        let told = OnNewWindow::calling(move |_, event| {
            // SAFETY: as in `only_open`.
            unsafe {
                let Some(event) = borrowed::<NewWindowRequested>(&event) else { return };
                let _ = event.put_handled(yes(true));
                if let Some(address) = asked(|to| event.get_uri(to)) {
                    instead(&address);
                }
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.core.add_new_window_requested(told.as_raw(), &mut 0) }
    }
    pub fn no_downloads(&self) -> Result<()> {
        let told = OnDownload::calling(|_, event| {
            // SAFETY: as in `only_open`.
            if let Some(event) = unsafe { borrowed::<DownloadStarting>(&event) } {
                let _ = unsafe { event.put_cancel(yes(true)) };
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.core.cast::<Core4>()?.add_download_starting(told.as_raw(), &mut 0) }
    }
    /// Not the camera, the microphone, the place, or anything else a page asks for.
    pub fn no_permissions(&self) -> Result<()> {
        let told = OnPermission::calling(|_, event| {
            // SAFETY: as in `only_open`.
            if let Some(event) = unsafe { borrowed::<PermissionRequested>(&event) } {
                let _ = unsafe { event.put_state(PERMISSION_DENY) };
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.core.add_permission_requested(told.as_raw(), &mut 0) }
    }
    pub fn no_other_apps(&self) -> Result<()> {
        let told = OnOtherApp::calling(|_, event| {
            // SAFETY: as in `only_open`.
            if let Some(event) = unsafe { borrowed::<LaunchingExternalUriScheme>(&event) } {
                let _ = unsafe { event.put_cancel(yes(true)) };
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.core.cast::<Core18>()?.add_launching_external_uri_scheme(told.as_raw(), &mut 0) }
    }
    /// What the page says to Fuse, when it is words.
    pub fn on_message(&self, told: impl Fn(&str) + 'static) -> Result<()> {
        let told = OnMessage::calling(move |_, event| {
            // SAFETY: as in `only_open`.
            unsafe {
                let Some(event) = borrowed::<WebMessageReceived>(&event) else { return };
                if let Some(message) = asked(|to| event.try_get_web_message_as_string(to)) {
                    told(&message);
                }
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.core.add_web_message_received(told.as_raw(), &mut 0) }
    }
    /// Shortcuts pressed while the page has the keyboard. Those `pressed` answers true to never reach the page.
    pub fn on_shortcut(&self, pressed: impl Fn(Key) -> bool + 'static) -> Result<()> {
        let told = OnKey::calling(move |_, event| {
            let (mut kind, mut key) = (0, 0);
            // SAFETY: as in `only_open`, and the results live through the calls.
            unsafe {
                let Some(event) = borrowed::<AcceleratorKeyPressed>(&event) else { return };
                let is_read = event.get_key_event_kind(&mut kind).is_ok() && event.get_virtual_key(&mut key).is_ok();
                if is_read && kind == KEY_DOWN && pressed(Key(key as u16)) {
                    let _ = event.put_handled(yes(true));
                }
            }
        });
        // SAFETY: as in `only_open`.
        unsafe { self.controller.add_accelerator_key_pressed(told.as_raw(), &mut 0) }
    }

    pub fn go_to(&self, address: &str) -> Result<()> {
        // SAFETY: the text lives through the call.
        unsafe { self.core.navigate(PCWSTR(HSTRING::from(address).as_ptr())) }
    }
    /// Shows a page of Fuse's own, at most 2 MB.
    pub fn show_page(&self, page: &str) -> Result<()> {
        // SAFETY: the text lives through the call.
        unsafe { self.core.navigate_to_string(PCWSTR(HSTRING::from(page).as_ptr())) }
    }
    /// The address of the page it shows.
    pub fn address(&self) -> Option<String> {
        // SAFETY: the result lives through the call.
        asked(|to| unsafe { self.core.get_source(to) })
    }

    /// A PNG of what the page shows.
    pub fn picture(&self, done: impl FnOnce(Result<Vec<u8>>) + 'static) {
        let done = Rc::new(Cell::new(Some(done)));
        let finish = move |made| {
            if let Some(done) = done.take() {
                done(made);
            }
        };
        // SAFETY: an empty stream in memory, held by the callback for as long as the browser writes to it.
        let asked = unsafe {
            SHCreateMemStream(None).ok_or_else(|| Error::from_hresult(E_OUTOFMEMORY)).and_then(|stream| {
                let (from, finish) = (stream.clone(), finish.clone());
                let captured = Captured::calling(move |error: HRESULT| finish(error.ok().and_then(|()| read(&from))));
                self.core.capture_preview(CAPTURE_PNG, raw_stream(&stream), captured.as_raw())
            })
        };
        if let Err(error) = asked {
            finish(Err(error));
        }
    }

    /// For the checks with a real browser: runs this in the page and gives its answer as JSON.
    #[cfg(test)]
    pub fn run(&self, script: &str, done: impl Fn(String) + 'static) {
        // SAFETY: the texts live through the calls.
        unsafe {
            let told = ScriptDone::calling(move |_, answer| done(answer.to_string().unwrap_or_default()));
            self.core.execute_script(PCWSTR(HSTRING::from(script).as_ptr()), told.as_raw()).unwrap();
        }
    }
    /// For the checks with a real browser: web messages, status bar, developer tools and host objects.
    #[cfg(test)]
    pub fn is_allowed(&self) -> [bool; 4] {
        let mut settings = None;
        let mut on = [BOOL::default(); 4];
        // SAFETY: the results live through the calls.
        unsafe {
            self.core.get_settings(&mut settings).unwrap();
            let settings = settings.unwrap();
            settings.get_is_web_message_enabled(&mut on[0]).unwrap();
            settings.get_is_status_bar_enabled(&mut on[1]).unwrap();
            settings.get_are_dev_tools_enabled(&mut on[2]).unwrap();
            settings.get_are_host_objects_allowed(&mut on[3]).unwrap();
        }
        on.map(BOOL::as_bool)
    }
}

fn read(stream: &IStream) -> Result<Vec<u8>> {
    let mut about = STATSTG::default();
    // SAFETY: the buffer is as large as what is asked for, and the results live through the calls.
    unsafe {
        stream.Stat(&mut about, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; about.cbSize as usize];
        let mut count = 0;
        stream.Read(bytes.as_mut_ptr().cast::<c_void>(), bytes.len() as u32, Some(&mut count)).ok()?;
        bytes.truncate(count as usize);
        Ok(bytes)
    }
}

/// Lets the browser and the window hear what came for them meanwhile.
#[cfg(test)]
pub fn pump(time: std::time::Duration) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let end = std::time::Instant::now() + time;
    let mut message = MSG::default();
    while std::time::Instant::now() < end {
        // SAFETY: the message lives through the calls.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

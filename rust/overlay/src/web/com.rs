//! The few interfaces of Microsoft Edge WebView2 that Fuse uses. Numbers and names are those of `WebView2.h`, version 1.0.4402.50. Only
//! the methods used are named; each is called by its place in the interface's table, which Microsoft never changes once published.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::thread::ThreadId;

use windows::Win32::Foundation::{E_OUTOFMEMORY, HWND, RECT, RPC_E_WRONG_THREAD, S_OK};
use windows::Win32::System::Com::{CoTaskMemAlloc, IStream};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, Result, implement, interface};

macro_rules! called {
    ($($(#[$doc:meta])* $name:ident $iid:literal { $($method:ident @ $place:literal ($($value:ident: $kind:ty),*);)* })*) => {$(
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone)]
        pub struct $name(IUnknown);

        // SAFETY: it is nothing but a pointer to an object with this interface, whose table starts like any other's.
        unsafe impl Interface for $name {
            type Vtable = IUnknown_Vtbl;
            const IID: GUID = GUID::from_u128($iid);
        }

        #[allow(dead_code)]
        impl $name {$(
            /// # Safety
            /// Every pointer must be fit for what the method does with it.
            pub unsafe fn $method(&self, $($value: $kind),*) -> Result<()> {
                type Method = unsafe extern "system" fn(*mut c_void, $($kind),*) -> HRESULT;
                let me = self.as_raw();
                // SAFETY: an object's first word points to its table, where this method has this place and shape.
                unsafe {
                    let table = *me.cast::<*const *const c_void>();
                    let method: Method = std::mem::transmute::<*const c_void, Method>(*table.add($place));
                    method(me, $($value),*).ok()
                }
            }
        )*}
    )*};
}

/// Where the browser writes the number of a registration, which Fuse never takes back.
pub type Token = *mut i64;
type Raw = *mut c_void;

called! {
    Environment 0xb96d755e_0319_4e92_a296_23436f46a1fc {
        create_controller @ 3 (parent: HWND, done: Raw);
    }
    /// The browser as a window.
    Controller 0x4d00c0d1_9434_4eb6_8078_8697a560334f {
        put_is_visible @ 4 (is_visible: BOOL);
        put_bounds @ 6 (bounds: RECT);
        move_focus @ 12 (reason: i32);
        add_got_focus @ 15 (told: Raw, token: Token);
        add_lost_focus @ 17 (told: Raw, token: Token);
        add_accelerator_key_pressed @ 19 (told: Raw, token: Token);
        parent_moved @ 23 ();
        close @ 24 ();
        get_core @ 25 (core: *mut Option<Core>);
    }
    Controller2 0xc979903e_d4ca_4228_92eb_47ee3fa96eab {
        put_default_background_color @ 27 (color: Argb);
    }
    /// The page in it.
    Core 0x76eceacb_0462_4d94_ac83_423a6793775e {
        get_settings @ 3 (settings: *mut Option<Settings>);
        get_source @ 4 (address: *mut PWSTR);
        navigate @ 5 (address: PCWSTR);
        navigate_to_string @ 6 (page: PCWSTR);
        add_navigation_starting @ 7 (told: Raw, token: Token);
        add_permission_requested @ 23 (told: Raw, token: Token);
        execute_script @ 29 (script: PCWSTR, done: Raw);
        capture_preview @ 30 (format: i32, to: Raw, done: Raw);
        add_web_message_received @ 34 (told: Raw, token: Token);
        add_new_window_requested @ 44 (told: Raw, token: Token);
    }
    Core4 0x20d02d59_6df2_42dc_bd06_f98a694b1302 {
        add_download_starting @ 75 (told: Raw, token: Token);
    }
    Core18 0x7a626017_28be_49b2_b865_3ba2b3522d90 {
        add_launching_external_uri_scheme @ 117 (told: Raw, token: Token);
    }
    Settings 0xe562e4f0_d7fa_43ac_8d71_c05150499f00 {
        get_is_web_message_enabled @ 5 (is_on: *mut BOOL);
        put_is_web_message_enabled @ 6 (is_on: BOOL);
        get_is_status_bar_enabled @ 9 (is_on: *mut BOOL);
        put_is_status_bar_enabled @ 10 (is_on: BOOL);
        get_are_dev_tools_enabled @ 11 (is_on: *mut BOOL);
        put_are_dev_tools_enabled @ 12 (is_on: BOOL);
        put_are_default_context_menus_enabled @ 14 (is_on: BOOL);
        get_are_host_objects_allowed @ 15 (is_on: *mut BOOL);
        put_are_host_objects_allowed @ 16 (is_on: BOOL);
        put_is_zoom_control_enabled @ 18 (is_on: BOOL);
    }
    Settings4 0xcb56846c_4168_4d53_b04f_03b6d6796ff2 {
        put_is_password_autosave_enabled @ 26 (is_on: BOOL);
        put_is_general_autofill_enabled @ 28 (is_on: BOOL);
    }
    Settings9 0x0528a73b_e92d_49f4_927a_e547dddaa37d {
        put_is_non_client_region_support_enabled @ 38 (is_on: BOOL);
    }
    NavigationStarting 0x5b495469_e119_438a_9b18_7604f25f2e49 {
        get_uri @ 3 (address: *mut PWSTR);
        put_cancel @ 8 (is_cancelled: BOOL);
    }
    NewWindowRequested 0x34acb11c_fc37_4418_9132_f9c21d1eafb9 {
        get_uri @ 3 (address: *mut PWSTR);
        put_handled @ 6 (is_handled: BOOL);
    }
    PermissionRequested 0x973ae2ef_ff18_4894_8fb2_3c758f046810 {
        put_state @ 7 (state: i32);
    }
    DownloadStarting 0xe99bbe21_43e9_4544_a732_282764eafa60 {
        put_cancel @ 5 (is_cancelled: BOOL);
    }
    LaunchingExternalUriScheme 0x07d1a6c3_7175_4ba1_9306_e593ca07e46c {
        put_cancel @ 7 (is_cancelled: BOOL);
    }
    WebMessageReceived 0x0f99a40c_e962_4207_9e92_e3d542eff849 {
        try_get_web_message_as_string @ 5 (message: *mut PWSTR);
    }
    AcceleratorKeyPressed 0x9f760f8a_fb79_42be_9990_7b56900fa9c7 {
        get_key_event_kind @ 3 (kind: *mut i32);
        get_virtual_key @ 4 (key: *mut u32);
        put_handled @ 8 (is_handled: BOOL);
    }
}

pub const PERMISSION_DENY: i32 = 2;
pub const CAPTURE_PNG: i32 = 0;
pub const FOCUS_BY_PROGRAM: i32 = 0;
pub const KEY_DOWN: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Argb {
    pub a: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// A thing of this thread in an object that may, as far as the compiler knows, go to any. The browser calls and frees on the thread it was
/// started on; another one would find nothing here.
pub struct Here<T> {
    thread: ThreadId,
    thing: ManuallyDrop<T>,
}

// SAFETY: `get` and the drop touch the thing only on the thread it was made on.
unsafe impl<T> Send for Here<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for Here<T> {}

impl<T> Here<T> {
    pub fn new(thing: T) -> Self {
        Self { thread: std::thread::current().id(), thing: ManuallyDrop::new(thing) }
    }
    fn get(&self) -> Option<&T> {
        (self.thread == std::thread::current().id()).then_some(&*self.thing)
    }
}

impl<T> Drop for Here<T> {
    fn drop(&mut self) {
        if self.thread == std::thread::current().id() {
            // SAFETY: dropped once, here.
            unsafe { ManuallyDrop::drop(&mut self.thing) };
        }
    }
}

/// Objects the browser calls back. Each is only a function; what the browser hands over is valid for as long as the call lasts.
macro_rules! heard {
    ($($iid:literal $trait:ident $trait_impl:ident $object:ident $object_impl:ident ($($value:ident: $kind:ty),*);)*) => {$(
        #[interface($iid)]
        pub unsafe trait $trait: IUnknown {
            unsafe fn invoke(&self, $($value: $kind),*) -> HRESULT;
        }
        #[implement($trait)]
        pub struct $object(Here<Box<dyn Fn($($kind),*)>>);
        impl $object {
            pub fn calling(told: impl Fn($($kind),*) + 'static) -> $trait {
                Self(Here::new(Box::new(told))).into()
            }
        }
        impl $trait_impl for $object_impl {
            unsafe fn invoke(&self, $($value: $kind),*) -> HRESULT {
                let Some(told) = self.0.get() else { return RPC_E_WRONG_THREAD };
                told($($value),*);
                S_OK
            }
        }
    )*};
}

heard! {
    "4e8a3389-c9d8-4bd2-b6b5-124fee6cc14d" IEnvironmentMade IEnvironmentMade_Impl EnvironmentMade EnvironmentMade_Impl (error: HRESULT, made: Raw);
    "6c4819f3-c9b7-4260-8127-c9f5bde7f68c" IControllerMade IControllerMade_Impl ControllerMade ControllerMade_Impl (error: HRESULT, made: Raw);
    "9adbe429-f36d-432b-9ddc-f8881fbd76e3" IOnNavigation IOnNavigation_Impl OnNavigation OnNavigation_Impl (from: Raw, event: Raw);
    "15e1c6a3-c72a-4df3-91d7-d097fbec6bfd" IOnPermission IOnPermission_Impl OnPermission OnPermission_Impl (from: Raw, event: Raw);
    "d4c185fe-c81c-4989-97af-2d3fa7ab5651" IOnNewWindow IOnNewWindow_Impl OnNewWindow OnNewWindow_Impl (from: Raw, event: Raw);
    "efedc989-c396-41ca-83f7-07f845a55724" IOnDownload IOnDownload_Impl OnDownload OnDownload_Impl (from: Raw, event: Raw);
    "74f712e0-8165-43a9-a13f-0cce597e75df" IOnOtherApp IOnOtherApp_Impl OnOtherApp OnOtherApp_Impl (from: Raw, event: Raw);
    "57213f19-00e6-49fa-8e07-898ea01ecbd2" IOnMessage IOnMessage_Impl OnMessage OnMessage_Impl (from: Raw, event: Raw);
    "b29c7e28-fa79-41a8-8e44-65811c76dcb2" IOnKey IOnKey_Impl OnKey OnKey_Impl (from: Raw, event: Raw);
    "05ea24bd-6452-4926-9014-4b82b498135d" IOnFocus IOnFocus_Impl OnFocus OnFocus_Impl (from: Raw, event: Raw);
    "697e05e9-3d8f-45fa-96f4-8ffe1ededaf5" ICaptured ICaptured_Impl Captured Captured_Impl (error: HRESULT);
    "49511172-cc67-4bca-9923-137112f4c4cc" IScriptDone IScriptDone_Impl ScriptDone ScriptDone_Impl (error: HRESULT, answer: PCWSTR);
}

/// The thing itself, for as long as the call it came with lasts.
///
/// # Safety
/// `raw` is null or points to an object with this interface.
pub unsafe fn borrowed<T: Interface>(raw: &Raw) -> Option<&T> {
    // SAFETY: as said above.
    unsafe { T::from_raw_borrowed(raw) }
}

#[interface("2fde08a8-1e9a-4766-8c05-95a9ceb9d1c5")]
pub unsafe trait IOptions: IUnknown {
    unsafe fn get_additional_browser_arguments(&self, value: *mut PWSTR) -> HRESULT;
    unsafe fn put_additional_browser_arguments(&self, value: PCWSTR) -> HRESULT;
    unsafe fn get_language(&self, value: *mut PWSTR) -> HRESULT;
    unsafe fn put_language(&self, value: PCWSTR) -> HRESULT;
    unsafe fn get_target_compatible_browser_version(&self, value: *mut PWSTR) -> HRESULT;
    unsafe fn put_target_compatible_browser_version(&self, value: PCWSTR) -> HRESULT;
    unsafe fn get_allow_single_sign_on(&self, value: *mut BOOL) -> HRESULT;
    unsafe fn put_allow_single_sign_on(&self, value: BOOL) -> HRESULT;
}

/// What the browser is started with.
#[implement(IOptions)]
pub struct Options {
    pub arguments: &'static str,
}

/// The version this file was written against.
const MADE_FOR: &str = "159.0.4402.50";

/// A copy that whoever asked frees.
fn give(text: &str, to: *mut PWSTR) -> HRESULT {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the copy is as large as what goes into it, and `to` is where the browser wants it.
    unsafe {
        let copy = CoTaskMemAlloc(units.len() * 2).cast::<u16>();
        if copy.is_null() {
            return E_OUTOFMEMORY;
        }
        copy.copy_from_nonoverlapping(units.as_ptr(), units.len());
        to.write(PWSTR(copy));
    }
    S_OK
}

impl IOptions_Impl for Options_Impl {
    unsafe fn get_additional_browser_arguments(&self, value: *mut PWSTR) -> HRESULT {
        give(self.arguments, value)
    }
    unsafe fn put_additional_browser_arguments(&self, _: PCWSTR) -> HRESULT {
        S_OK
    }
    unsafe fn get_language(&self, value: *mut PWSTR) -> HRESULT {
        // SAFETY: where the browser wants it. None is the language of Windows.
        unsafe { value.write(PWSTR::null()) };
        S_OK
    }
    unsafe fn put_language(&self, _: PCWSTR) -> HRESULT {
        S_OK
    }
    unsafe fn get_target_compatible_browser_version(&self, value: *mut PWSTR) -> HRESULT {
        give(MADE_FOR, value)
    }
    unsafe fn put_target_compatible_browser_version(&self, _: PCWSTR) -> HRESULT {
        S_OK
    }
    unsafe fn get_allow_single_sign_on(&self, value: *mut BOOL) -> HRESULT {
        // SAFETY: where the browser wants it.
        unsafe { value.write(false.into()) };
        S_OK
    }
    unsafe fn put_allow_single_sign_on(&self, _: BOOL) -> HRESULT {
        S_OK
    }
}

/// `CreateCoreWebView2EnvironmentWithOptions` of the loader.
pub type CreateEnvironment = unsafe extern "system" fn(PCWSTR, PCWSTR, Raw, Raw) -> HRESULT;

pub fn raw_stream(stream: &IStream) -> Raw {
    stream.as_raw()
}

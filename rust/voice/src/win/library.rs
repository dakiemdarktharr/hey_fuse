//! Loads the speech libraries that ship beside Fuse.

use std::ffi::CStr;
use std::path::Path;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
};
use windows::core::{HSTRING, PCSTR};

/// A DLL that stays loaded until Fuse exits. The speech libraries keep threads of their own, so unloading them is not safe.
pub struct Library {
    module: HMODULE,
    path: String,
}

impl Library {
    /// `path` is absolute: Windows has an older `onnxruntime.dll` of its own, which a bare name could find.
    pub fn load(path: &Path) -> Result<Self, String> {
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        // SAFETY: runs the start-up code of the libraries Fuse ships; the string outlives the call.
        let module = unsafe { LoadLibraryExW(&HSTRING::from(path), None, flags) };
        let path = path.display().to_string();
        module.map(|module| Self { module, path: path.clone() }).map_err(|e| format!("{path} could not be loaded: {}", e.message()))
    }

    /// The address of an exported function, as the function type `F`.
    ///
    /// # Safety
    /// `F` must be an `extern "C"` function pointer type with the signature the library gives this function.
    pub unsafe fn function<F: Copy>(&self, name: &CStr) -> Result<F, String> {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        // SAFETY: the module is never unloaded and the name ends with a zero.
        let address = unsafe { GetProcAddress(self.module, PCSTR(name.as_ptr().cast())) };
        let address = address.ok_or_else(|| format!("{} has no function {}.", self.path, name.to_string_lossy()))?;
        // SAFETY: both are function pointers of the same size; the caller vouches for the signature.
        Ok(unsafe { std::mem::transmute_copy(&address) })
    }
}

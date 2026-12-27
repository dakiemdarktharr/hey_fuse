use std::ffi::c_void;
use std::ptr;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
    WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

/// How long each part of a request may take, in milliseconds.
const PATIENCE: i32 = 15_000;

/// Sends JSON to a secure address and returns the status it was answered with. Follows the proxy and certificate settings of Windows.
pub fn post_json(host: &str, path: &str, json: &str) -> Result<u32, String> {
    // SAFETY: the strings outlive the calls, each handle is open while it is used, and all are closed as they leave, the request first.
    unsafe {
        let session = Handle::of(WinHttpOpen(PCWSTR::null(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE).map_err(said)?;
        let connection = Handle::of(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let path = HSTRING::from(path);
        let request = WinHttpOpenRequest(connection.0, w!("POST"), &path, PCWSTR::null(), PCWSTR::null(), ptr::null(), WINHTTP_FLAG_SECURE);
        let request = Handle::of(request)?;
        let header: Vec<u16> = "Content-Type: application/json; charset=utf-8".encode_utf16().collect();
        let length = u32::try_from(json.len()).map_err(|e| e.to_string())?;
        WinHttpSendRequest(request.0, Some(&header), Some(json.as_ptr().cast()), length, length, 0).map_err(said)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut()).map_err(said)?;
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, what, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, ptr::null_mut()).map_err(said)?;
        Ok(status)
    }
}

fn said(e: Error) -> String {
    e.message()
}

struct Handle(*mut c_void);

impl Handle {
    fn of(raw: *mut c_void) -> Result<Self, String> {
        if raw.is_null() { Err(said(Error::from_thread())) } else { Ok(Self(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: ours, and closed only here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

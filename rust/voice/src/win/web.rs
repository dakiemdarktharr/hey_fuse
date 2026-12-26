//! Downloads through WinHTTP, which follows the proxy and certificate settings of Windows.

use std::ffi::c_void;
use std::io::{self, Read};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use fuse_contracts::{Cancel, CancelGuard};
use windows::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
    WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

/// The answer to a request, before its body has arrived.
pub struct Reply {
    pub status: u16,
    /// Reading fails once the request's [`Cancel`] is cancelled, also when it was already waiting for bytes.
    pub body: Box<dyn Read>,
}

/// Fetches files. A trait so that tests need no network.
pub trait Web: Send + Sync {
    /// `from` asks for the bytes from there on; a server that can do that answers 206. Waits for as long as it takes, or until cancelled.
    fn get(&self, url: &str, from: Option<u64>, cancel: &Cancel) -> io::Result<Reply>;
}

pub struct WinWeb;

impl Web for WinWeb {
    fn get(&self, url: &str, from: Option<u64>, cancel: &Cancel) -> io::Result<Reply> {
        let address = Address::of(url)?;
        // SAFETY: the strings outlive the call.
        let session =
            Handle::of(unsafe { WinHttpOpen(PCWSTR::null(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0) })?;
        // SAFETY: the handle is open. No limits: the caller decides how long silence may last.
        unsafe { WinHttpSetTimeouts(session.raw, 0, 0, 0, 0) }.map_err(os)?;
        // SAFETY: the handle is open and the string outlives the call.
        let connection = Handle::of(unsafe { WinHttpConnect(session.raw, &HSTRING::from(&address.host), address.port, 0) })?;
        let flags = if address.is_secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        // SAFETY: as above; no accept types are given.
        let request = Handle::of(unsafe {
            let path = HSTRING::from(&address.path);
            WinHttpOpenRequest(connection.raw, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), ptr::null(), flags)
        })?;
        let request = Arc::new(request);
        let on_cancel = {
            let request = request.clone();
            // Closing the request is WinHTTP's way to end a call that is waiting on another thread.
            cancel.on_cancel(move || request.close())
        };
        let mut body = Body { on_cancel, request, connection, session, cancel: cancel.clone(), left: None };

        let range: Option<Vec<u16>> = from.map(|from| format!("Range: bytes={from}-").encode_utf16().collect());
        body.still_open()?;
        // SAFETY: the request is open, or was closed an instant ago, which WinHTTP answers with an error. The header has its length.
        unsafe { WinHttpSendRequest(body.request.raw, range.as_deref(), None, 0, 0, 0) }.map_err(os)?;
        body.still_open()?;
        // SAFETY: as above.
        unsafe { WinHttpReceiveResponse(body.request.raw, ptr::null_mut()) }.map_err(os)?;
        let mut status = 0u32;
        body.header(WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, &mut status)?;
        let mut length = 0u64;
        // A server need not say how much is coming.
        body.left = body.header(WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64, &mut length).is_ok().then_some(length);
        Ok(Reply { status: status as u16, body: Box::new(body) })
    }
}

fn os(e: Error) -> io::Error {
    io::Error::other(e.message())
}

struct Address {
    host: String,
    path: String,
    port: u16,
    is_secure: bool,
}

impl Address {
    fn of(url: &str) -> io::Result<Self> {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length without a pointer asks for a pointer into the address itself.
        let mut parts = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            dwHostNameLength: u32::MAX,
            dwUrlPathLength: u32::MAX,
            dwExtraInfoLength: u32::MAX,
            ..Default::default()
        };
        // SAFETY: the slice carries its length and outlives the parts that point into it.
        unsafe { WinHttpCrackUrl(&wide, 0, &mut parts) }.map_err(os)?;
        let text = |start: *const u16, length: u32| {
            if start.is_null() {
                return String::new();
            }
            // SAFETY: Windows gives a pointer into `wide` and the length of the part there.
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(start, length as usize) })
        };
        Ok(Self {
            host: text(parts.lpszHostName.0, parts.dwHostNameLength),
            path: text(parts.lpszUrlPath.0, parts.dwUrlPathLength) + &text(parts.lpszExtraInfo.0, parts.dwExtraInfoLength),
            port: parts.nPort,
            is_secure: parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS,
        })
    }
}

struct Handle {
    raw: *mut c_void,
    is_closed: AtomicBool,
}

// SAFETY: WinHTTP handles may be used and closed from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    fn of(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() { Err(os(Error::from_thread())) } else { Ok(Self { raw, is_closed: AtomicBool::new(false) }) }
    }

    fn close(&self) {
        if !self.is_closed.swap(true, SeqCst) {
            // SAFETY: ours, and closed only once.
            let _ = unsafe { WinHttpCloseHandle(self.raw) };
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.close();
    }
}

/// The fields are dropped in this order: the request before the connection and session it belongs to.
struct Body {
    #[expect(dead_code, reason = "held so that cancelling closes the request")]
    on_cancel: CancelGuard,
    request: Arc<Handle>,
    #[expect(dead_code, reason = "held open for the request")]
    connection: Handle,
    #[expect(dead_code, reason = "held open for the request")]
    session: Handle,
    cancel: Cancel,
    /// Bytes still to come, when the server said how many there are.
    left: Option<u64>,
}

impl Body {
    fn still_open(&self) -> io::Result<()> {
        self.cancel.check().map_err(|_| io::Error::other("The request was cancelled."))
    }

    fn header<T: Copy>(&self, which: u32, value: &mut T) -> io::Result<()> {
        self.still_open()?;
        let mut size = size_of::<T>() as u32;
        // SAFETY: the value is valid for writes of the size given, and a number of that size is what `which` asks for.
        unsafe {
            WinHttpQueryHeaders(self.request.raw, which, PCWSTR::null(), Some(ptr::from_mut(value).cast()), &mut size, ptr::null_mut())
        }
        .map_err(os)
    }
}

impl Read for Body {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.still_open()?;
        let room = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut read = 0;
        // SAFETY: the buffer is valid for writes of the length given; for the handle see `get`.
        unsafe { WinHttpReadData(self.request.raw, buffer.as_mut_ptr().cast(), room, &mut read) }.map_err(os)?;
        if let Some(left) = &mut self.left {
            if read == 0 && room > 0 && *left > 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "The connection closed before the whole file had arrived."));
            }
            *left = left.saturating_sub(read.into());
        }
        Ok(read as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    /// A server on this PC that answers each connection with the next text, and tells what it was asked.
    fn serve(answers: Vec<&'static str>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let thread = thread::spawn(move || {
            let mut asked = vec![];
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                asked.push(lines.map(Result::unwrap).take_while(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"));
                stream.write_all(answer.as_bytes()).unwrap();
            }
            asked
        });
        (root, thread)
    }

    #[test]
    fn a_file_is_continued_where_it_stopped_also_after_a_redirect() {
        let (root, server) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: /real?x=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\nConnection: close\r\n\r\nworld",
        ]);
        let mut reply = WinWeb.get(&(root + "/a/file.bin"), Some(6), &Cancel::new()).unwrap();
        let mut text = String::new();
        reply.body.read_to_string(&mut text).unwrap();
        assert_eq!((reply.status, text.as_str()), (206, "world"));
        let asked = server.join().unwrap();
        assert!(asked[0].starts_with("GET /a/file.bin ") && asked[1].starts_with("GET /real?x=1 "), "{asked:?}");
        assert!(asked.iter().all(|request| request.contains("Range: bytes=6-")), "{asked:?}");
    }

    #[test]
    fn a_missing_file_and_a_cut_connection_are_told_apart_from_a_whole_file() {
        let (root, server) = serve(vec![
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 50\r\nConnection: close\r\n\r\nonly this",
        ]);
        assert_eq!(WinWeb.get(&root, None, &Cancel::new()).unwrap().status, 404);
        let mut cut = WinWeb.get(&root, None, &Cancel::new()).unwrap();
        assert!(cut.body.read_to_end(&mut vec![]).is_err());
        server.join().unwrap();
        assert!(WinWeb.get(&root, None, &Cancel::new()).is_err()); // nobody listens any more
    }

    #[test]
    fn cancelling_ends_a_request_that_waits_for_an_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let cancel = Cancel::new();
        let stop = {
            let cancel = cancel.clone();
            thread::spawn(move || {
                let silent = listener.accept().unwrap();
                thread::sleep(Duration::from_millis(100));
                cancel.cancel();
                silent
            })
        };
        let started = Instant::now();
        assert!(WinWeb.get(&url, None, &cancel).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        stop.join().unwrap();
    }
}

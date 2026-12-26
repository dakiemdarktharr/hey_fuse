//! As much of an HTTP/1.1 server as the plugin needs: small POSTs from a browser window on this PC, one per connection.
//! The plugin does not use a websocket, so a websocket library would not help here. Anything unusual is refused rather than guessed.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
pub const MAX_BODY: usize = 2 * 1024 * 1024;
/// For a whole request to arrive. The plugin sends one in moments; a stranger must not hold a thread for long.
const READ_LIMIT: Duration = Duration::from_secs(10);
/// Without any progress, while an answer with pictures is on its way.
const WRITE_LIMIT: Duration = Duration::from_secs(30);
/// How much of a refused body is still read, so that the caller gets to see the refusal.
const MAX_REST: u64 = 16 * 1024 * 1024;
const REST_LIMIT: Duration = Duration::from_secs(2);
/// A browser opens a few connections at a time. More than this is somebody's flood.
const MAX_CALLERS: usize = 256;

pub struct Request {
    /// Without what follows a question mark.
    pub path: String,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub struct Answer {
    status: u16,
    body: Vec<u8>,
    /// Whether any page may read it.
    is_open: bool,
}

impl Answer {
    pub fn status(status: u16) -> Self {
        Self { status, body: vec![], is_open: true }
    }
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self { status: 200, body: body.into(), is_open: true }
    }
    /// To somebody who did not even call Fuse by its name.
    fn closed(status: u16) -> Self {
        Self { is_open: false, ..Self::status(status) }
    }
}

/// Listens on this PC only, until dropped.
pub struct HttpServer {
    is_closed: Arc<AtomicBool>,
    accepting: Vec<(SocketAddr, JoinHandle<()>)>,
}

impl HttpServer {
    /// Serves what is under `root`, such as "/figma/". `answer` runs on a thread of the caller's own and may take its time.
    pub fn open(port: u16, root: &'static str, answer: impl Fn(Request) -> Answer + Send + Sync + 'static) -> io::Result<Self> {
        // "localhost" is either of the two, and the browser picks.
        let mut listeners = vec![TcpListener::bind((Ipv4Addr::LOCALHOST, port))?];
        match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            Ok(listener) => listeners.push(listener),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse || e.kind() == io::ErrorKind::PermissionDenied => return Err(e),
            Err(_) => {} // this PC has IPv6 turned off, so the browser cannot pick it either
        }
        let mut server = Self { is_closed: Arc::default(), accepting: vec![] };
        let site = Arc::new(Site { host: format!("localhost:{port}"), root, answer: Box::new(answer), callers: AtomicUsize::new(0) });
        for listener in listeners {
            let address = listener.local_addr()?;
            let (site, is_closed) = (site.clone(), server.is_closed.clone());
            let accepting = thread::Builder::new().name("Fuse Figma".into()).spawn(move || accept(&listener, &site, &is_closed))?;
            server.accepting.push((address, accepting));
        }
        Ok(server)
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.is_closed.store(true, SeqCst);
        for (address, accepting) in self.accepting.drain(..) {
            // The thread sleeps until somebody calls. Joined, so the port is free afterwards.
            if TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok() {
                let _ = accepting.join();
            }
        }
    }
}

struct Site {
    /// The only name Fuse answers to. A page that points a name of its own at this PC is sent away.
    host: String,
    root: &'static str,
    answer: Box<dyn Fn(Request) -> Answer + Send + Sync>,
    callers: AtomicUsize,
}

fn accept(listener: &TcpListener, site: &Arc<Site>, is_closed: &AtomicBool) {
    loop {
        let caller = listener.accept();
        if is_closed.load(SeqCst) {
            return;
        }
        let Ok((stream, _)) = caller else {
            thread::sleep(Duration::from_millis(100)); // that caller gave up before being let in
            continue;
        };
        if site.callers.fetch_add(1, SeqCst) >= MAX_CALLERS {
            site.callers.fetch_sub(1, SeqCst);
            continue;
        }
        let ours = site.clone();
        let serving = thread::Builder::new().name("Fuse Figma caller".into()).stack_size(256 * 1024).spawn(move || {
            let _leave = Leave(&ours.callers);
            // An error is mostly a plugin closed while Fuse was answering.
            let _ = ours.serve(&stream);
        });
        if serving.is_err() {
            site.callers.fetch_sub(1, SeqCst);
        }
    }
}

struct Leave<'a>(&'a AtomicUsize);

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

impl Site {
    fn serve(&self, stream: &TcpStream) -> io::Result<()> {
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(WRITE_LIMIT))?;
        let mut reader = Timed { stream, until: Instant::now() + READ_LIMIT };
        let mut is_all_read = false;
        let answer = match read_head(&mut reader)? {
            Some((head, rest)) => self.respond(&head, rest, &mut reader, &mut is_all_read)?,
            None => Answer::closed(400),
        };
        write(stream, &answer)?;
        // Said outright: a program that Fuse started in the meantime may have inherited the socket, and closing here would not end it.
        stream.shutdown(Shutdown::Write)?;
        if !is_all_read {
            // Closing with something unread would tear the answer away from the caller.
            reader.until = Instant::now() + REST_LIMIT;
            io::copy(&mut reader.take(MAX_REST), &mut io::sink())?;
        }
        Ok(())
    }

    fn respond(&self, head: &Head, rest: Vec<u8>, reader: &mut Timed, is_all_read: &mut bool) -> io::Result<Answer> {
        if !head.host.as_ref().is_some_and(|host| host.eq_ignore_ascii_case(&self.host)) {
            return Ok(Answer::closed(400));
        }
        if !head.path.starts_with(self.root) {
            return Ok(Answer::closed(404));
        }
        if head.method == "OPTIONS" {
            return Ok(Answer::status(204));
        }
        if head.method != "POST" {
            return Ok(Answer::status(405));
        }
        let length = match head.length {
            Length::Of(length) => length,
            Length::Missing => return Ok(Answer::status(411)),
            Length::Wrong => return Ok(Answer::closed(400)),
        };
        if length > MAX_BODY {
            return Ok(Answer::status(413));
        }
        let mut body = rest;
        body.truncate(length);
        let missing = (length - body.len()) as u64;
        reader.take(missing).read_to_end(&mut body)?;
        if body.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        *is_all_read = true;
        Ok((self.answer)(Request { path: head.path.clone(), body }))
    }
}

/// Reads until a moment, however slowly the caller drips.
struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Timed<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(1) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

#[derive(Debug, PartialEq)]
enum Length {
    Of(usize),
    Missing,
    Wrong,
}

#[derive(Debug, PartialEq)]
struct Head {
    method: String,
    path: String,
    host: Option<String>,
    length: Length,
}

/// The head, and what of the body came with it. `None` when it is too long or is no HTTP.
fn read_head(reader: &mut Timed) -> io::Result<Option<(Head, Vec<u8>)>> {
    const END: &[u8] = b"\r\n\r\n";
    let mut data = vec![];
    let mut buffer = [0; 4096];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let from = data.len().saturating_sub(END.len() - 1);
        data.extend_from_slice(&buffer[..read]);
        if let Some(at) = data[from..].windows(END.len()).position(|w| w == END) {
            let rest = data.split_off(from + at + END.len());
            data.truncate(from + at);
            let head = if data.len() > MAX_HEAD { None } else { parse_head(&data) };
            return Ok(head.map(|head| (head, rest)));
        }
        if data.len() > MAX_HEAD {
            return Ok(None);
        }
    }
}

fn parse_head(head: &[u8]) -> Option<Head> {
    let mut lines = std::str::from_utf8(head).ok()?.split("\r\n");
    let mut start = lines.next()?.split(' ');
    let (method, target, version) = (start.next()?, start.next()?, start.next()?);
    if start.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return None;
    }
    let (mut host, mut length) = (None, Length::Missing);
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let value = value.trim_matches([' ', '\t']);
        if name.is_empty() || name.contains([' ', '\t']) {
            return None;
        }
        if name.eq_ignore_ascii_case("host") && host.replace(value.to_owned()).is_some() {
            return None;
        }
        if name.eq_ignore_ascii_case("content-length") {
            let is_number = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
            length = match (length, value.parse()) {
                (Length::Missing, Ok(bytes)) if is_number => Length::Of(bytes),
                _ => Length::Wrong,
            };
        }
    }
    let path = target.split('?').next().unwrap_or_default().to_owned();
    Some(Head { method: method.to_owned(), path, host, length })
}

fn write(mut stream: &TcpStream, answer: &Answer) -> io::Result<()> {
    let reason = match answer.status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Request Entity Too Large",
        _ => "",
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\nConnection: close\r\n", answer.status);
    if answer.is_open {
        // Plugin windows have no origin of their own, so the browser needs "*". The proofs are what keeps other pages out.
        head += "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\n\
                 Access-Control-Allow-Private-Network: true\r\nCache-Control: no-store\r\n";
    }
    if !answer.body.is_empty() {
        head += "Content-Type: text/plain; charset=utf-8\r\n";
    }
    if answer.status != 204 {
        head += &format!("Content-Length: {}\r\n", answer.body.len());
    }
    head += "\r\n";
    let mut message = head.into_bytes();
    message.extend_from_slice(&answer.body);
    stream.write_all(&message)
}

/// A plain caller for tests.
#[cfg(test)]
pub mod client {
    use std::io::{BufRead, BufReader};

    use super::*;

    /// Sends the text as it is and returns the status, the head and the body.
    pub fn exchange(address: SocketAddr, request: &[u8]) -> io::Result<(u16, String, String)> {
        let mut stream = TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(40)))?;
        stream.write_all(request)?;
        let mut reader = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if reader.read_line(&mut head)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        // Another server may keep the connection open after its answer.
        let length = head.lines().find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("content-length")));
        let length = length.and_then(|(_, value)| value.trim().parse().ok()).unwrap_or(u64::MAX);
        let mut body = String::new();
        reader.take(length).read_to_string(&mut body)?;
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or(io::ErrorKind::InvalidData)?;
        Ok((status, head, body))
    }

    pub fn post(port: u16, path: &str, body: &str) -> io::Result<(u16, String)> {
        let request = format!("POST {path} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        exchange((Ipv4Addr::LOCALHOST, port).into(), request.as_bytes()).map(|(status, _, body)| (status, body))
    }
}

#[cfg(test)]
mod tests {
    use super::client::{exchange, post};
    use super::*;
    use crate::testing::free_port;

    fn echo() -> (HttpServer, u16) {
        let port = free_port();
        let answer = |r: Request| if r.path == "/figma/echo" { Answer::ok(r.body) } else { Answer::status(404) };
        (HttpServer::open(port, "/figma/", answer).unwrap(), port)
    }

    fn raw(port: u16, request: &str) -> (u16, String, String) {
        exchange((Ipv4Addr::LOCALHOST, port).into(), request.as_bytes()).unwrap()
    }

    #[test]
    fn answers_posts_on_both_names_of_this_pc_with_the_headers_a_plugin_needs() {
        let (_server, port) = echo();
        let request = format!("POST /figma/echo?x=1 HTTP/1.1\r\nhOST: LocalHost:{port}\r\ncontent-length: 5\r\n\r\nChào");
        for address in [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), (Ipv6Addr::LOCALHOST, port).into()] {
            let (status, head, body) = exchange(address, request.as_bytes()).unwrap();
            assert_eq!((status, body.as_str()), (200, "Chào"));
            for line in [
                "Access-Control-Allow-Origin: *",
                "Access-Control-Allow-Headers: Content-Type",
                "Access-Control-Allow-Private-Network: true",
                "Cache-Control: no-store",
                "Content-Type: text/plain; charset=utf-8",
                "Content-Length: 5",
            ] {
                assert!(head.lines().any(|l| l == line), "{line} is missing in {head}");
            }
        }
        let (status, head, _) = raw(port, &format!("OPTIONS /figma/echo HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"));
        assert!(status == 204 && head.contains("Allow-Private-Network: true") && !head.contains("Content-Length"));
    }

    #[test]
    fn a_page_that_calls_this_pc_by_another_name_is_sent_away() {
        let (_server, port) = echo();
        let hosts =
            [format!("Host: evil.example:{port}\r\n"), "Host: localhost\r\n".into(), format!("Host: 127.0.0.1:{port}\r\n"), "".into()];
        for host in hosts.into_iter().chain([format!("Host: localhost:{port}\r\nHost: localhost:{port}\r\n")]) {
            let (status, head, body) = raw(port, &format!("POST /figma/echo HTTP/1.1\r\n{host}Content-Length: 2\r\n\r\nhi"));
            assert_eq!((status, body.as_str()), (400, ""), "{host}");
            assert!(!head.contains("Access-Control"), "{host}");
        }
    }

    #[test]
    fn refuses_other_requests() {
        let (_server, port) = echo();
        let host = format!("Host: localhost:{port}");
        assert_eq!(raw(port, &format!("GET /figma/echo HTTP/1.1\r\n{host}\r\n\r\n")).0, 405);
        assert_eq!(raw(port, &format!("POST /figma/echo HTTP/1.1\r\n{host}\r\n\r\n")).0, 411);
        assert_eq!(raw(port, &format!("POST /figma/echo HTTP/1.1\r\n{host}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n")).0, 411);
        assert_eq!(raw(port, &format!("POST /other HTTP/1.1\r\n{host}\r\nContent-Length: 0\r\n\r\n")).0, 404);
        for length in ["-1", "+2", "", "2, 2", "99999999999999999999999", "2\r\nContent-Length: 2"] {
            let request = format!("POST /figma/echo HTTP/1.1\r\n{host}\r\nContent-Length: {length}\r\n\r\nhi");
            assert_eq!(raw(port, &request).0, 400, "{length}");
        }
        for nonsense in ["\r\n\r\n", "hello\r\n\r\n", "POST http://localhost/figma/echo HTTP/1.1\r\n\r\n", "POST /figma/echo SMTP\r\n\r\n"]
        {
            assert_eq!(raw(port, nonsense).0, 400, "{nonsense}");
        }
        assert_eq!(raw(port, &format!("POST /figma/echo HTTP/1.1\r\n{host}\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD))).0, 400);
    }

    #[test]
    fn takes_bodies_up_to_the_limit_and_says_so_beyond_it() {
        let (_server, port) = echo();
        let most = "a".repeat(MAX_BODY);
        assert_eq!(post(port, "/figma/echo", &most).unwrap(), (200, most.clone()));
        assert_eq!(post(port, "/figma/echo", &(most + "a")).unwrap().0, 413);
    }

    #[test]
    fn slow_callers_do_not_hold_up_others() {
        let (_server, port) = echo();
        let slow: Vec<_> = (0..20).map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap()).collect();
        let started = Instant::now();
        assert_eq!(post(port, "/figma/echo", "hi").unwrap(), (200, "hi".into()));
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(slow);
    }

    #[test]
    fn a_closed_server_leaves_its_port_and_a_taken_port_is_an_error() {
        let (server, port) = echo();
        assert!(HttpServer::open(port, "/figma/", |_| Answer::status(404)).is_err());
        drop(server);
        assert!(post(port, "/figma/echo", "hi").is_err());
        drop(HttpServer::open(port, "/figma/", |_| Answer::status(404)).unwrap());
    }
}

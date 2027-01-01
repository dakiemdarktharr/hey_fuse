//! Where one running Blender listens. The add-on writes a file with its port and token when it starts.

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value as Json, json};

use crate::bridged::{Bridge, BridgeError, Patience, Reply};
use crate::win;

pub const PROCESS_NAME: &str = "blender";
const MAX_REPLY: u64 = 1024 * 1024;
/// The add-on gives up after 20 seconds on a request Blender has not started, and says so. Anything later has started and
/// will change the scene, so wait for it. A Blender that dies closes the connection, which ends the wait at once.
const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, Deserialize)]
pub struct BlenderLink {
    pub port: u16,
    pub token: String,
    pid: u32,
}

/// A crashed Blender leaves its file behind, so only count files of a process that is still Blender.
pub fn running(folder: &Path, process_name: &str) -> Vec<BlenderLink> {
    let Ok(files) = fs::read_dir(folder) else { return vec![] };
    let paths = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")));
    // A file that cannot be read is one Blender is just writing or removing.
    let links: Vec<BlenderLink> = paths.filter_map(|p| serde_json::from_slice(&fs::read(p).ok()?).ok()).collect();
    if links.is_empty() {
        return links;
    }
    let blenders = win::processes_named(process_name);
    links.into_iter().filter(|l| blenders.contains(&l.pid)).collect()
}

/// The connection of one request, so that whoever stops waiting can hang up.
#[derive(Default)]
struct Line {
    stream: Option<TcpStream>,
    is_hung_up: bool,
}

enum Event {
    Answered(io::Result<Vec<u8>>),
    Cancelled,
}

impl Bridge for BlenderLink {
    fn id(&self) -> String {
        format!("blender {}", self.pid)
    }

    /// Hanging up also withdraws a request that Blender has not started. Whether it has is not known here, so a cancel always
    /// gets the grace of a started one.
    fn send(self: Arc<Self>, command: &str, values: Map<String, Json>, patience: &Patience) -> Reply {
        if patience.cancel.is_cancelled() && patience.grace.is_zero() {
            return Err(BridgeError::Stopped);
        }
        // The add-on reads the token before it parses anything, so it has to come first.
        let mut request = Map::new();
        request.insert("token".into(), json!(self.token));
        request.insert("command".into(), json!(command));
        request.extend(values);
        let request = Json::Object(request).to_string() + "\n";

        let (tell, events) = mpsc::channel();
        let line = Arc::new(Mutex::new(Line::default()));
        let tell_cancelled = tell.clone();
        let _guard = patience.cancel.on_cancel(move || _ = tell_cancelled.send(Event::Cancelled));
        let (port, theirs) = (self.port, line.clone());
        thread::spawn(move || _ = tell.send(Event::Answered(ask(port, &theirs, request.as_bytes()))));

        let started = Instant::now();
        let mut stop_at = patience.limit.map(|limit| started + limit);
        let time_out_at = started + TIMEOUT;
        loop {
            let until = stop_at.map_or(time_out_at, |stop| stop.min(time_out_at));
            match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Event::Answered(answer)) => return read_reply(answer),
                Ok(Event::Cancelled) => {
                    let end = Instant::now() + patience.grace;
                    stop_at = Some(stop_at.map_or(end, |stop| stop.min(end)));
                }
                Err(RecvTimeoutError::Timeout) => {
                    hang_up(&line);
                    let is_stopped = stop_at.is_some_and(|stop| stop <= time_out_at);
                    return Err(match is_stopped {
                        true if patience.cancel.is_cancelled() && !patience.grace.is_zero() => BridgeError::GivenUp,
                        true => BridgeError::Stopped,
                        false => silent("Blender did not answer in time."),
                    });
                }
                Err(RecvTimeoutError::Disconnected) => return Err(silent("The request to Blender ended without an answer.")),
            }
        }
    }
}

fn silent(why: impl Into<String>) -> BridgeError {
    BridgeError::Silent(why.into())
}

fn read_reply(answer: io::Result<Vec<u8>>) -> Reply {
    let bytes = answer.map_err(|e| silent(e.to_string()))?;
    match serde_json::from_slice(&bytes) {
        Ok(Json::Object(reply)) => Ok(reply),
        Ok(_) => Err(silent("The reply is not an object.")),
        Err(e) => Err(silent(e.to_string())),
    }
}

fn ask(port: u16, line: &Mutex<Line>, request: &[u8]) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    {
        let mut line = line.lock().unwrap();
        if line.is_hung_up {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        line.stream = Some(stream.try_clone()?);
    }
    stream.write_all(request)?;
    let mut reply = vec![];
    stream.take(MAX_REPLY + 1).read_to_end(&mut reply)?;
    if reply.len() as u64 > MAX_REPLY {
        return Err(io::Error::other("The reply is too long."));
    }
    Ok(reply)
}

fn hang_up(line: &Mutex<Line>) {
    let mut line = line.lock().unwrap();
    line.is_hung_up = true;
    if let Some(stream) = line.stream.take() {
        let _ = stream.shutdown(Shutdown::Both); // may be closed already
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fuse_contracts::Cancel;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// A stand-in for the add-on that serves one caller, and what that caller sent.
    fn blender(serve: impl FnOnce(TcpStream) + Send + 'static) -> (Arc<BlenderLink>, thread::JoinHandle<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
            let end = stream.try_clone().unwrap();
            serve(stream);
            // Not left to the drop: a program that another test starts meanwhile inherits the socket and would reset it.
            let _ = end.shutdown(Shutdown::Write);
            line
        });
        (Arc::new(BlenderLink { port, token: "t".into(), pid: 7 }), served)
    }

    fn values() -> Map<String, Json> {
        Map::from_iter([("step".to_owned(), json!({ "action": "move" }))])
    }

    #[test]
    fn the_token_comes_first_and_the_answer_is_read_to_its_end() {
        let (link, served) = blender(|mut stream| {
            stream.write_all(b"{\"ok\": true, ").unwrap();
            thread::sleep(Duration::from_millis(50));
            stream.write_all("\"text\": \"Khối\"}\n".as_bytes()).unwrap();
        });
        let reply = link.send("step", values(), &Patience::unlimited()).unwrap();
        assert_eq!(reply["text"], "Khối");
        assert_eq!(served.join().unwrap(), "{\"token\":\"t\",\"command\":\"step\",\"step\":{\"action\":\"move\"}}\n");
    }

    #[test]
    fn nonsense_silence_and_a_closed_door_are_told_apart_from_a_cancel() {
        for nonsense in [&b"[1]"[..], b"{", b"", &vec![b' '; MAX_REPLY as usize + 1]] {
            let nonsense = nonsense.to_vec();
            let (link, served) = blender(move |mut stream| _ = stream.write_all(&nonsense));
            assert!(matches!(link.send("describe", Map::new(), &Patience::unlimited()), Err(BridgeError::Silent(_))));
            served.join().unwrap();
        }
        let link = Arc::new(BlenderLink { port: crate::testing::free_port(), token: "t".into(), pid: 7 });
        assert!(matches!(link.send("describe", Map::new(), &Patience::unlimited()), Err(BridgeError::Silent(_))));
    }

    /// Returns how long the caller waited; the stand-in sees it hang up.
    fn wait_for_nothing(patience: &Patience) -> Duration {
        let (link, served) = blender(|mut stream| assert_eq!(stream.read(&mut [0]).unwrap(), 0));
        let started = Instant::now();
        let end = if patience.grace.is_zero() { BridgeError::Stopped } else { BridgeError::GivenUp };
        assert_eq!(link.send("step", values(), patience), Err(end));
        let waited = started.elapsed();
        served.join().unwrap();
        waited
    }

    #[test]
    fn a_cancel_hangs_up_at_once_or_after_the_grace_of_a_started_step() {
        let cancel_soon = |grace| {
            let cancel = Cancel::new();
            let other = cancel.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                other.cancel();
            });
            Patience { cancel, grace, limit: None }
        };
        assert!(wait_for_nothing(&cancel_soon(Duration::ZERO)) < Duration::from_secs(2));
        assert!(wait_for_nothing(&cancel_soon(Duration::from_millis(400))) >= Duration::from_millis(450));
        let limited = Patience { limit: Some(Duration::from_millis(200)), ..Patience::unlimited() };
        assert!(wait_for_nothing(&limited) < Duration::from_secs(2));
    }
}

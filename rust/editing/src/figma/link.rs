//! Where the Figma plugin asks for work. Plugins cannot listen, so the plugin polls and Fuse answers with the next request.
//! Any program or web page can reach a local port, so both sides prove they know the connection code first. See [`super::proof`].

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value as Json, json};

use super::http::{Answer, HttpServer, Request};
use super::proof::{self, FigmaProof, Key};
use super::strict_json;
use crate::bridged::{Bridge, BridgeError, Patience, Reply};
use crate::win::utf16_length;

/// Fixed, because Figma only lets the plugin use the address in its manifest.
pub const PORT: u16 = 47811;
const POLL_HOLD: Duration = Duration::from_secs(2);
const GONE_AFTER: Duration = Duration::from_secs(6);
const GREETING_LIFE: Duration = Duration::from_secs(10);
const MAX_GREETINGS: usize = 1000;
/// For the plugin to take a request. It normally does at once, and needs longer only when it has to reconnect first.
const TAKE_TIMEOUT: Duration = Duration::from_secs(6);
const TAKE_BYTES_PER_SECOND: f64 = 4.0 * 1024.0 * 1024.0; // pictures travel inside the request
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

pub struct FigmaLink {
    desk: Arc<Desk>,
    _server: HttpServer,
}

impl FigmaLink {
    pub fn open(code: &str, port: u16) -> io::Result<Self> {
        let desk = Arc::new(Desk { code: code.into(), proof: OnceLock::new(), sessions: Mutex::default(), greetings: Mutex::default() });
        let answering = desk.clone();
        let server = HttpServer::open(port, "/figma/", move |request| answering.answer(&request))?;
        // Slow on purpose, so not on the caller's thread.
        let preparing = desk.clone();
        thread::spawn(move || _ = preparing.proof());
        Ok(Self { desk, _server: server })
    }

    pub fn connected(&self) -> Vec<Arc<Session>> {
        // One that is gone is kept: when its window comes back, the plan it ran is still there to undo.
        self.desk.sessions.lock().unwrap().values().filter(|session| !session.is_gone()).cloned().collect()
    }
}

struct Greeting {
    fuse_nonce: String,
    plugin_nonce: String,
    at: Instant,
}

impl Greeting {
    fn is_over(&self) -> bool {
        self.at.elapsed() > GREETING_LIFE
    }
}

/// Answers whoever calls.
struct Desk {
    code: String,
    proof: OnceLock<FigmaProof>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// Oldest first.
    greetings: Mutex<VecDeque<Greeting>>,
}

impl Desk {
    /// Waits while it is being worked out.
    fn proof(&self) -> &FigmaProof {
        self.proof.get_or_init(|| FigmaProof::from_code(&self.code))
    }

    fn answer(&self, request: &Request) -> Answer {
        let body = &request.body[..];
        let answer = match request.path.as_str() {
            "/figma/hello" => self.hello(body),
            "/figma/prove" => self.prove(body),
            "/figma/poll" => self.talk("poll", body),
            "/figma/take" => self.talk("take", body),
            "/figma/reply" => self.talk("reply", body),
            _ => Err(404),
        };
        answer.unwrap_or_else(Answer::status)
    }

    /// Fuse proves itself first, so the plugin says nothing to a stranger.
    fn hello(&self, body: &[u8]) -> Result<Answer, u16> {
        let said = strict_json::parse(body);
        let plugin_nonce = text(said.as_ref(), "nonce").filter(|n| proof::is_nonce(n)).ok_or(400u16)?;
        let proof = self.proof();
        let fuse_nonce = proof::nonce();
        {
            let mut greetings = self.greetings.lock().unwrap();
            // Any web page can send greetings. Dropping the oldest keeps room for the real plugin, which proves itself within moments.
            while greetings.len() >= MAX_GREETINGS || greetings.front().is_some_and(Greeting::is_over) {
                greetings.pop_front();
            }
            greetings.push_back(Greeting { fuse_nonce: fuse_nonce.clone(), plugin_nonce: plugin_nonce.into(), at: Instant::now() });
        }
        let proof = proof.of_fuse(plugin_nonce, &fuse_nonce);
        Ok(Answer::ok(json!({ "nonce": fuse_nonce, "proof": proof }).to_string()))
    }

    fn prove(&self, body: &[u8]) -> Result<Answer, u16> {
        let said = strict_json::parse(body);
        let said = said.as_ref();
        let fuse_nonce = text(said, "nonce").ok_or(400u16)?;
        let window = text(said, "window").filter(|w| (1..=64).contains(&utf16_length(w))).ok_or(400u16)?;
        let given = text(said, "proof").ok_or(400u16)?;
        // Taken out first, so each greeting allows one try.
        let greeting = {
            let mut greetings = self.greetings.lock().unwrap();
            let at = greetings.iter().position(|g| g.fuse_nonce == fuse_nonce).ok_or(401u16)?;
            greetings.remove(at).filter(|g| !g.is_over()).ok_or(401u16)?
        };
        let (proof, plugin_nonce) = (self.proof(), greeting.plugin_nonce.as_str());
        if !proof::is_same(&proof.of_plugin(plugin_nonce, fuse_nonce, window), given) {
            return Err(401);
        }
        let keys = Keys { plugin: proof.plugin_key(plugin_nonce, fuse_nonce), fuse: proof.fuse_key(plugin_nonce, fuse_nonce) };
        let takes = said.and_then(|s| s.get("takes")).and_then(Json::as_bool).unwrap_or_default();
        let mut sessions = self.sessions.lock().unwrap();
        sessions.entry(window.into()).or_insert_with(|| Arc::new(Session::new(window))).trust(keys, takes);
        Ok(Answer::status(200))
    }

    /// A message is "window number seal", a line break and JSON. The answer is "seal", a line break and JSON.
    fn talk(&self, kind: &str, message: &[u8]) -> Result<Answer, u16> {
        let line = message.iter().position(|b| *b == b'\n').filter(|at| *at <= 200).ok_or(400u16)?;
        let (head, body) = (String::from_utf8_lossy(&message[..line]), &message[line + 1..]);
        let parts: Vec<_> = head.split(' ').collect();
        let [window, digits, seal] = parts[..] else { return Err(400) };
        let number = whole_number(digits).ok_or(400u16)?;
        let session = self.sessions.lock().unwrap().get(window).cloned().ok_or(401u16)?;
        let keys = session.open(kind, number, seal, body).ok_or(401u16)?;

        let answer: Arc<[u8]> = match kind {
            "reply" => {
                let reply = strict_json::parse(body).ok_or(400u16)?;
                if !session.finish(reply) {
                    return Err(400);
                }
                b"{}"[..].into()
            }
            "take" => {
                let id = strict_json::parse(body).as_ref().and_then(job_id).ok_or(400u16)?;
                json!({ "go": session.take(id) }).to_string().into_bytes().into()
            }
            _ => session.next(POLL_HOLD).unwrap_or_else(|| b"{}"[..].into()),
        };
        let seal = proof::seal(&keys.fuse, "answer", number, &answer);
        Ok(Answer::ok([seal.as_bytes(), b"\n", &answer].concat()))
    }
}

fn text<'a>(from: Option<&'a Map<String, Json>>, name: &str) -> Option<&'a str> {
    from?.get(name)?.as_str()
}

fn job_id(from: &Map<String, Json>) -> Option<i32> {
    from.get("id")?.as_i64()?.try_into().ok()
}

fn whole_number(digits: &str) -> Option<i64> {
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten()
}

#[derive(Clone)]
struct Keys {
    plugin: Key,
    fuse: Key,
}

/// A request from the moment it is sent until its answer is picked up.
#[derive(Default)]
struct Job {
    is_taken: bool,
    answer: Option<Map<String, Json>>,
}

struct SessionState {
    keys: Option<Keys>,
    /// The plugin says when it takes a request. Copies written by an older Fuse don't.
    takes: bool,
    last_number: i64,
    last_job: i32,
    seen: Instant,
    /// Polls being held right now.
    polls: usize,
    queue: VecDeque<(i32, Arc<[u8]>)>,
    waiting: HashMap<i32, Job>,
}

/// One open plugin window.
pub struct Session {
    window: String,
    state: Mutex<SessionState>,
    changed: Condvar,
}

impl Session {
    fn new(window: &str) -> Self {
        let state = SessionState {
            keys: None,
            takes: false,
            last_number: 0,
            last_job: 0,
            seen: Instant::now(),
            polls: 0,
            queue: VecDeque::new(),
            waiting: HashMap::new(),
        };
        Self { window: window.into(), state: Mutex::new(state), changed: Condvar::new() }
    }

    fn is_gone(&self) -> bool {
        self.state.lock().unwrap().is_gone()
    }

    /// A new proof from the same window replaces the old keys, for example after a lost connection.
    fn trust(&self, keys: Keys, takes: bool) {
        let mut state = self.state.lock().unwrap();
        (state.keys, state.takes, state.last_number, state.seen) = (Some(keys), takes, 0, Instant::now());
    }

    /// The keys to answer with, or `None` when the message is forged or was used before.
    fn open(&self, kind: &str, number: i64, seal: &str, body: &[u8]) -> Option<Keys> {
        let mut state = self.state.lock().unwrap();
        let keys = state.keys.clone()?;
        if number <= state.last_number || !proof::is_same(&proof::seal(&keys.plugin, kind, number, body), seal) {
            return None;
        }
        state.last_number = number;
        Some(keys)
    }

    /// The next request, or `None` when there is none for this long.
    fn next(&self, hold: Duration) -> Option<Arc<[u8]>> {
        let until = Instant::now() + hold;
        let mut state = self.state.lock().unwrap();
        state.polls += 1;
        let job = loop {
            if let Some(job) = state.next_wanted() {
                break Some(job);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break None;
            }
            state = self.changed.wait_timeout(state, left).unwrap().0;
        };
        state.seen = Instant::now();
        state.polls -= 1;
        self.changed.notify_all(); // an older plugin has now taken it
        job
    }

    /// The plugin asks this right before it runs a request. False when Fuse no longer wants it.
    fn take(&self, id: i32) -> bool {
        let mut state = self.state.lock().unwrap();
        state.seen = Instant::now();
        self.changed.notify_all();
        state.take(id)
    }

    /// False when it is no answer.
    fn finish(&self, mut body: Map<String, Json>) -> bool {
        let mut state = self.state.lock().unwrap();
        state.seen = Instant::now();
        let (Some(id), Some(Json::Object(reply))) = (job_id(&body), body.remove("reply")) else { return false };
        if let Some(job) = state.waiting.get_mut(&id) {
            job.is_taken = true;
            job.answer.get_or_insert(reply);
            self.changed.notify_all();
        }
        true
    }
}

impl SessionState {
    /// A plugin busy with a long step does not poll, but it is still there.
    fn is_gone(&self) -> bool {
        self.waiting.is_empty() && self.polls == 0 && self.seen.elapsed() > GONE_AFTER
    }

    /// Skips requests Fuse has taken back. An older plugin takes one by receiving it.
    fn next_wanted(&mut self) -> Option<Arc<[u8]>> {
        while let Some((id, json)) = self.queue.pop_front() {
            if if self.takes { self.waiting.contains_key(&id) } else { self.take(id) } {
                return Some(json);
            }
        }
        None
    }

    fn take(&mut self, id: i32) -> bool {
        self.waiting.get_mut(&id).is_some_and(|job| !std::mem::replace(&mut job.is_taken, true))
    }
}

/// How a wait stands.
enum Wait {
    Over(Reply),
    /// Until something changes, or this moment.
    Until(Instant),
}

/// The moments that end one request's wait.
struct Deadlines {
    take_by: Instant,
    /// Set once taken.
    answer_by: Option<Instant>,
    limit: Option<Instant>,
    /// Set once cancelled.
    grace_ends: Option<Instant>,
}

impl Deadlines {
    fn look(&mut self, job: Option<&mut Job>, patience: &Patience) -> Wait {
        let now = Instant::now();
        let silent = |why: &str| Wait::Over(Err(BridgeError::Silent(why.into())));
        let Some(job) = job else { return silent("The request is gone.") };
        if patience.cancel.is_cancelled() {
            self.grace_ends.get_or_insert(now + patience.grace);
        }
        let is_over = |end: Option<Instant>| end.is_some_and(|end| end <= now);
        if !job.is_taken {
            // Not started, so it is taken back and never runs.
            if self.grace_ends.is_some() || is_over(self.limit) {
                return Wait::Over(Err(BridgeError::Stopped));
            }
            if self.take_by <= now {
                return silent("The plugin window is closed or lost its connection.");
            }
            return Wait::Until(self.limit.map_or(self.take_by, |limit| limit.min(self.take_by)));
        }
        if let Some(answer) = job.answer.take() {
            return Wait::Over(Ok(answer));
        }
        let answer_by = *self.answer_by.get_or_insert(now + ANSWER_TIMEOUT);
        if is_over(self.grace_ends) {
            return Wait::Over(Err(BridgeError::GivenUp));
        }
        if is_over(self.limit) {
            return Wait::Over(Err(BridgeError::Stopped));
        }
        if answer_by <= now {
            return silent("The plugin did not answer in time.");
        }
        Wait::Until([self.grace_ends, self.limit].into_iter().flatten().fold(answer_by, Instant::min))
    }
}

impl Bridge for Session {
    fn id(&self) -> String {
        self.window.clone()
    }

    fn send(self: Arc<Self>, command: &str, mut request: Map<String, Json>, patience: &Patience) -> Reply {
        request.insert("command".into(), json!(command));
        // Outside the lock, which a cancel takes to wake this wait.
        let waker = self.clone();
        let _guard = patience.cancel.on_cancel(move || {
            let _state = waker.state.lock().unwrap();
            waker.changed.notify_all();
        });

        let mut state = self.state.lock().unwrap();
        if state.is_gone() {
            return Err(BridgeError::Silent("The plugin window is closed.".into()));
        }
        state.last_job = state.last_job.wrapping_add(1);
        let id = state.last_job;
        let json: Arc<[u8]> = json!({ "id": id, "request": request }).to_string().into_bytes().into();
        let now = Instant::now();
        let mut deadlines = Deadlines {
            take_by: now + TAKE_TIMEOUT + Duration::from_secs_f64(json.len() as f64 / TAKE_BYTES_PER_SECOND),
            answer_by: None,
            limit: patience.limit.map(|limit| now + limit),
            grace_ends: None,
        };
        state.waiting.insert(id, Job::default());
        state.queue.push_back((id, json));
        self.changed.notify_all();
        loop {
            match deadlines.look(state.waiting.get_mut(&id), patience) {
                Wait::Over(reply) => {
                    state.waiting.remove(&id);
                    return reply;
                }
                Wait::Until(moment) => {
                    let left = moment.saturating_duration_since(Instant::now());
                    state = self.changed.wait_timeout(state, left).unwrap().0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

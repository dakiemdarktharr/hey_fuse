use std::collections::VecDeque;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use serde_json::{Map, Value, json};

use crate::log::delete_file;
use crate::win;

/// PostHog's public project key (write-only, meant to ship inside apps; US region).
const PROJECT_KEY: &str = "phc_tuhn6PrQdMRGJXPviXcN4VeNuYQzJfyXiarwERDvNFmo";
const KEY_VARIABLE: &str = "FUSE_POSTHOG_KEY";
const HOST: &str = "us.i.posthog.com";
const PATH: &str = "/batch/";
const MAX_QUEUED: usize = 500;
const SEND_AT: usize = 20;
const SEND_EVERY: Duration = Duration::from_secs(60);

/// A value of a usage event. Text passes only when it is a short lower-case identifier; see [`Usage`].
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    Flag(bool),
    Count(i64),
    Share(f64),
    Word(String),
}

impl Fact {
    /// The name of an enum's variant.
    pub fn name(of: &impl Debug) -> Self {
        Self::Word(snake(&format!("{of:?}")))
    }

    fn cleaned(&self) -> Option<Value> {
        match self {
            Self::Flag(yes) => Some(json!(yes)),
            Self::Count(n) => Some(json!(n)),
            Self::Share(x) => x.is_finite().then(|| json!((x * 100.0).round_ties_even() / 100.0)),
            Self::Word(word) => is_identifier(word).then(|| json!(word)),
        }
    }
}

impl From<bool> for Fact {
    fn from(yes: bool) -> Self {
        Self::Flag(yes)
    }
}
impl From<&str> for Fact {
    fn from(word: &str) -> Self {
        Self::Word(word.into())
    }
}
impl From<u32> for Fact {
    fn from(n: u32) -> Self {
        Self::Count(n.into())
    }
}
impl From<i32> for Fact {
    fn from(n: i32) -> Self {
        Self::Count(n.into())
    }
}
impl From<usize> for Fact {
    fn from(n: usize) -> Self {
        Self::Count(n.try_into().unwrap_or(i64::MAX))
    }
}
/// How long something took, in milliseconds.
impl From<Instant> for Fact {
    fn from(started: Instant) -> Self {
        Self::Count(started.elapsed().as_millis().try_into().unwrap_or(i64::MAX))
    }
}

/// Where the parts of the app report what was used: a name and plain values only.
pub type Track = Arc<dyn Fn(&str, &[(&str, Fact)]) + Send + Sync>;

fn is_identifier(text: &str) -> bool {
    let is_small = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let bytes = text.as_bytes();
    (1..=40).contains(&bytes.len()) && is_small(bytes[0]) && bytes.iter().all(|b| is_small(*b) || b"_.-".contains(b))
}

/// "MissedLoop" as "missed_loop".
pub fn snake(pascal: &str) -> String {
    let mut out = String::new();
    let mut before = '_';
    for c in pascal.chars() {
        if c.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit()) {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
        before = c;
    }
    out
}

/// Sends one batch, given as JSON. Fails when it did not arrive.
type Post = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// What [`Usage`] is made of.
pub struct Setup {
    pub folder: PathBuf,
    pub enabled: Box<dyn Fn() -> bool + Send + Sync>,
    pub key: Option<String>,
    /// Goes along with every event.
    pub common: Vec<(&'static str, Fact)>,
    pub log: Box<dyn Fn(&str) + Send + Sync>,
    pub post: Post,
    /// How long quitting may wait for the last events.
    pub quit_wait: Duration,
}

impl Setup {
    pub fn new(
        enabled: Box<dyn Fn() -> bool + Send + Sync>,
        common: Vec<(&'static str, Fact)>,
        log: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Self {
        // The key built in, or the one in the variable for trying a project before it ships.
        let key = std::env::var(KEY_VARIABLE).ok().filter(|chosen| !chosen.is_empty()).unwrap_or_else(|| PROJECT_KEY.into());
        let post = |json: &str| match win::web::post_json(HOST, PATH, json)? {
            200..=299 => Ok(()),
            status => Err(format!("PostHog answered {status}.")),
        };
        Self { folder: win::data_folder(), enabled, key: Some(key), common, log, post: Box::new(post), quit_wait: Duration::from_secs(1) }
    }
}

/// Anonymous usage events for improving Fuse, sent to PostHog while the user keeps "share usage" on. An event is a name and a few
/// numbers, yes/no values and short identifiers such as "review" or "cancelled"; any other value is dropped before it is queued, so
/// pictures, screen text, questions, file and window names can never leave the PC through here.
pub struct Usage(Arc<Shared>);

struct Shared {
    setup: Setup,
    key: Option<String>,
    common: Map<String, Value>,
    started: Instant,
    id: OnceLock<String>,
    state: Mutex<State>,
    changed: Condvar,
    sending: Mutex<()>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Value>,
    in_flight: Vec<Value>,
    /// A thread waits to send what is queued. There is none while nothing is.
    has_sender: bool,
    is_closed: bool,
}

impl Usage {
    pub fn new(setup: Setup) -> Self {
        let key = setup.key.as_deref().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned);
        let mut common = cleaned(&setup.common);
        common.insert("session".into(), json!(win::new_id()));
        common.insert("$process_person_profile".into(), json!(false));
        let shared = Arc::new(Shared {
            key,
            common,
            started: Instant::now(),
            id: OnceLock::new(),
            state: Mutex::default(),
            changed: Condvar::new(),
            sending: Mutex::new(()),
            setup,
        });
        if shared.key.is_none() {
            (shared.setup.log)("Usage stats: no PostHog key in this build, so nothing is sent.");
        } else {
            let kept = shared.load_pending();
            let mut state = shared.state.lock().unwrap();
            state.queue.extend(kept);
            Shared::send_later(&shared, &mut state);
        }
        Self(shared)
    }

    /// Queues one event; ignored while sharing is off or the build has no key. Values that aren't plain are dropped.
    pub fn track(&self, name: &str, facts: &[(&str, Fact)]) {
        let shared = &self.0;
        if shared.key.is_none() || !(shared.setup.enabled)() || !is_identifier(name) {
            return;
        }
        let mut properties = shared.common.clone();
        properties.extend(cleaned(facts));
        properties.insert("distinct_id".into(), json!(shared.install_id()));
        let minutes = shared.started.elapsed().as_secs_f64() / 60.0;
        properties.insert("minutes_in".into(), json!((minutes * 10.0).round_ties_even() / 10.0));
        // The id lets PostHog drop the second copy of an event that was sent and also kept.
        let id = win::new_id();
        let id = format!("{}-{}-{}-{}-{}", &id[..8], &id[8..12], &id[12..16], &id[16..20], &id[20..]);
        let event = json!({ "uuid": id, "event": name, "properties": properties, "timestamp": win::utc_now() });
        let mut state = shared.state.lock().unwrap();
        if state.queue.len() >= MAX_QUEUED {
            state.queue.pop_front();
        }
        state.queue.push_back(event);
        Shared::send_later(shared, &mut state);
        shared.changed.notify_all();
    }

    #[cfg(test)]
    fn send(&self) {
        self.0.send();
    }
}

fn cleaned(facts: &[(&str, Fact)]) -> Map<String, Value> {
    let plain = facts.iter().filter(|(key, _)| is_identifier(key));
    plain.filter_map(|(key, fact)| Some((key.to_string(), fact.cleaned()?))).collect()
}

impl Shared {
    /// A random id for this PC, made once; it names no person and joins nothing else.
    fn install_id(&self) -> &str {
        self.id.get_or_init(|| {
            kept_id(&self.setup.folder).unwrap_or_else(|e| {
                (self.setup.log)(&format!("Usage stats: could not keep the install id: {e}"));
                "unknown".into()
            })
        })
    }

    /// Events go together, a minute after the first of them or as soon as there are many.
    fn send_later(shared: &Arc<Self>, state: &mut State) {
        if state.queue.is_empty() || state.has_sender || state.is_closed {
            return;
        }
        let me = shared.clone();
        state.has_sender = thread::Builder::new().name("Fuse usage".into()).spawn(move || me.send_until_empty()).is_ok();
    }

    fn send_until_empty(&self) {
        // What could not be sent waits its minute however much is queued, so being offline costs next to nothing.
        let mut is_offline = false;
        loop {
            let until = Instant::now() + SEND_EVERY;
            let mut state = self.state.lock().unwrap();
            loop {
                if state.is_closed || state.queue.is_empty() {
                    state.has_sender = false;
                    return;
                }
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() || state.queue.len() >= SEND_AT && !is_offline {
                    break;
                }
                state = self.changed.wait_timeout(state, left).unwrap().0;
            }
            drop(state);
            is_offline = !self.send();
        }
    }

    /// Sends what is queued. Kept for the next try when offline or refused, which gives false.
    fn send(&self) -> bool {
        let Some(key) = &self.key else { return true };
        let _one_at_a_time = self.sending.lock().unwrap();
        let batch: Vec<Value> = {
            let mut state = self.state.lock().unwrap();
            let batch: Vec<_> = state.queue.drain(..).collect();
            // Turned off since they were queued: they are forgotten.
            if batch.is_empty() || !(self.setup.enabled)() {
                return true;
            }
            state.in_flight.clone_from(&batch);
            batch
        };
        let count = batch.len();
        let sent = (self.setup.post)(&json!({ "api_key": key, "batch": batch }).to_string());
        let mut state = self.state.lock().unwrap();
        let batch = std::mem::take(&mut state.in_flight);
        let Err(why) = sent else { return true };
        // When Fuse is quitting they are already on disk.
        if !state.is_closed {
            for event in batch.into_iter().rev() {
                state.queue.push_front(event);
            }
            let extra = state.queue.len().saturating_sub(MAX_QUEUED);
            state.queue.drain(..extra);
        }
        drop(state);
        (self.setup.log)(&format!("Usage stats: sending {count} events failed, kept for later: {why}"));
        false
    }

    fn pending_path(&self) -> PathBuf {
        self.setup.folder.join("usage-pending.json")
    }

    fn load_pending(&self) -> Vec<Value> {
        let path = self.pending_path();
        let read = || -> io::Result<Vec<Value>> {
            let mut kept: Vec<Value> = crate::brand_memory::read_json(&path, "list of usage events")?;
            delete_file(&path)?;
            Ok(kept.split_off(kept.len().saturating_sub(MAX_QUEUED)))
        };
        read().unwrap_or_else(|e| {
            (self.setup.log)(&format!("Usage stats: could not read events kept from last time: {e}"));
            vec![]
        })
    }
}

fn kept_id(folder: &Path) -> io::Result<String> {
    let path = folder.join("usage-id.txt");
    if let Ok(kept) = fs::read_to_string(&path) {
        let kept = kept.trim();
        if kept.len() == 32 && kept.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(kept.into());
        }
    }
    fs::create_dir_all(folder)?;
    let made = win::new_id();
    fs::write(path, &made)?;
    Ok(made)
}

/// One quick try to send, then whatever is left waits on disk for the next start.
impl Drop for Usage {
    fn drop(&mut self) {
        let shared = &self.0;
        if shared.key.is_none() {
            return;
        }
        self.track("app_exit", &[]);
        let (send, sent) = mpsc::channel();
        let sender = shared.clone();
        thread::spawn(move || {
            sender.send();
            let _ = send.send(());
        });
        let _ = sent.recv_timeout(shared.setup.quit_wait);

        let mut state = shared.state.lock().unwrap();
        state.is_closed = true;
        shared.changed.notify_all();
        // What is still on its way may not arrive, so it is kept too.
        let left: Vec<_> = state.in_flight.iter().chain(&state.queue).collect();
        if left.is_empty() || !(shared.setup.enabled)() {
            return;
        }
        let keep = || -> io::Result<()> {
            fs::create_dir_all(&shared.setup.folder)?;
            fs::write(shared.pending_path(), serde_json::to_vec(&left)?)
        };
        if let Err(e) = keep() {
            (shared.setup.log)(&format!("Usage stats: could not keep unsent events: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;
    use fuse_contracts::RequestKind;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    #[derive(Default)]
    struct Net {
        bodies: Mutex<Vec<Value>>,
        is_down: AtomicBool,
        hangs: AtomicBool,
        is_off: AtomicBool,
    }

    struct Desk {
        folder: TempFolder,
        net: Arc<Net>,
    }

    impl Desk {
        fn new() -> Self {
            Self { folder: TempFolder::new(), net: Arc::default() }
        }
        fn usage_with(&self, key: &str) -> Usage {
            let (net, sharing) = (self.net.clone(), self.net.clone());
            Usage::new(Setup {
                folder: self.folder.path().into(),
                enabled: Box::new(move || !sharing.is_off.load(SeqCst)),
                key: Some(key.into()),
                common: vec![("app_version", "0.5.1".into())],
                log: Box::new(|_| {}),
                post: Box::new(move |json| {
                    if net.hangs.load(SeqCst) {
                        thread::sleep(Duration::from_secs(5));
                    }
                    if net.is_down.load(SeqCst) {
                        return Err("PostHog answered 503.".into());
                    }
                    net.bodies.lock().unwrap().push(serde_json::from_str(json).unwrap());
                    Ok(())
                }),
                quit_wait: Duration::from_secs(2),
            })
        }
        fn usage(&self) -> Usage {
            self.usage_with("phc_test")
        }
        fn pending(&self) -> PathBuf {
            self.folder.join("usage-pending.json")
        }
        fn bodies(&self) -> Vec<Value> {
            self.net.bodies.lock().unwrap().clone()
        }
    }

    fn names(body: &Value) -> Vec<&str> {
        body["batch"].as_array().unwrap().iter().map(|e| e["event"].as_str().unwrap()).collect()
    }

    #[test]
    fn only_plain_values_pass() {
        let kept = cleaned(&[
            ("kind", Fact::name(&RequestKind::RegionSuggestions)),
            ("ms", Fact::Count(1234)),
            ("ok", true.into()),
            ("ratio", Fact::Share(0.12345)),
            ("id", "rebuild".into()),
            ("text", "Make the title bigger".into()),
            ("path", r"C:\Users\me\deck.pptx".into()),
            ("title", "Deck - PowerPoint".into()),
            ("Bad Key", 1.into()),
            ("nan", Fact::Share(f64::NAN)),
        ]);
        assert_eq!(Value::Object(kept), json!({ "kind": "region_suggestions", "ms": 1234, "ok": true, "ratio": 0.12, "id": "rebuild" }));
    }

    #[test]
    fn events_go_to_posthog_in_a_batch_with_an_anonymous_id_and_no_person_profile() {
        let desk = Desk::new();
        let usage = desk.usage();
        usage.track("summoned", &[]);
        usage.track("request", &[("kind", Fact::name(&RequestKind::EditPlan)), ("question", "fix my logo please".into())]);
        usage.send();
        let bodies = desk.bodies();
        assert_eq!(bodies.len(), 1);
        assert_eq!((bodies[0]["api_key"].as_str(), names(&bodies[0])), (Some("phc_test"), vec!["summoned", "request"]));
        let properties = &bodies[0]["batch"][1]["properties"];
        assert_eq!(properties["kind"], "edit_plan");
        assert_eq!(properties["app_version"], "0.5.1");
        assert_eq!(properties["$process_person_profile"], false);
        assert_eq!(properties["distinct_id"], usage.0.install_id());
        assert!(properties.get("question").is_none() && !bodies[0].to_string().contains("fix my logo"));
    }

    #[test]
    fn nothing_is_kept_or_sent_while_sharing_is_off_or_without_a_key() {
        let desk = Desk::new();
        desk.net.is_off.store(true, SeqCst);
        let usage = desk.usage();
        usage.track("summoned", &[]);
        usage.send();
        drop(usage);
        desk.net.is_off.store(false, SeqCst);
        let keyless = desk.usage_with("");
        keyless.track("summoned", &[]);
        keyless.send();
        drop(keyless);
        assert!(desk.bodies().is_empty() && !desk.pending().exists());
    }

    #[test]
    fn offline_events_wait_on_disk_for_the_next_start() {
        let desk = Desk::new();
        desk.net.is_down.store(true, SeqCst);
        let usage = desk.usage();
        usage.track("summoned", &[]);
        usage.send();
        drop(usage);
        assert!(desk.pending().exists());

        desk.net.is_down.store(false, SeqCst);
        let next = desk.usage();
        next.send();
        assert_eq!(names(&desk.bodies()[0]), ["summoned", "app_exit"]);
        assert!(!desk.pending().exists());
    }

    #[test]
    fn many_events_go_at_once_without_waiting_for_the_minute() {
        let desk = Desk::new();
        let usage = desk.usage();
        for _ in 0..SEND_AT {
            usage.track("summoned", &[]);
        }
        crate::testing::until(|| !desk.bodies().is_empty());
        crate::testing::until(|| !usage.0.state.lock().unwrap().has_sender);
    }

    #[test]
    fn the_install_id_is_random_and_kept() {
        let desk = Desk::new();
        let (usage, again) = (desk.usage(), desk.usage());
        let id = usage.0.install_id();
        assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{id}");
        assert_eq!(id, again.0.install_id());
    }

    #[test]
    fn quitting_while_a_batch_hangs_is_quick_and_keeps_the_batch() {
        let desk = Desk::new();
        desk.net.hangs.store(true, SeqCst);
        let mut usage = desk.usage();
        Arc::get_mut(&mut usage.0).unwrap().setup.quit_wait = Duration::from_millis(100);
        let clock = Instant::now();
        usage.track("summoned", &[]);
        drop(usage);
        assert!(clock.elapsed() < Duration::from_secs(2));
        assert!(fs::read_to_string(desk.pending()).unwrap().contains("summoned"));
    }
}

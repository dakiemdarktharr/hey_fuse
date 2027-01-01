//! The rules every add-on editor follows, against a bridge that only remembers what it was sent.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use super::*;
use crate::blender::ACTIONS;
use crate::testing::{apply, apply_one_then_cancel, message, step};

#[derive(Default)]
struct FakeBridge {
    run: AtomicU32,
    sent: Mutex<Vec<(String, Json)>>,
    /// The command to refuse, and with what.
    refuse: Mutex<Option<(&'static str, Json)>>,
    silent: Mutex<Option<&'static str>>,
    /// How every step ends, after the user pressed Esc.
    stops: Mutex<Option<(Cancel, BridgeError)>>,
}

impl Bridge for FakeBridge {
    fn id(&self) -> String {
        format!("run {}", self.run.load(SeqCst))
    }
    fn send(self: Arc<Self>, command: &str, values: Map<String, Json>, patience: &Patience) -> Reply {
        self.sent.lock().unwrap().push((command.into(), Json::Object(values)));
        if patience.limit.is_none() && patience.grace.is_zero() && patience.cancel.is_cancelled() {
            return Err(BridgeError::Stopped);
        }
        if command == "step"
            && let Some((esc, end)) = &*self.stops.lock().unwrap()
        {
            esc.cancel();
            return Err(end.clone());
        }
        if self.silent.lock().unwrap().is_some_and(|c| c == command) {
            return Err(BridgeError::Silent("no answer".into()));
        }
        if let Some((refused, reply)) = &*self.refuse.lock().unwrap()
            && *refused == command
        {
            return Ok(object(reply.clone()));
        }
        Ok(object(json!({ "ok": true, "text": "a cube", "document": "3:Scene" })))
    }
}

struct Fake(Arc<FakeBridge>);

impl Connector for Fake {
    const APP: DesignApp = DesignApp::Blender;
    fn actions(&self) -> &'static ActionSet {
        &ACTIONS
    }
    fn connections(&self) -> usize {
        1
    }
    fn the_one(&self) -> Outcome<Arc<dyn Bridge>> {
        Ok(self.0.clone())
    }
    fn sentence(&self, code: &str, _: &str) -> Option<String> {
        matches!(code, "silent" | "moved").then(|| code.into())
    }
}

fn editor() -> (Bridged<Fake>, Arc<FakeBridge>) {
    let bridge = Arc::new(FakeBridge::default());
    (Bridged::over(Fake(bridge.clone())).with_step_pause(Duration::ZERO), bridge)
}

fn moves() -> [EditStep; 2] {
    [step("move", &[("object", "Cube"), ("x", "1")]), step("move", &[("object", "Cube"), ("x", "2.5")])]
}

impl FakeBridge {
    fn commands(&self) -> Vec<String> {
        std::mem::take(&mut *self.sent.lock().unwrap()).into_iter().map(|(command, _)| command).collect()
    }
}

#[test]
fn descriptions_distinguish_both_the_window_and_the_document() {
    let (editor, bridge) = editor();
    let describe = || editor.describe_target(&Cancel::new()).unwrap();
    let first = describe();
    assert_eq!(first.text, "a cube");
    assert!(first == describe());
    *bridge.refuse.lock().unwrap() = Some(("describe", json!({"ok": true, "text": "a cube", "document": "4:Scene"})));
    assert!(first != describe());
    *bridge.refuse.lock().unwrap() = None;
    bridge.run.store(2, SeqCst);
    assert!(first != describe());
}

#[test]
fn a_plan_is_started_run_and_finished_on_what_was_described() {
    let (editor, bridge) = editor();
    assert_eq!(editor.describe(&Cancel::new()).unwrap(), "a cube");
    assert_eq!(apply(&editor, &moves()).unwrap(), moves());
    let sent = std::mem::take(&mut *bridge.sent.lock().unwrap());
    let steps = [
        json!({ "action": "move", "arguments": { "object": "Cube", "x": 1 } }),
        json!({ "action": "move", "arguments": { "object": "Cube", "x": 2.5 } }),
    ];
    assert_eq!(
        sent,
        [
            ("describe".into(), json!({})),
            ("start".into(), json!({ "steps": steps, "document": "3:Scene" })),
            ("step".into(), json!({ "step": steps[0] })),
            ("step".into(), json!({ "step": steps[1] })),
            ("finish".into(), json!({})),
        ]
    );
    editor.undo_last_plan(&Cancel::new()).unwrap();
    assert_eq!(bridge.commands(), ["undo"]);
    assert_eq!(message(editor.undo_last_plan(&Cancel::new())), "There is nothing to undo.");
}

#[test]
fn a_cancelled_plan_is_finished_and_can_be_undone() {
    let (editor, bridge) = editor();
    assert_eq!(apply_one_then_cancel(&editor, &moves()), 1);
    assert_eq!(bridge.commands(), ["start", "step", "finish"]);
    editor.undo_last_plan(&Cancel::new()).unwrap();
}

#[test]
fn a_step_that_may_still_be_done_counts_so_that_it_can_be_undone() {
    for (end, count) in [(BridgeError::GivenUp, 1), (BridgeError::Stopped, 0)] {
        let (editor, bridge) = editor();
        let esc = Cancel::new();
        *bridge.stops.lock().unwrap() = Some((esc.clone(), end));
        let mut done = 0;
        let ended = editor.apply(&crate::testing::plan(editor.app(), &moves()), &esc, &mut |_| done += 1);
        assert_eq!((ended, done), (Err(Fail::Cancelled), count));
        assert_eq!(bridge.commands(), ["start", "step", "finish"]);
    }
}

#[test]
fn a_failed_step_keeps_its_own_message() {
    let (editor, bridge) = editor();
    *bridge.refuse.lock().unwrap() = Some(("step", json!({ "ok": false, "code": "missing", "name": "Cube", "detail": "gone" })));
    *bridge.silent.lock().unwrap() = Some("finish");
    let Err(Fail::Because { message, detail }) = apply(&editor, &moves()) else { panic!("worked") };
    assert_eq!((message.as_str(), detail.as_str()), ("\"Cube\" isn't in what you have open, so Fuse stopped. Ask again.", "step: gone"));
    assert_eq!(bridge.commands(), ["start", "step", "finish"]);
}

#[test]
fn silence_is_said_and_an_unknown_refusal_too() {
    let (editor, bridge) = editor();
    *bridge.silent.lock().unwrap() = Some("describe");
    assert_eq!(message(editor.describe(&Cancel::new())), "silent");
    *bridge.refuse.lock().unwrap() = Some(("start", json!({})));
    assert_eq!(message(apply(&editor, &moves())), "Blender couldn't do this step. Earlier steps can still be undone.");
    assert_eq!(message(editor.undo_last_plan(&Cancel::new())), "There is nothing to undo.");
}

#[test]
fn a_plan_never_lands_in_another_window() {
    let (editor, bridge) = editor();
    editor.describe(&Cancel::new()).unwrap();
    bridge.run.store(1, SeqCst);
    bridge.commands();
    assert_eq!(message(apply(&editor, &moves())), "moved");
    assert!(bridge.commands().is_empty());
}

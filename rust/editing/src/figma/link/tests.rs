//! Attacks on the Fuse side, by something that speaks the protocol but is not the user's plugin.

use std::thread::JoinHandle;

use fuse_contracts::Cancel;

use super::*;
use crate::figma::player::{Player, sealed};
use crate::testing::free_port;

const CODE: &str = "ABCDEFGH2345";

fn open() -> (FigmaLink, Player) {
    let port = free_port();
    (FigmaLink::open(CODE, port).unwrap(), Player::new(port, CODE))
}

impl FigmaLink {
    fn the_session(&self) -> Arc<Session> {
        let mut connected = self.connected();
        assert_eq!(connected.len(), 1);
        connected.remove(0)
    }
}

fn send(session: &Arc<Session>, command: &'static str, patience: Patience) -> JoinHandle<Reply> {
    let session = session.clone();
    thread::spawn(move || session.send(command, Map::new(), &patience))
}

/// Ends within a moment.
fn soon(reply: JoinHandle<Reply>) -> Reply {
    let started = Instant::now();
    let reply = reply.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    reply
}

#[test]
fn the_right_code_connects_and_jobs_are_sealed() {
    let (link, player) = open();
    let mut line = player.connect("w", false);
    let asked = send(&link.the_session(), "describe", Patience::unlimited());
    let (id, request) = line.next(); // checks the seal
    assert_eq!(request, json!({ "command": "describe" }));
    line.reply(id, json!({ "ok": true }));
    assert_eq!(asked.join().unwrap().unwrap()["ok"], true);
}

#[test]
fn an_impostor_plugin_gets_nowhere() {
    let (link, player) = open();
    let wrong = FigmaProof::from_code("ABCDEFGH2346");
    let mine = proof::nonce();
    let (theirs, _) = player.hello(&mine);
    assert_eq!(player.prove(&theirs, &wrong.of_plugin(&mine, &theirs, "w"), "w", false), 401);
    assert_eq!(player.prove(&theirs, &player.proof.of_plugin(&mine, &theirs, "w"), "w", false), 401); // one try per greeting

    let (theirs, said) = player.hello(&mine);
    assert_eq!(player.prove(&theirs, &said, "w", false), 401); // Fuse's own proof sent back
    assert_eq!(player.post("poll", &sealed("w", &[0; 32], "poll", 1, "{}")).0, 401);
    assert!(link.connected().is_empty());
}

#[test]
fn a_recorded_proof_works_only_once_and_only_for_its_window() {
    let (_link, player) = open();
    let mine = proof::nonce();
    let (theirs, _) = player.hello(&mine);
    let recorded = player.proof.of_plugin(&mine, &theirs, "w");
    assert_eq!(player.prove(&theirs, &recorded, "w", false), 200);
    assert_eq!(player.prove(&theirs, &recorded, "w", false), 401);
    let (next, _) = player.hello(&mine);
    assert_eq!(player.prove(&next, &recorded, "w", false), 401);
    let (next, _) = player.hello(&mine);
    assert_eq!(player.prove(&next, &player.proof.of_plugin(&mine, &next, "w"), "other", false), 401);
}

#[test]
fn a_window_needs_a_name_of_a_sensible_length() {
    let (_link, player) = open();
    let mine = proof::nonce();
    for (window, status) in [(String::new(), 400), ("w".repeat(65), 400), ("w".repeat(64), 200)] {
        let (theirs, _) = player.hello(&mine);
        assert_eq!(player.prove(&theirs, &player.proof.of_plugin(&mine, &theirs, &window), &window, false), status);
    }
}

#[test]
fn recorded_changed_and_reflected_messages_are_refused() {
    let (_link, player) = open();
    let line = player.connect("w", false);
    let post = |message: &str| player.post("reply", message).0;
    let answer = r#"{"id":1,"reply":{}}"#;
    let reply = sealed("w", &line.mine, "reply", 5, answer);
    assert_eq!(post(&reply), 200);
    assert_eq!(post(&reply), 401);
    assert_eq!(post(&sealed("w", &line.mine, "reply", 4, "{}")), 401); // older
    assert_eq!(post(&sealed("w", &line.mine, "poll", 6, "{}")), 401); // meant for something else
    assert_eq!(post(&(sealed("w", &line.mine, "reply", 6, "{}") + " ")), 401);
    assert_eq!(post(&sealed("w", &line.theirs, "reply", 6, "{}")), 401); // Fuse's own key

    // After a new connection, messages from the old one are worthless.
    let old = sealed("w", &line.mine, "reply", 7, answer);
    player.connect("w", false);
    assert_eq!(post(&old), 401);
}

#[test]
fn nonsense_is_refused() {
    let (_link, player) = open();
    let not_hex = json!({ "nonce": "Z".repeat(64) }).to_string();
    for body in ["", "[]", "{", r#"{"nonce":5}"#, r#"{"nonce":"abc"}"#, &not_hex] {
        assert_eq!(player.post("hello", body).0, 400, "{body}");
    }
    for body in ["", "{}", "w 1\n{}", "w -1 x\n{}", &("a".repeat(500) + "\n{}")] {
        assert_eq!(player.post("poll", body).0, 400, "{body}");
    }
    assert_eq!(player.post("poll", "w 1 x\n{}").0, 401);
    assert_eq!(player.post("other", "{}").0, 404);
    assert_eq!(player.post("hello", &"a".repeat(3 * 1024 * 1024)).0, 413);
}

#[test]
fn a_request_fuse_took_back_never_runs() {
    let (link, player) = open();
    let mut line = player.connect("w", true);
    let session = link.the_session();
    let esc = Cancel::new();
    let first = send(&session, "step", Patience { grace: Duration::from_secs(5), ..Patience::until(&esc) });
    let (id, _) = line.next();
    esc.cancel();
    assert_eq!(soon(first), Err(BridgeError::Stopped));
    assert!(!line.take(id));

    // One taken back before the plugin even fetched it is skipped, and the next one still arrives.
    assert_eq!(soon(send(&session, "step", Patience::until(&esc))), Err(BridgeError::Stopped));
    let third = send(&session, "finish", Patience::unlimited());
    let (id, request) = line.next();
    assert_eq!(request["command"], "finish");
    assert!(line.take(id));
    assert!(!line.take(id)); // runs once
    line.reply(id, json!({ "ok": true }));
    assert_eq!(third.join().unwrap().unwrap()["ok"], true);
}

#[test]
fn esc_leaves_a_started_request_until_fuse_gives_up() {
    let (link, player) = open();
    let mut line = player.connect("w", true);
    let esc = Cancel::new();
    let step = send(&link.the_session(), "step", Patience { grace: Duration::from_millis(600), ..Patience::until(&esc) });
    let (id, _) = line.next();
    assert!(line.take(id));
    esc.cancel();
    thread::sleep(Duration::from_millis(300));
    assert!(!step.is_finished());
    assert_eq!(soon(step), Err(BridgeError::GivenUp));
}

#[test]
fn a_started_request_may_still_answer_after_esc() {
    let (link, player) = open();
    let mut line = player.connect("w", true);
    let esc = Cancel::new();
    let step = send(&link.the_session(), "step", Patience { grace: Duration::from_secs(5), ..Patience::until(&esc) });
    let (id, _) = line.next();
    assert!(line.take(id));
    esc.cancel();
    line.reply(id, json!({ "ok": true }));
    assert!(soon(step).is_ok());
}

#[test]
fn a_limit_ends_the_wait_for_a_started_request() {
    let (link, player) = open();
    let mut line = player.connect("w", true);
    let finish = send(&link.the_session(), "finish", Patience { limit: Some(Duration::from_secs(1)), ..Patience::unlimited() });
    let (id, _) = line.next();
    assert!(line.take(id));
    assert_eq!(finish.join().unwrap(), Err(BridgeError::Stopped));
}

#[test]
fn a_plugin_that_vanished_is_noticed_soon() {
    let (link, player) = open();
    let mut line = player.connect("w", true);
    let session = link.the_session();
    let started = Instant::now();
    let step = send(&session, "step", Patience::unlimited());
    line.next(); // fetched, then the window closed
    let closed = |reply| matches!(reply, Err(BridgeError::Silent(why)) if why.contains("closed"));
    assert!(closed(step.join().unwrap()));
    assert!(started.elapsed() < Duration::from_secs(10));
    thread::sleep(GONE_AFTER.saturating_sub(started.elapsed()) + Duration::from_millis(500));
    assert!(link.connected().is_empty());
    assert!(closed(soon(send(&session, "step", Patience::unlimited()))));
}

#[test]
fn a_window_that_comes_back_is_the_one_whose_plan_can_be_undone() {
    let (link, player) = open();
    player.connect("w", true);
    let session = link.the_session();
    thread::sleep(GONE_AFTER + Duration::from_millis(500));
    assert!(link.connected().is_empty());
    let mut line = player.connect("w", true);
    assert_eq!(link.connected().len(), 1);
    let undo = send(&session, "undo", Patience::unlimited());
    let (id, request) = line.next();
    assert_eq!(request["command"], "undo");
    assert!(line.take(id));
    line.reply(id, json!({ "ok": true }));
    assert_eq!(undo.join().unwrap().unwrap()["ok"], true);
}

#[test]
fn a_flood_of_greetings_does_not_keep_the_plugin_out() {
    let (link, player) = open();
    // Past the network, which would run out of ports for the rest of this PC.
    let greet = || {
        let body = json!({ "nonce": proof::nonce() }).to_string().into_bytes();
        assert_ne!(link.desk.answer(&Request { path: "/figma/hello".into(), body }), Answer::status(400));
    };
    for _ in 0..30 {
        thread::scope(|scope| (0..50).for_each(|_| _ = scope.spawn(greet)));
    }
    assert_eq!(link.desk.greetings.lock().unwrap().len(), MAX_GREETINGS);
    player.connect("w", false);
    assert_eq!(link.connected().len(), 1);
}

#[test]
fn an_old_greeting_is_worthless() {
    let (link, player) = open();
    let mine = proof::nonce();
    let (theirs, _) = player.hello(&mine);
    link.desk.greetings.lock().unwrap()[0].at -= GREETING_LIFE + Duration::from_millis(1);
    assert_eq!(player.prove(&theirs, &player.proof.of_plugin(&mine, &theirs, "w"), "w", false), 401);
}

#[test]
fn repeated_keys_get_an_answer() {
    let (_link, player) = open();
    let nonce = proof::nonce();
    assert_eq!(player.post("hello", &format!(r#"{{"nonce":"{nonce}","nonce":"{nonce}"}}"#)).0, 400);
    let line = player.connect("w", false);
    assert_eq!(player.post("reply", &sealed("w", &line.mine, "reply", 1, r#"{"id":1,"reply":{"a":1,"a":2}}"#)).0, 400);
}

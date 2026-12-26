//! Speaks the plugin's side of the protocol by hand, for tests and for playing a stranger.

use serde_json::{Value as Json, json};

use super::http::client::post;
use super::proof::{self, FigmaProof, Key};

pub struct Player {
    pub port: u16,
    pub proof: FigmaProof,
}

/// A connection that has been proved.
pub struct Line {
    port: u16,
    window: String,
    pub mine: Key,
    pub theirs: Key,
    number: i64,
}

impl Player {
    pub fn new(port: u16, code: &str) -> Self {
        Self { port, proof: FigmaProof::from_code(code) }
    }

    pub fn post(&self, path: &str, body: &str) -> (u16, String) {
        post(self.port, &format!("/figma/{path}"), body).unwrap()
    }

    /// Fuse's nonce and proof.
    pub fn hello(&self, mine: &str) -> (String, String) {
        let (status, body) = self.post("hello", &json!({ "nonce": mine }).to_string());
        assert_eq!(status, 200);
        let said: Json = serde_json::from_str(&body).unwrap();
        (said["nonce"].as_str().unwrap().into(), said["proof"].as_str().unwrap().into())
    }

    pub fn prove(&self, fuse_nonce: &str, proof: &str, window: &str, takes: bool) -> u16 {
        self.post("prove", &json!({ "nonce": fuse_nonce, "window": window, "proof": proof, "takes": takes }).to_string()).0
    }

    pub fn connect(&self, window: &str, takes: bool) -> Line {
        let mine = proof::nonce();
        let (theirs, said) = self.hello(&mine);
        assert_eq!(said, self.proof.of_fuse(&mine, &theirs));
        assert_eq!(self.prove(&theirs, &self.proof.of_plugin(&mine, &theirs, window), window, takes), 200);
        let (mine, theirs) = (self.proof.plugin_key(&mine, &theirs), self.proof.fuse_key(&mine, &theirs));
        Line { port: self.port, window: window.into(), mine, theirs, number: 0 }
    }
}

pub fn sealed(window: &str, key: &Key, kind: &str, number: i64, body: &str) -> String {
    format!("{window} {number} {}\n{body}", proof::seal(key, kind, number, body.as_bytes()))
}

impl Line {
    /// Sends the next message and checks the seal of the answer.
    pub fn talk(&mut self, kind: &str, body: &Json) -> Json {
        self.number += 1;
        let message = sealed(&self.window, &self.mine, kind, self.number, &body.to_string());
        let (status, answer) = post(self.port, &format!("/figma/{kind}"), &message).unwrap();
        assert_eq!(status, 200);
        let (seal, answer) = answer.split_once('\n').unwrap();
        assert_eq!(seal, proof::seal(&self.theirs, "answer", self.number, answer.as_bytes()));
        serde_json::from_str(answer).unwrap()
    }

    /// Polls until there is a request, and returns its id and what it asks.
    pub fn next(&mut self) -> (i64, Json) {
        for _ in 0..5 {
            let mut job = self.talk("poll", &json!({}));
            if let Some(id) = job["id"].as_i64() {
                return (id, job["request"].take());
            }
        }
        panic!("Fuse asked for nothing.")
    }

    pub fn take(&mut self, id: i64) -> bool {
        self.talk("take", &json!({ "id": id }))["go"].as_bool().unwrap()
    }

    pub fn reply(&mut self, id: i64, reply: Json) {
        self.talk("reply", &json!({ "id": id, "reply": reply }));
    }
}

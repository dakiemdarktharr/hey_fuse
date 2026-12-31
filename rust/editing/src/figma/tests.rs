//! The editor and its link together, with the plugin's side played by hand.

use std::thread;
use std::time::Duration;

use fuse_contracts::{AppEditor, Cancel};

use super::player::Player;
use super::*;
use crate::testing::{PNG, TempFolder, apply, free_port, message, step};

const CODE: &str = "ABCDEFGH2345";

fn editor(folder: &TempFolder) -> (FigmaEditor, Player) {
    let port = free_port();
    let editor = FigmaEditor::new(Arc::default()).with_code_file(folder.write("code.txt", CODE.as_bytes())).with_port(port);
    (editor.with_step_pause(Duration::ZERO), Player::new(port, CODE))
}

#[test]
fn counts_plugins_that_proved_the_code() {
    let folder = TempFolder::new();
    let (editor, player) = editor(&folder);
    assert_eq!((editor.connections(), editor.connection_code()), (0, ""));
    editor.start().unwrap();
    editor.start().unwrap();
    assert_eq!(editor.connection_code(), "ABCD-EFGH-2345");
    assert!(!editor.is_connected());
    assert!(message(editor.describe(&Cancel::new())).contains("isn't connected to Figma"));

    player.connect("w", true);
    assert_eq!(editor.connections(), 1);
    assert!(editor.is_connected() && editor.is_available(&Cancel::new()));

    player.connect("second", true);
    assert!(editor.is_connected() && !editor.is_available(&Cancel::new()));
    assert!(message(editor.describe(&Cancel::new())).contains("several Figma files"));
}

#[test]
fn a_second_fuse_is_told_that_the_port_is_taken() {
    let folder = TempFolder::new();
    let (first, player) = editor(&folder);
    first.start().unwrap();
    let second = FigmaEditor::new(Arc::default()).with_code_file(folder.file("code.txt")).with_port(player.port);
    assert!(message(second.start()).contains("Another Fuse may be running"));
    drop(first);
    second.start().unwrap();
}

#[test]
fn a_plan_that_stops_because_another_page_was_opened_says_so() {
    let said = FigmaEditor::new(Arc::default()).connector.sentence("switched", "").unwrap();
    assert_eq!(said, "Another page was opened in Figma, so Fuse stopped. Earlier steps can still be undone.");
}

#[test]
fn a_picture_travels_as_its_bytes_and_only_with_its_step() {
    let folder = TempFolder::new();
    let (editor, player) = editor(&folder);
    editor.start().unwrap();
    let add = |picture| step("add_image", &[("picture", picture), ("x", "0"), ("y", "0")]);
    assert!(message(apply(&editor, &[add(r"C:\Windows\win.ini")])).contains("no picture"));
    editor.connector.pictures.add(folder.write("dot.png", PNG)).unwrap();

    let mut line = player.connect("w", true);
    let plugin = thread::spawn(move || {
        let answer = json!({ "ok": true, "text": "a page", "document": "1:2" });
        let requests = [(); 4].map(|()| {
            let (id, request) = line.next();
            assert!(line.take(id));
            line.reply(id, answer.clone());
            request
        });
        requests.to_vec()
    });
    assert_eq!(editor.describe(&Cancel::new()).unwrap(), "a page\nPictures: \"dot.png\"");
    apply(&editor, &[add("dot.png")]).unwrap();
    let requests = plugin.join().unwrap();
    assert_eq!(requests[1]["document"], "1:2");
    assert_eq!(requests[1]["steps"], json!([{ "action": "add_image", "arguments": { "x": 0, "y": 0 } }]));
    assert_eq!(requests[2]["step"]["arguments"]["picture"], BASE64_STANDARD.encode(PNG));
    assert_eq!(requests[3], json!({ "command": "finish" }));
}

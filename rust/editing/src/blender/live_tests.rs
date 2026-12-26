//! Runs in a separate real Blender with factory settings and its own settings folder, opened behind other windows.
//! `cargo test -p fuse-editing blender::live -- --ignored --test-threads=1`

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{AppEditor, Cancel, EditStep};
use serde_json::{Map, Value as Json, json};

use super::link::{BlenderLink, running};
use super::*;
use crate::bridged::{BridgeError, Patience, object};
use crate::testing::{TempFolder, apply, apply_one_then_cancel, message, repository, step};

struct RealBlender {
    // Before the folder, so that Blender has ended when the folder is deleted.
    process: OwnBlender,
    editor: BlenderEditor,
    folder: TempFolder,
}

struct OwnBlender(Child);

impl Drop for OwnBlender {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl RealBlender {
    fn start() -> Self {
        let folder = TempFolder::new();
        let process = Command::new(r"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe")
            .args(["--factory-startup", "--no-window-focus", "--offline-mode", "--window-geometry", "40", "40", "800", "600", "--python"])
            .arg(repository().join(r"tests\Fuse.Editing.Tests\blender_user.py"))
            // Blender reads the user's own settings when this folder does not exist.
            .env("BLENDER_USER_RESOURCES", folder.folder("settings"))
            .env("FUSE_BRIDGE_FOLDER", folder.path())
            .env("FUSE_TEST_FOLDER", folder.path())
            .env("FUSE_TEST_ADDON", fs::canonicalize(repository().join(r"plugins\blender")).unwrap())
            .spawn()
            .unwrap();
        let editor = BlenderEditor::new().with_bridge_folder(folder.path()).with_step_pause(Duration::from_millis(20));
        let mut blender = Self { process: OwnBlender(process), editor, folder };
        let started = Instant::now();
        while !blender.editor.is_available(&Cancel::new()) {
            let is_running = matches!(blender.process.0.try_wait(), Ok(None));
            assert!(is_running && started.elapsed() < Duration::from_secs(60), "Blender did not start the bridge.");
            thread::sleep(Duration::from_millis(200));
        }
        blender
    }

    /// Does something as the user would, inside the test's own Blender.
    fn user(&self, code: &str) -> String {
        let result = self.folder.file("user.out");
        fs::rename(self.folder.write("user.new", code.as_bytes()), self.folder.file("user.py")).unwrap();
        for _ in 0..200 {
            if result.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let text = fs::read_to_string(&result).expect("Blender did not run the user's step.");
        fs::remove_file(result).unwrap();
        assert!(!text.contains("ERROR"), "{text}");
        text
    }

    fn cube_x(&self) -> String {
        self.user("result = round(bpy.data.objects['Cube'].location.x, 3)")
    }
    fn describe(&self) -> String {
        self.editor.describe(&Cancel::new()).unwrap()
    }
    fn undo(&self) -> Outcome<()> {
        self.editor.undo_last_plan(&Cancel::new())
    }
    #[track_caller]
    fn refused(&self, says: &str, steps: &[EditStep]) {
        let said = message(apply(&self.editor, steps));
        assert!(said.contains(says), "{said}");
    }
    fn link(&self) -> BlenderLink {
        running(self.folder.path(), PROCESS_NAME).remove(0)
    }
}

fn move_cube(x: &str) -> EditStep {
    step("move", &[("object", "Cube"), ("x", x)])
}

/// Sends one line as a stranger could, and returns the whole answer.
fn raw(link: &BlenderLink, line: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, link.port)).unwrap();
    stream.write_all(format!("{line}\n").as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
#[ignore = "opens the real Blender"]
fn every_action_shows_up_and_one_undo_restores_the_scene() {
    let blender = RealBlender::start();
    let before = blender.describe();
    assert!(before.contains("\"Cube\" mesh; at 0, 0, 0"), "{before}");
    let ball = [("kind", "sphere"), ("x", "2"), ("y", "0"), ("z", "1"), ("size", "1.5"), ("name", "Ball")];
    let key = [("kind", "area"), ("x", "0"), ("y", "-4"), ("z", "5"), ("power", "400"), ("name", "Key")];
    let steps = [
        step("move", &[("object", "Cube"), ("x", "-2"), ("z", "1")]),
        step("rotate", &[("object", "Cube"), ("z", "30")]),
        step("resize", &[("object", "Cube"), ("width", "3")]),
        step("set_material", &[("object", "Cube"), ("color", "#E58E26"), ("metallic", "0.5"), ("roughness", "0.2")]),
        step("bevel", &[("object", "Cube"), ("width", "0.2"), ("segments", "4")]),
        step("add_object", &ball),
        step("set_material", &[("object", "Ball"), ("color", "#0A3D62")]),
        step("smooth", &[("object", "Ball"), ("on", "false")]),
        step("subdivide", &[("object", "Ball"), ("levels", "1")]),
        step("resize", &[("object", "Ball"), ("factor", "1.2")]),
        step("add_object", &[("kind", "cone"), ("x", "0"), ("y", "3"), ("z", "1"), ("name", "Gone")]),
        step("delete", &[("object", "Gone")]),
        step("add_text", &[("text", "Chào"), ("x", "-1"), ("y", "-2"), ("z", "0"), ("name", "Title")]),
        step("set_text", &[("object", "Title"), ("text", "Xin chào")]),
        step("add_light", &key),
        step("set_light", &[("object", "Key"), ("color", "#FFD8A0")]),
        step("aim", &[("object", "Key"), ("x", "0"), ("y", "0"), ("z", "0")]),
        step("move", &[("object", "Camera"), ("x", "0"), ("y", "-12"), ("z", "5")]),
        step("aim", &[("object", "Camera"), ("x", "0"), ("y", "0"), ("z", "1")]),
        step("set_lens", &[("object", "Camera"), ("millimeters", "40")]),
        step("set_background", &[("color", "#202840"), ("strength", "0.5")]),
    ];
    assert_eq!(apply(&blender.editor, &steps).unwrap(), steps);

    let after = blender.describe();
    for part in [
        "\"Cube\" mesh; at -2, 0, 1; turned 0, 0, 30; size 3, 2, 2",
        "#E58E26 metallic 0.5 roughness 0.2",
        "\"Ball\" mesh; at 2, 0, 1",
        "\"Xin chào\"",
        "lens 40 mm",
    ] {
        assert!(after.contains(part), "{part} is missing in {after}");
    }
    assert!(!after.contains("Gone"));
    // The camera looks along its own -Z. From (0, -12, 5) towards (0, 0, 1) that is 4 down over 12 forward.
    let slope = blender.user("v = bpy.data.objects['Camera'].matrix_world.to_3x3().col[2]; result = round(-v.z / -v.y, 4)");
    assert_eq!(slope, "-0.3333");

    blender.undo().unwrap();
    assert_eq!(blender.describe(), before);
    assert!(blender.undo().is_err());
}

#[test]
#[ignore = "opens the real Blender"]
fn undo_skips_selection_clicks_but_keeps_the_users_later_work() {
    let blender = RealBlender::start();
    apply(&blender.editor, &[move_cube("5")]).unwrap();
    blender.user("bpy.ops.object.select_all(action='DESELECT'); bpy.ops.ed.undo_push(message='Select')");
    blender.undo().unwrap();
    assert_eq!(blender.cube_x(), "0.0");

    apply(&blender.editor, &[move_cube("5")]).unwrap();
    blender.user("bpy.data.objects['Light'].location.x = 9; bpy.ops.ed.undo_push(message='Move')");
    assert!(message(blender.undo()).contains("Ctrl+Z"));
    let both = "result = f\"{bpy.data.objects['Cube'].location.x} {bpy.data.objects['Light'].location.x}\"";
    assert_eq!(blender.user(both), "5.0 9.0");
}

#[test]
#[ignore = "opens the real Blender"]
fn undo_puts_back_a_later_change_it_cannot_see() {
    let blender = RealBlender::start();
    apply(&blender.editor, &[move_cube("5")]).unwrap();
    blender.user("bpy.context.scene['note'] = 'mine'; bpy.ops.ed.undo_push(message='Note')");
    message(blender.undo());
    assert_eq!(blender.user("result = bpy.context.scene.get('note')"), "mine");
    assert_eq!(blender.cube_x(), "5.0");
}

#[test]
#[ignore = "opens the real Blender"]
fn cancelling_keeps_finished_steps_undoable() {
    let blender = RealBlender::start();
    assert_eq!(apply_one_then_cancel(&blender.editor, &[move_cube("1"), move_cube("2")]), 1);
    assert_eq!(blender.cube_x(), "1.0");
    blender.undo().unwrap();
    assert_eq!(blender.cube_x(), "0.0");
}

#[test]
#[ignore = "opens the real Blender"]
fn refuses_what_it_should_not_touch() {
    let blender = RealBlender::start();
    blender.refused("isn't in what you have open", &[move_cube("5"), step("delete", &[("object", "Nope")])]);
    blender.user("o = bpy.data.objects['Light']; o.keyframe_insert('location')");
    blender.refused("is animated", &[move_cube("5"), step("move", &[("object", "Light"), ("x", "1")])]);
    assert_eq!(blender.cube_x(), "0.0");
    blender.user("bpy.ops.object.mode_set(mode='EDIT')");
    blender.refused("Object Mode", &[move_cube("5")]);
    blender.user("bpy.ops.object.mode_set(mode='OBJECT')");

    // Two copies sharing one mesh and material: only the named one changes.
    blender.user("c = bpy.data.objects['Cube'].copy(); c.name = 'Twin'; bpy.context.scene.collection.objects.link(c)");
    apply(&blender.editor, &[step("set_material", &[("object", "Twin"), ("color", "#FF0000")])]).unwrap();
    let text = blender.describe();
    assert!(!text.lines().find(|l| l.starts_with("\"Cube\"")).unwrap().contains("#FF0000"), "{text}");
}

#[test]
#[ignore = "opens the real Blender"]
fn refuses_a_plan_made_for_another_file() {
    let blender = RealBlender::start();
    blender.describe();
    blender.user("bpy.app.timers.register(lambda: bpy.ops.wm.read_homefile(use_factory_startup=True) and None, first_interval=0.1)");
    thread::sleep(Duration::from_secs(2));
    blender.refused("Another file", &[move_cube("5")]);
    assert_eq!(blender.cube_x(), "0.0");
    blender.describe();
    apply(&blender.editor, &[move_cube("5")]).unwrap();
    assert_eq!(blender.cube_x(), "5.0");
}

#[test]
#[ignore = "opens the real Blender"]
fn answers_only_to_the_token_and_the_fixed_commands() {
    let blender = RealBlender::start();
    let link = blender.link();
    for stranger in [r#"{"token":"wrong","command":"describe"}"#, r#"{"command":"describe"}"#, "GET / HTTP/1.1"] {
        assert_eq!(raw(&link, stranger), "", "{stranger}");
    }
    let trusted = |rest: Json| {
        let rest = rest.to_string();
        raw(&link, &format!("{{\"token\":\"{}\",{}", link.token, &rest[1..]))
    };
    let start = |action: &str, arguments: Json| json!({ "command": "start", "steps": [{ "action": action, "arguments": arguments }] });
    assert!(trusted(json!({ "command": "exec", "code": "import os" })).contains("unknown command"));
    assert!(trusted(start("__import__", json!({}))).contains("unknown action"));
    assert!(trusted(start("move", json!({ "object": "Cube", "x": 1 }))).contains("\"ok\": true"));
    let sneaky = json!({ "command": "step", "step": { "action": "move", "arguments": { "object": "Cube", "x": "1; import os" } } });
    assert!(trusted(sneaky).contains("must be a number"));
    assert!(blender.describe().contains("\"Cube\""));
}

#[test]
#[ignore = "opens the real Blender"]
fn strangers_cannot_stop_or_hold_the_bridge() {
    let blender = RealBlender::start();
    let link = blender.link();
    let nested = "[".repeat(100_000);
    assert_eq!(raw(&link, &nested), "");
    assert_eq!(raw(&link, &format!("{{\"token\":\"{}\",\"command\":{nested}", link.token)), "");
    // Only the first place counts.
    assert_eq!(raw(&link, &format!("{{\"command\":\"describe\",\"token\":\"{}\"}}", link.token)), "");
    assert!(blender.describe().contains("\"Cube\""));

    let mut slow = TcpStream::connect((Ipv4Addr::LOCALHOST, link.port)).unwrap();
    let stop = Cancel::new();
    let stopped = stop.clone();
    // Ends early when it is sent away.
    let dripping = thread::spawn(move || while slow.write_all(b" ").is_ok() && stopped.sleep(Duration::from_secs(1)).is_ok() {});
    thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    assert!(blender.describe().contains("\"Cube\""));
    assert!(started.elapsed() < Duration::from_secs(7));
    stop.cancel();
    dripping.join().unwrap();
}

#[test]
#[ignore = "opens the real Blender"]
fn a_step_fuse_stopped_waiting_for_never_lands() {
    let blender = RealBlender::start();
    let link = Arc::new(blender.link());
    let to_five = json!({ "action": "move", "arguments": { "object": "Cube", "x": 5 } });
    let start: Map<_, _> = object(json!({ "steps": [to_five] }));
    assert_eq!(link.clone().send("start", start, &Patience::unlimited()).unwrap()["ok"], true);
    // Keeps Blender's main thread busy, so the step has to wait its turn.
    blender.user("import time; bpy.app.timers.register(lambda: time.sleep(4), first_interval=0.3)");
    thread::sleep(Duration::from_millis(800));
    let patience = Patience { limit: Some(Duration::from_millis(500)), ..Patience::unlimited() };
    assert_eq!(link.send("step", object(json!({ "step": to_five })), &patience), Err(BridgeError::Stopped));
    thread::sleep(Duration::from_secs(5));
    assert_eq!(blender.cube_x(), "0.0");
}

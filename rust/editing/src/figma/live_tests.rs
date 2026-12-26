//! The real plugin files and the real Fuse side, joined over localhost in a hidden Edge. Only Figma itself is a stand-in
//! (fake_figma.html), so these prove the connection, the checks and the undo rules, not how the real Figma reacts.
//! `cargo test -p fuse-editing figma::live -- --ignored --test-threads=1 --skip in_the_real_figma`

use std::fs;
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::thread;
use std::time::{Duration, Instant};

use fuse_contracts::{AppEditor, Cancel, EditStep};
use serde_json::Map;
use tungstenite::{Message, WebSocket};

use super::http::client::{exchange, post};
use super::http::{Answer, HttpServer};
use super::proof::{FigmaProof, nonce};
use super::*;
use crate::bridged::{BridgeError, Patience};
use crate::testing::{PNG, TempFolder, apply, apply_one_then_cancel, free_port, message, plan, repository, step};

struct FakeFigma {
    // Before the folder, so that Edge has closed when the folder is deleted.
    edge: Edge,
    editor: Option<FigmaEditor>,
    port: u16,
    folder: TempFolder,
}

/// The hidden browser with the page of the fake Figma.
struct Edge {
    process: Child,
    profile: PathBuf,
    page: Option<Mutex<WebSocket<TcpStream>>>,
}

impl Drop for Edge {
    fn drop(&mut self) {
        // Edge moves itself to a process that is no child of the one started here, so it has to be asked to close.
        if let Some(page) = &self.page {
            let page = &mut *page.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let _ = page.send(Message::text(r#"{"id":0,"method":"Browser.close"}"#));
        }
        for _ in 0..80 {
            if matches!(self.process.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Edge {
    /// The port of its DevTools, once it has written it down.
    fn port(&self) -> Option<u16> {
        fs::read_to_string(self.profile.join("DevToolsActivePort")).ok()?.lines().next()?.parse().ok()
    }

    fn open(&self, wanted: impl Fn(&Json) -> bool) -> WebSocket<TcpStream> {
        let mut address = None;
        until("Edge did not open the page.", || {
            let Some(port) = self.port() else { return false };
            let request = format!("GET /json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
            let Ok((_, _, targets)) = exchange((Ipv4Addr::LOCALHOST, port).into(), request.as_bytes()) else { return false };
            let targets: Vec<Json> = serde_json::from_str(&targets).unwrap();
            let target = targets.iter().find(|t| wanted(t)).and_then(|t| t["webSocketDebuggerUrl"].as_str());
            address = target.map(|url| (port, url.to_owned()));
            address.is_some()
        });
        let (port, url) = address.unwrap();
        tungstenite::client(url, TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap()).unwrap().0
    }
}

fn evaluate(on: &mut WebSocket<TcpStream>, code: &str) -> String {
    static CALLS: AtomicU32 = AtomicU32::new(1);
    let id = CALLS.fetch_add(1, SeqCst);
    let parameters = json!({ "expression": code, "awaitPromise": true, "returnByValue": true });
    on.send(Message::text(json!({ "id": id, "method": "Runtime.evaluate", "params": parameters }).to_string())).unwrap();
    loop {
        let Message::Text(text) = on.read().unwrap() else { continue };
        let reply: Json = serde_json::from_str(&text).unwrap();
        if reply["id"] == id {
            assert!(reply["result"].is_object() && reply["result"]["exceptionDetails"].is_null(), "{code}: {reply}");
            return match &reply["result"]["result"]["value"] {
                Json::Null => String::new(),
                Json::String(text) => text.clone(),
                other => other.to_string(),
            };
        }
    }
}

#[track_caller]
fn until(otherwise: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("{otherwise}")
}

fn key_of(code: &str) -> String {
    FigmaProof::from_code(&code.replace('-', "")).secret_text()
}

fn is_ready(editor: &FigmaEditor) -> bool {
    editor.is_available(&Cancel::new())
}

impl FakeFigma {
    fn start() -> Self {
        let folder = TempFolder::new();
        let port = free_port();
        let editor = FigmaEditor::new(Arc::default()).with_code_file(folder.file("code.txt")).with_port(port);
        let editor = editor.with_step_pause(Duration::from_millis(10));
        editor.start().unwrap();
        let profile = folder.file("profile");
        let fake = fs::canonicalize(repository().join(r"tests\Fuse.Editing.Tests\fake_figma.html")).unwrap();
        let fake = fake.to_str().unwrap().trim_start_matches(r"\\?\").replace('\\', "/");
        let process = Command::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
            .args(["--headless=new", "--no-first-run", "--remote-debugging-port=0"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("file:///{fake}"))
            .spawn()
            .unwrap();
        let mut figma = Self { edge: Edge { process, profile, page: None }, editor: Some(editor), port, folder };
        let page = figma.edge.open(|t| t["url"].as_str().is_some_and(|url| url.ends_with("fake_figma.html")));
        figma.edge.page = Some(Mutex::new(page));
        until("The fake Figma did not load.", || figma.page("typeof start") == "function");
        let file = |name: &str| {
            let text = fs::read_to_string(repository().join(r"plugins\figma").join(name)).unwrap();
            json!(text.replace(&format!("localhost:{PORT}"), &format!("localhost:{port}"))).to_string()
        };
        figma.page(&format!("figma.clientStorage.setAsync('key', '{}'); ''", key_of(figma.editor().connection_code())));
        figma.page(&format!("start({}, {}); ''", file("code.js"), file("ui.html")));
        until("The plugin did not connect.", || is_ready(figma.editor()));
        figma
    }

    fn editor(&self) -> &FigmaEditor {
        self.editor.as_ref().unwrap()
    }

    /// Evaluates JavaScript in the fake Figma, which is how a test plays the user.
    fn page(&self, code: &str) -> String {
        evaluate(&mut self.edge.page.as_ref().unwrap().lock().unwrap(), code)
    }

    /// Evaluates JavaScript inside the plugin's window, which Edge runs apart from the page.
    fn window(&self, code: &str) -> String {
        evaluate(&mut self.edge.open(|t| t["type"] == "iframe"), code)
    }

    fn id(&self, layer: &str) -> String {
        self.page(&format!("'#' + {layer}.id"))
    }

    fn undo(&self) -> Outcome<()> {
        self.editor().undo_last_plan(&Cancel::new())
    }

    fn place(&self, x: &str) -> EditStep {
        step("place", &[("node", &self.id("box")), ("x", x)])
    }

    #[track_caller]
    fn refused(&self, says: &str, steps: &[EditStep]) {
        let said = message(apply(self.editor(), steps));
        assert!(said.contains(says), "{said}");
    }
}

#[test]
#[ignore = "opens a hidden Edge"]
fn every_action_runs_and_one_undo_restores_the_page() {
    let figma = FakeFigma::start();
    figma.editor().connector.pictures.add(figma.folder.write("dot.png", PNG)).unwrap();
    let before = figma.page("save()");
    let text = figma.editor().describe(&Cancel::new()).unwrap();
    for part in [
        "rectangle \"Box\" 50,300,100,100 fill #FF0000 selected",
        "text \"Xin chào\\nFuse\" font mixed fonts mixed sizes #000000",
        "auto layout horizontal gap 8",
        "Pictures: \"dot.png\"",
    ] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    let [hero, title, square, row, chip] = ["hero", "title", "box", "row", "chip"].map(|layer| figma.id(layer));
    let square = ("node", square.as_str());
    let card = [("kind", "frame"), ("x", "400"), ("y", "40"), ("width", "300"), ("height", "200"), ("parent", &hero)];
    let note = [("text", "Ghi chú"), ("x", "16"), ("y", "16"), ("parent", "Card"), ("name", "Note"), ("font", "Roboto")];
    let photo = [("picture", "dot.png"), ("x", "16"), ("y", "60"), ("width", "100"), ("parent", "Card"), ("name", "Photo")];
    let steps = [
        step("set_text", &[("node", &title), ("text", "Chào bạn nhé\nFigma")]),
        step("set_fill", &[square, ("color", "#0A3D62")]),
        step("set_stroke", &[square, ("color", "#FFFFFF"), ("width", "3")]),
        step("place", &[square, ("x", "60"), ("width", "240")]),
        step("set_radius", &[square, ("radius", "12")]),
        step("set_opacity", &[square, ("percent", "80")]),
        step("set_spacing", &[("node", &row), ("gap", "16"), ("padding", "4")]),
        step("set_order", &[square, ("to", "back")]),
        step("add_shape", &[&card[..], &[("name", "Card"), ("color", "#F6E58D"), ("radius", "8")]].concat()),
        step("add_text", &[&note[..], &[("size", "18"), ("color", "#333333"), ("align", "center")]].concat()),
        step("set_font", &[("node", "Note"), ("font", "Inter"), ("style", "Bold")]),
        step("add_image", &photo),
        step("delete", &[("node", &chip)]),
    ];
    assert_eq!(apply(figma.editor(), &steps).unwrap(), steps);

    for (code, value) in [
        ("title.characters", "Chào bạn nhé\nFigma"),
        (
            "[0, 13].map(i => title.data.letters[i].fontName.style + ' ' + title.data.letters[i].fontSize).join(' | ')",
            "Bold 40 | Regular 20",
        ),
        (
            "String(hero.children[0].id === box.id && box.x === 60 && box.width === 240 && box.opacity === 0.8 && box.cornerRadius === 12)",
            "true",
        ),
        ("hero.children.find(n => n.name === 'Card').children.map(n => n.name).join()", "Note,Photo"),
        ("(p => p.width + 'x' + p.height)(hero.children.find(n => n.name === 'Card').children[1])", "100x50"),
        ("String(row.children.length)", "0"),
    ] {
        assert_eq!(figma.page(code), value, "{code}");
    }

    figma.undo().unwrap();
    // Layers the plan made stay in the fake's table as removed, so compare the ones that were there.
    let count = serde_json::from_str::<Vec<Json>>(&before).unwrap().len();
    assert_eq!(figma.page(&format!("JSON.stringify(JSON.parse(save()).slice(0, {count}))")), before);
    assert!(message(figma.undo()).contains("nothing to undo"));
}

#[test]
#[ignore = "opens a hidden Edge"]
fn undo_skips_selection_but_keeps_the_users_later_work() {
    let figma = FakeFigma::start();
    apply(figma.editor(), &[figma.place("99")]).unwrap();
    figma.page("page.data.selection = [title]; commit(); ''");
    figma.undo().unwrap();
    assert_eq!(figma.page("String(box.x)"), "50");

    apply(figma.editor(), &[figma.place("99")]).unwrap();
    figma.page("window.remoteEdit = true; chip.opacity = 0.5; ''");
    thread::sleep(Duration::from_millis(100));
    figma.page("window.remoteEdit = false; hero.name = 'Mine'; commit(); ''");
    thread::sleep(Duration::from_millis(100));
    assert!(message(figma.undo()).contains("Ctrl+Z"));
    assert_eq!(figma.page("box.x + ' ' + hero.name"), "99 Mine");
}

#[test]
#[ignore = "opens a hidden Edge"]
fn cancelling_keeps_finished_steps_undoable() {
    let figma = FakeFigma::start();
    assert_eq!(apply_one_then_cancel(figma.editor(), &[figma.place("1"), figma.place("2")]), 1);
    assert_eq!(figma.page("String(box.x)"), "1");
    figma.undo().unwrap();
    assert_eq!(figma.page("String(box.x)"), "50");
}

#[test]
#[ignore = "opens a hidden Edge"]
fn closing_the_plugin_during_an_edit_ends_the_wait() {
    let figma = FakeFigma::start();
    let two = plan(DesignApp::FigmaWeb, &[figma.place("1"), figma.place("2")]);
    let started = Instant::now();
    let end = figma.editor().apply(&two, &Cancel::new(), &mut |_| _ = figma.page("document.querySelector('iframe').remove(); ''"));
    assert!(message(end).contains("plugin window"));
    assert!(started.elapsed() < Duration::from_secs(12)); // was 30 for the step and 30 more to end the plan
    assert_eq!(figma.page("String(box.x)"), "1");
}

#[test]
#[ignore = "opens a hidden Edge"]
fn refuses_what_it_should_not_touch() {
    let figma = FakeFigma::start();
    let place = figma.place("5");
    let with = |other: EditStep| [place.clone(), other];
    let delete = |node: &str| step("delete", &[("node", node)]);
    figma.refused("isn't in what you have open", &with(delete("#9:99")));
    figma.refused("isn't in what you have open", &with(delete(&figma.id("page"))));
    figma.refused("is locked", &with(delete(&figma.id("fixed"))));
    figma.refused("no picture", &with(step("add_image", &[("picture", r"C:\Windows\win.ini"), ("x", "0"), ("y", "0")])));
    assert_eq!(figma.page("String(box.x)"), "50");
    figma.refused("auto layout frame", &[step("place", &[("node", &figma.id("chip")), ("x", "5")])]);
    figma.refused("no font", &[step("set_font", &[("node", &figma.id("title")), ("font", "Nope")])]);

    figma.editor().describe(&Cancel::new()).unwrap();
    figma.page("figma.currentPage = other; listeners.currentpagechange.forEach(f => f()); ''");
    figma.refused("Another file or page", &[place]);
}

#[test]
#[ignore = "opens a hidden Edge"]
fn a_wrong_code_is_refused_and_the_right_one_is_remembered() {
    let figma = FakeFigma::start();
    figma.page("storage.clear(); document.querySelector('iframe').remove(); figma.showUI(__html__); ''");
    until("The closed window still counts.", || !is_ready(figma.editor()));
    let status = || figma.window("document.getElementById('status').textContent");
    let enter = |code: &str| {
        figma.window(&format!("document.getElementById('code').value = '{code}'; document.getElementById('connect').click(); ''"));
    };
    enter("AAAA");
    assert!(status().contains("12"));
    enter("AAAA-AAAA-AAAA");
    until("The wrong code was not refused.", || status().contains("match"));
    assert_eq!(figma.window("document.getElementById('pair').style.display"), "block");
    assert!(!is_ready(figma.editor()));
    assert_eq!(figma.page("String(storage.size)"), "0");

    enter(&figma.editor().connection_code().to_lowercase());
    until("The right code did not connect.", || is_ready(figma.editor()));
    assert_eq!(figma.page("storage.get('key')"), key_of(figma.editor().connection_code()));
}

#[test]
#[ignore = "opens a hidden Edge"]
fn runs_only_the_fixed_commands() {
    let figma = FakeFigma::start();
    assert!(figma.page("answer({ command: 'constructor' }).then(r => r.detail)").contains("unknown command"));
    let start = "answer({ command: 'start', steps: [{ action: 'toString', arguments: {} }] }).then(r => r.detail)";
    assert!(figma.page(start).contains("unknown action"));
}

#[test]
#[ignore = "opens a hidden Edge"]
fn several_open_plugins_stop_fuse_from_guessing() {
    let figma = FakeFigma::start();
    figma.page("document.body.append(document.querySelector('iframe').cloneNode()); ''");
    // The fake answers only its first window, so greet the second one by hand.
    let greet = "frames[1].postMessage({ pluginMessage: { type: 'key', key: storage.get('key') } }, '*'); ''";
    figma.page(greet);
    thread::sleep(Duration::from_millis(500));
    figma.page(greet);
    until("The second plugin did not connect.", || !is_ready(figma.editor()));
    assert!(message(figma.editor().describe(&Cancel::new())).contains("several Figma files"));
}

#[derive(Clone, Copy, PartialEq)]
enum Trick {
    MadeUp,
    Reflected,
    Replayed,
    /// The real Fuse is running too and the impostor passes everything on, changing only the plan.
    Relayed,
}

/// Another program takes Fuse's port. It knows the protocol and has recorded an earlier exchange, but not the code.
fn the_plugin_tells_an_impostor_nothing(trick: Trick) {
    let mut figma = FakeFigma::start();
    let code = figma.editor().connection_code().replace('-', "");
    figma.editor = None;
    let real_port = free_port();
    let real = FigmaLink::open(&code, real_port).unwrap();
    let (_, recorded) = post(real_port, "/figma/hello", &json!({ "nonce": nonce() }).to_string()).unwrap();

    let heard = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let changed = Arc::new(AtomicU32::new(0));
    let (hears, changes) = (heard.clone(), changed.clone());
    let impostor = HttpServer::open(figma.port, "/figma/", move |request| {
        let body = String::from_utf8(request.body).unwrap();
        hears.lock().unwrap().push((request.path.clone(), body.clone()));
        match trick {
            Trick::MadeUp => Answer::ok(json!({ "nonce": nonce(), "proof": nonce() }).to_string()),
            Trick::Reflected => {
                let said: Json = serde_json::from_str(&body).unwrap();
                Answer::ok(json!({ "nonce": said["nonce"], "proof": said["nonce"] }).to_string())
            }
            Trick::Replayed => Answer::ok(recorded.clone()),
            Trick::Relayed => match post(real_port, &request.path, &body) {
                Ok((200, answer)) if answer.contains("describe") => {
                    changes.fetch_add(1, SeqCst);
                    Answer::ok(answer.replace("describe", "finish"))
                }
                Ok((200, answer)) => Answer::ok(answer),
                _ => Answer::status(401),
            },
        }
    });
    let impostor = impostor.unwrap();

    figma.page(
        "window.reached = []; { const real = figma.ui.onmessage; \
         figma.ui.onmessage = m => { if (m.type === 'request') reached.push(m.request.command); return real(m); }; } ''",
    );
    if trick == Trick::Relayed {
        until("The plugin did not connect through the relay.", || real.connected().len() == 1);
        let patience = Patience { limit: Some(Duration::from_secs(5)), ..Patience::unlimited() };
        let asked = real.connected().remove(0).send("describe", Map::new(), &patience);
        assert_eq!(asked, Err(BridgeError::Stopped));
        assert_eq!(changed.load(SeqCst), 1);
    } else {
        until("The plugin did not reach the impostor.", || !heard.lock().unwrap().is_empty());
        thread::sleep(Duration::from_secs(5)); // longer than the plugin's retry
        let heard = heard.lock().unwrap();
        assert_eq!(heard.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["/figma/hello"]);
    }
    drop(impostor);

    assert_eq!(figma.page("reached.join()"), "");
    let key = figma.page("storage.get('key')");
    assert_eq!(key, key_of(&code));
    assert!(!heard.lock().unwrap().iter().any(|(_, body)| body.contains(&code) || body.contains(&key) || body.contains("Hero")));
}

#[test]
#[ignore = "opens a hidden Edge"]
fn the_plugin_tells_an_impostor_with_a_made_up_proof_nothing() {
    the_plugin_tells_an_impostor_nothing(Trick::MadeUp);
}

#[test]
#[ignore = "opens a hidden Edge"]
fn the_plugin_tells_an_impostor_that_reflects_its_nonce_nothing() {
    the_plugin_tells_an_impostor_nothing(Trick::Reflected);
}

#[test]
#[ignore = "opens a hidden Edge"]
fn the_plugin_tells_an_impostor_that_replays_nothing() {
    the_plugin_tells_an_impostor_nothing(Trick::Replayed);
}

#[test]
#[ignore = "opens a hidden Edge"]
fn the_plugin_tells_an_impostor_that_relays_nothing() {
    the_plugin_tells_an_impostor_nothing(Trick::Relayed);
}

/// Needs a person: open a new empty design file, run the plugin from plugins/figma, and enter the code from
/// .tools/tmp/figma-code-to-type.txt. Only touches layers it added itself.
#[test]
#[ignore = "needs a person with the real Figma"]
fn edits_and_undoes_in_the_real_figma() {
    let notes = repository().join(r".tools\tmp");
    let editor = FigmaEditor::new(Arc::default()).with_code_file(notes.join("figma-code.txt"));
    editor.start().unwrap();
    fs::write(notes.join("figma-code-to-type.txt"), editor.connection_code()).unwrap(); // the other file is protected
    let started = Instant::now();
    while !is_ready(&editor) {
        assert!(started.elapsed() < Duration::from_secs(15 * 60), "Nobody connected the plugin in 15 minutes.");
        thread::sleep(Duration::from_millis(500));
    }
    let describe = || editor.describe(&Cancel::new()).unwrap();
    let before = describe();
    assert!(before.contains("Nothing is in view.")); // never somebody's design

    let card = [("kind", "frame"), ("x", "0"), ("y", "0"), ("width", "400"), ("height", "300"), ("name", "Card")];
    let title = [("text", "Xin chào\nFuse"), ("x", "24"), ("y", "24"), ("parent", "Card"), ("name", "Title")];
    let dot = [("kind", "ellipse"), ("x", "24"), ("y", "160"), ("width", "80"), ("height", "80"), ("parent", "Card")];
    let steps = [
        step("add_shape", &[&card[..], &[("color", "#F6E58D"), ("radius", "12")]].concat()),
        step("add_text", &[&title[..], &[("font", "Inter"), ("style", "Bold"), ("size", "32")]].concat()),
        step("add_shape", &[&dot[..], &[("name", "Dot"), ("color", "#0A3D62")]].concat()),
        step("set_text", &[("node", "Title"), ("text", "Chào bạn\nFigma")]),
        step("place", &[("node", "Dot"), ("x", "200")]),
        step("set_opacity", &[("node", "Dot"), ("percent", "60")]),
        step("set_order", &[("node", "Dot"), ("to", "back")]),
    ];
    assert_eq!(apply(&editor, &steps).unwrap(), steps);
    let after = describe();
    assert!(after.contains("Chào bạn\\nFigma\" font Inter Bold 32") && after.contains("\"Dot\" 200,160,80,80 fill #0A3D62"), "{after}");
    editor.undo_last_plan(&Cancel::new()).unwrap();
    assert_eq!(describe(), before);
}

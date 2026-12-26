//! Only writes to its own folder. The Blender test uses its own Blender settings there.

use std::time::Instant;

use super::*;
use crate::blender::BlenderEditor;
use crate::figma;
use crate::testing::{TempFolder, message, repository};
use fuse_contracts::AppEditor;
use serde_json::Value as Json;

fn setup(folder: &TempFolder) -> AppSetup {
    AppSetup { folder: folder.file("Đồ của tôi"), blender_settings: None, blender_is_open: || false, find_blender: Box::new(|| None) }
}

fn found(blender: impl Into<PathBuf>) -> Box<dyn Fn() -> Option<PathBuf> + Send + Sync> {
    let blender = blender.into();
    Box::new(move || Some(blender.clone()))
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn the_figma_plugin_is_complete_and_can_be_written_again() {
    let temp = TempFolder::new();
    let first = setup(&temp).write_figma_plugin().unwrap();
    let guide = setup(&temp).write_figma_plugin().unwrap();
    assert_eq!(first, guide);
    let folder = guide.file.parent().unwrap();
    let source = repository().join(r"plugins\figma");
    assert_eq!(file_names(folder), ["code.js", "manifest.json", "ui.html"]);
    assert_eq!(file_names(folder), file_names(&source));
    for name in file_names(folder) {
        assert_eq!(fs::read(folder.join(&name)).unwrap(), fs::read(source.join(&name)).unwrap(), "{name}");
    }
    let manifest: Json = serde_json::from_slice(&fs::read(&guide.file).unwrap()).unwrap();
    for part in ["main", "ui"] {
        assert!(folder.join(manifest[part].as_str().unwrap()).is_file());
    }
    assert_eq!(manifest["networkAccess"]["allowedDomains"][0], format!("http://localhost:{}", figma::PORT));
    assert!(guide.steps.iter().any(|s| s.ends_with(guide.file.to_str().unwrap())));
}

#[test]
fn the_blender_add_on_holds_only_its_own_files() {
    let temp = TempFolder::new();
    setup(&temp).write_blender_add_on().unwrap();
    let guide = setup(&temp).write_blender_add_on().unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(guide.file).unwrap()).unwrap();
    let source = repository().join(r"plugins\blender\fuse_bridge");
    let mut names = vec![];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = vec![];
        io::copy(&mut entry, &mut bytes).unwrap();
        let name = entry.name().unwrap().into_owned();
        assert_eq!(bytes, fs::read(source.join(&name)).unwrap());
        names.push(name);
    }
    names.sort();
    assert_eq!(names, ["__init__.py", "actions.py", "blender_manifest.toml", "plan.py", "server.py"]);
    let wanted = file_names(&source).into_iter().filter(|n| n.ends_with(".py") || n.ends_with(".toml"));
    assert_eq!(names, wanted.collect::<Vec<_>>());
}

#[test]
fn says_why_blender_cannot_be_set_up() {
    let temp = TempFolder::new();
    let why = |setup: AppSetup| message(setup.install_blender_add_on(&Cancel::new()));
    assert!(why(setup(&temp)).contains("can't find Blender"));
    assert!(why(AppSetup { blender_is_open: || true, find_blender: found("blender.exe"), ..setup(&temp) }).contains("close Blender"));
    // Ends with an error.
    let not_blender = win::windows_folder().join(r"System32\where.exe");
    assert!(why(AppSetup { find_blender: found(not_blender), ..setup(&temp) }).contains("by hand"));
    assert!(why(AppSetup { find_blender: found(temp.file("missing.exe")), ..setup(&temp) }).contains("by hand"));
    assert!(message(setup_in_a_file(&temp).write_figma_plugin()).contains("couldn't write"));
}

/// Its folder cannot be made, because a file is in the way.
fn setup_in_a_file(temp: &TempFolder) -> AppSetup {
    AppSetup { folder: temp.write("file", b"").join("plugins"), ..setup(temp) }
}

#[test]
fn takes_the_newest_blender_that_is_not_too_old() {
    let program = |major, minor, name: &str| ((major, minor), PathBuf::from(name));
    let of = |programs: Vec<_>| newest(programs.into_iter());
    assert_eq!(of(vec![program(4, 5, "old")]), None);
    assert_eq!(of(vec![]), None);
    let several = vec![program(5, 0, "a"), program(5, 10, "b"), program(5, 10, "c"), program(5, 2, "d"), program(4, 9, "e")];
    assert_eq!(of(several), Some("b".into()));
    assert_eq!(folder_of_opener(r#""C:\Blender 5\blender-launcher.exe" "%1""#), Some(r"C:\Blender 5".into()));
    assert_eq!(folder_of_opener("blender %1"), None);
}

#[test]
fn a_program_that_takes_too_long_is_ended_with_all_it_started() {
    // A command window that starts a ping of its own.
    let slow = || {
        let mut command = Command::new(win::windows_folder().join(r"System32\cmd.exe"));
        command.args(["/d", "/c", "ping -n 60 127.0.0.1 & rem"]);
        command
    };
    let started = Instant::now();
    assert!(message(run(slow(), Duration::from_millis(500), &Cancel::new())).contains("by hand"));
    let cancel = Cancel::new();
    let other = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        other.cancel();
    });
    assert_eq!(run(slow(), INSTALL_TIMEOUT, &cancel).unwrap_err(), Fail::Cancelled);
    // The output only ends once the ping, which holds it too, is gone.
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
#[ignore = "opens the real Blender, with settings of its own"]
fn installs_twice_and_the_bridge_starts_with_blender() {
    let temp = TempFolder::new();
    let blender = find_blender().unwrap();
    let (settings, bridge) = (temp.folder("settings"), temp.folder("bridge"));
    for _ in 0..2 {
        AppSetup { find_blender: found(&blender), blender_settings: Some(settings.clone()), ..setup(&temp) }
            .install_blender_add_on(&Cancel::new())
            .unwrap();
    }
    assert!(settings.join(r"extensions\user_default\fuse_bridge\__init__.py").is_file());

    let mut process = Command::new(blender)
        .args(["--no-window-focus", "--offline-mode", "--window-geometry", "40", "40", "800", "600"])
        .env("BLENDER_USER_RESOURCES", &settings)
        .env("FUSE_BRIDGE_FOLDER", &bridge)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .unwrap();
    let editor = BlenderEditor::new().with_bridge_folder(bridge);
    let is_connected = (0..300).any(|_| {
        thread::sleep(Duration::from_millis(200));
        editor.is_available(&Cancel::new())
    });
    let described = editor.describe(&Cancel::new());
    process.kill().unwrap();
    process.wait().unwrap();
    assert!(is_connected, "The installed add-on did not start.");
    assert!(described.unwrap().contains("\"Cube\" mesh"));
}

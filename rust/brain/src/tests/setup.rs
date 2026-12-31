//! Finding, installing and signing in, with the stand-in as both the installer and Claude Code. Nothing is downloaded and no prompt is sent.

use std::time::Instant;

use super::*;
use crate::setup::Installer;
use crate::{ClaudeCodeSetup, ClaudeCodeStatus, SetupEvent, programs};

const MB: u64 = 1024 * 1024;

fn status(found: bool, version: Option<&str>, signed_in: Option<bool>) -> ClaudeCodeStatus {
    ClaudeCodeStatus { found, version: version.map(Into::into), signed_in, problem: None }
}

fn probe(answer: &str) -> ClaudeCodeStatus {
    let asker = asker();
    asker.folder.write("probe.txt", answer);
    asker.brain.probe(&Cancel::new()).unwrap()
}

#[test]
fn the_probe_tells_found_version_and_sign_in_and_nothing_about_the_account() {
    let signed_in = probe("signed-in");
    assert_eq!(signed_in, status(true, Some("2.1.346"), Some(true)));
    assert!(!format!("{signed_in:?}").contains("example.com"));
    assert_eq!(probe("signed-out"), status(true, Some("2.1.346"), Some(false)));

    let broken = probe("broken");
    assert!(broken.problem.as_ref().unwrap().contains("exit code 1"));
    assert_eq!(ClaudeCodeStatus { problem: None, ..broken }, status(true, None, None));

    let garbled = probe("garbled");
    assert!(garbled.problem.is_some());
    assert_eq!(ClaudeCodeStatus { problem: None, ..garbled }, status(true, Some("2.1.346"), None));

    let missing = asker_with(|o| o.claude_path = Some(o.working_directory.join("nowhere").join("claude.exe")));
    let missing = missing.brain.probe(&Cancel::new()).unwrap();
    assert_eq!(ClaudeCodeStatus { problem: None, ..missing }, status(false, None, None));
}

fn appears(path: &Path) {
    let until = Instant::now() + Duration::from_secs(20);
    while !path.exists() {
        assert!(Instant::now() < until, "{} never appeared", path.display());
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_check_nobody_waits_for_leaves_no_program_behind() {
    let asker = asker();
    asker.folder.write("probe.txt", "stuck");
    let cancel = Cancel::new();
    let program = thread::scope(|scope| {
        let probing = scope.spawn(|| asker.brain.probe(&cancel));
        let id = asker.folder.join("pid.txt");
        appears(&id);
        let program = win::open(fs::read_to_string(id).unwrap().parse().unwrap()).unwrap();
        cancel.cancel();
        assert_eq!(probing.join().unwrap(), Err(Fail::Cancelled));
        program
    });
    assert!(ends(&program));
}

#[test]
fn only_whole_paths_on_path_are_searched() {
    let folder = Folder::new();
    folder.write("planted.exe", "");
    let drive = &folder.to_str().unwrap()[..2];
    // The parts that are not whole paths would name the folder this runs in, where anyone may have put a program.
    let here = env::current_dir().unwrap();
    let name = "Cargo.toml";
    assert!(here.join(name).is_file());
    assert_eq!(programs::on_path(name, Some(&format!(".; ;;{drive};\\"))), None);
    assert_eq!(programs::on_path(name, None), None);
    assert_eq!(programs::on_path("planted.exe", Some(&format!(".;{}", folder.display()))), Some(folder.join("planted.exe")));
}

/// A setup whose installer is the stand-in, with the events it gave.
struct Stage {
    setup: ClaudeCodeSetup,
    events: Arc<Mutex<Vec<SetupEvent>>>,
    home: Arc<Folder>,
}

fn stage(mode: &str, has_claude: bool, change: impl FnOnce(&mut Installer)) -> Stage {
    let home = Arc::new(Folder::new());
    let mut installer = Installer {
        program: stand_in("fake_claude"),
        arguments: vec!["fake-install".into(), home.to_str().unwrap().into(), mode.into()],
        home: home.to_path_buf(),
        download_bytes: 1_000_000,
        free_bytes: |_| Ok(u64::MAX),
        install_timeout: Duration::from_secs(30),
        sign_in_timeout: Duration::from_secs(30),
        poll_interval: Duration::from_millis(100),
        search_path: false,
    };
    change(&mut installer);
    let events = Arc::new(Mutex::new(vec![]));
    let (seen, folder) = (events.clone(), home.clone());
    let sink = Arc::new(move |event| {
        if matches!(event, SetupEvent::SignInPage(_)) {
            folder.write("page-seen.txt", ""); // lets the stand-in's sign-in succeed
        }
        seen.lock().unwrap().push(event);
    });
    let claude_path = has_claude.then(|| stand_in("fake_claude"));
    let options = BrainOptions { claude_path, ..options(&home) };
    Stage { setup: ClaudeCodeSetup::with(options, installer, sink), events, home }
}

impl Stage {
    fn install(&self) -> Outcome<ClaudeCodeStatus> {
        self.setup.install(&Cancel::new(), &mut |_| {})
    }

    fn lines(&self) -> Vec<String> {
        let events = self.events.lock().unwrap();
        events.iter().filter_map(|event| if let SetupEvent::Output(line) = event { Some(line.clone()) } else { None }).collect()
    }

    fn answers(&self, probe: &str, login: &str) {
        self.home.write("probe.txt", probe);
        self.home.write("login.txt", login);
    }
}

#[test]
fn the_installer_runs_hidden_and_the_new_program_is_found_without_a_restart() {
    let stage = stage("installed", false, |_| {});
    let mut steps = vec![];
    let installed = stage.setup.install(&Cancel::new(), &mut |step| steps.push(step)).unwrap();
    assert_eq!(installed, status(true, Some("2.1.346"), Some(true)));
    assert_eq!(programs::find(Some(&stage.home), false), Some(stage.home.join(".local").join("bin").join("claude.exe")));
    let lines = stage.lines();
    assert_eq!(lines[0], format!("> {}", stage.setup.install_command()));
    assert!(lines.iter().any(|line| line.contains("Installation complete")), "{lines:?}");
    assert_eq!((steps[0], steps[steps.len() - 1]), (0.0, 1.0));
    assert!(steps.iter().any(|step| *step > 0.0 && *step <= 0.9), "{steps:?}"); // the download was measured as it grew
    assert!(steps.contains(&0.95) && steps.is_sorted(), "{steps:?}");
}

#[test]
fn fuse_runs_the_command_from_anthropics_setup_page_in_powershell() {
    let command = ClaudeCodeSetup::new(BrainOptions::default(), Arc::new(|_| {})).install_command();
    let expected = "powershell.exe\" -NoProfile -NonInteractive -Command \"irm https://claude.ai/install.ps1 | iex\"";
    assert!(command.ends_with(expected), "{command}");
}

#[test]
fn a_failed_install_says_what_to_do() {
    for (mode, expected) in [("region", "region"), ("broken", "didn't install"), ("nothing", "can't run")] {
        let stage = stage(mode, false, |_| {});
        let Err(Fail::Because { message, detail }) = stage.install() else { panic!("{mode}") };
        assert!(message.contains(expected), "{message}");
        assert!(detail.contains("fake-install"), "{detail}");
        assert_eq!(stage.lines().iter().any(|line| line.contains("exit code 1")), mode != "nothing");
    }
}

#[test]
fn too_little_disk_space_stops_before_downloading() {
    let stage = stage("installed", false, |installer| installer.free_bytes = |_| Ok(300 * MB));
    assert!(message(stage.install()).contains("300 MB"));
    assert!(!stage.home.join(".claude").exists());
}

#[test]
fn a_stopped_install_leaves_no_download_behind() {
    let stopped = stage("hang", false, |_| {});
    let downloads = stopped.home.join(".claude").join("downloads");
    let cancel = Cancel::new();
    let end = thread::scope(|scope| {
        scope.spawn(|| {
            // Once the download has begun.
            appears(&downloads);
            thread::sleep(Duration::from_millis(1500));
            cancel.cancel();
        });
        stopped.setup.install(&cancel, &mut |_| {})
    });
    assert_eq!(end, Err(Fail::Cancelled));
    assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
    assert!(stopped.lines().iter().any(|line| line.starts_with("Removed the unfinished download claude-")));

    let slow = stage("hang", false, |installer| installer.install_timeout = Duration::from_secs(3));
    assert!(message(slow.install()).contains("too long"));
    assert_eq!(fs::read_dir(slow.home.join(".claude").join("downloads")).unwrap().count(), 0);
}

#[test]
fn sign_in_returns_once_claude_code_says_signed_in() {
    // With "stay" the sign-in program keeps running after success, and is stopped.
    for login in ["ok", "stay"] {
        let stage = stage("installed", true, |_| {});
        stage.answers("signed-out", login);
        assert_eq!(stage.setup.sign_in(&Cancel::new()).unwrap().signed_in, Some(true));
        let events = stage.events.lock().unwrap();
        let pages: Vec<_> = events.iter().filter(|event| matches!(event, SetupEvent::SignInPage(_))).collect();
        assert_eq!(pages, [&SetupEvent::SignInPage("https://claude.ai/oauth/authorize?code=true&state=test".into())]);
        // The address is a key to the account, and what the program says is logged.
        let said: Vec<_> = events.iter().filter_map(|event| if let SetupEvent::Output(line) = event { Some(line) } else { None }).collect();
        assert!(said.iter().any(|line| line.contains("<link>")) && !said.iter().any(|line| line.contains("https://claude.ai/oauth")));
    }
}

#[test]
fn someone_already_signed_in_is_not_asked_again() {
    let stage = stage("installed", true, |_| {});
    stage.answers("signed-in", "fail");
    assert_eq!(stage.setup.sign_in(&Cancel::new()).unwrap().signed_in, Some(true));
}

#[test]
fn a_sign_in_that_fails_or_never_ends_says_what_to_do() {
    let failing = stage("installed", true, |_| {});
    failing.answers("signed-out", "fail");
    assert!(message(failing.setup.sign_in(&Cancel::new())).contains("Press Sign in to try again"));

    let waiting = stage("installed", true, |installer| installer.sign_in_timeout = Duration::from_secs(2));
    waiting.answers("signed-out", "wait");
    let started = Instant::now();
    assert!(message(waiting.setup.sign_in(&Cancel::new())).contains("5 minutes"));
    assert!((1.5..15.0).contains(&started.elapsed().as_secs_f64()), "{:?}", started.elapsed());

    let cancel = Cancel::new();
    let end = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_secs(1));
            cancel.cancel();
        });
        waiting.setup.sign_in(&cancel)
    });
    assert_eq!(end, Err(Fail::Cancelled));
}

#[test]
fn sign_in_without_claude_code_asks_to_install_first() {
    assert!(message(stage("installed", false, |_| {}).setup.sign_in(&Cancel::new())).contains("Press Install"));
}

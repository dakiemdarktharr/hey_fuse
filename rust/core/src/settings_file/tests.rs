use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use fuse_contracts::{ScreenEdge, SummonKey};

use super::*;
use crate::testing::TempFolder;

fn english() -> FuseSettings {
    FuseSettings { language: Some(UiLanguage::English), ..FuseSettings::default() }
}
fn with_folder(name: impl ToString) -> FuseSettings {
    FuseSettings { screenshot_folder: Some(name.to_string().into()), ..FuseSettings::default() }
}
fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect()
}
fn message(outcome: Outcome<()>) -> (String, String) {
    match outcome {
        Err(Fail::Because { message, detail }) => (message, detail),
        other => panic!("{other:?}"),
    }
}
/// Holds a file so that nobody else may open it, like OneDrive or antivirus software.
fn hold(path: &Path) -> File {
    OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
}
/// Everything announced so far, and the guard that keeps listening.
fn announced(store: &SettingsFile) -> (Arc<Mutex<Vec<FuseSettings>>>, Box<dyn Send + Sync>) {
    let heard: Arc<Mutex<Vec<FuseSettings>>> = Arc::default();
    let list = heard.clone();
    (heard, store.on_change(Box::new(move |s| list.lock().unwrap().push(s.clone()))))
}

#[test]
fn saved_settings_come_back_and_are_announced() {
    let folder = TempFolder::new();
    let path = folder.file("new").join("settings.json");
    let store = SettingsFile::open(&path);
    assert_eq!(store.current(), FuseSettings::default());
    let (heard, listening) = announced(&store);

    let changed = FuseSettings {
        voice_enabled: true,
        screenshot_folder: Some(r"D:\Ảnh chụp".into()),
        menu_key_enabled: false,
        summon_key: SummonKey::ScrollLock,
        island_edge: ScreenEdge::Left,
        island_at: 0.25,
        sound_volume: 1.0,
        ..english()
    };
    assert_eq!(store.save(changed.clone()), Ok(()));
    assert_eq!(heard.lock().unwrap().as_slice(), std::slice::from_ref(&changed));
    assert_eq!(SettingsFile::open(&path).current(), changed);
    assert_eq!(files_in(path.parent().unwrap()), [path]);

    drop(listening);
    assert_eq!(store.save(english()), Ok(()));
    assert_eq!(heard.lock().unwrap().len(), 1);
}

/// Written by the C# Fuse, whose writer escapes other letters and leaves out ".0".
#[test]
fn a_file_of_the_csharp_version_is_read_whole() {
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    let text = "{\r\n  \"Language\": \"English\",\r\n  \"VoiceEnabled\": true,\r\n  \"SaveScreenshots\": true,\r\n  \"ScreenshotFolder\": \"D:\\\\\\u1EA2nh\",\r\n  \"MenuKeyEnabled\": false,\r\n  \"StartWithWindows\": false,\r\n  \"KeepSkillLog\": true,\r\n  \"SummonKey\": \"RightCtrl\",\r\n  \"KeepBrand\": false,\r\n  \"TutorialDone\": true,\r\n  \"ShareUsage\": false,\r\n  \"SoundEnabled\": false,\r\n  \"SoundVolume\": 1,\r\n  \"IslandEdge\": \"Bottom\",\r\n  \"IslandAt\": 0.125\r\n}";
    fs::write(&path, text).unwrap();
    let expected = FuseSettings {
        language: Some(UiLanguage::English),
        voice_enabled: true,
        save_screenshots: true,
        screenshot_folder: Some(r"D:\Ảnh".into()),
        menu_key_enabled: false,
        start_with_windows: false,
        keep_skill_log: true,
        summon_key: SummonKey::RightCtrl,
        keep_brand: false,
        tutorial_done: true,
        share_usage: false,
        sound_enabled: false,
        sound_volume: 1.0,
        island_edge: ScreenEdge::Bottom,
        island_at: 0.125,
    };
    let store = SettingsFile::open(&path);
    assert_eq!(store.current(), expected);

    // And back: the same names in the same order.
    assert_eq!(store.save(expected), Ok(()));
    let names = |text: &str| text.lines().filter_map(|l| l.split('"').nth(1).map(str::to_owned)).collect::<Vec<_>>();
    assert_eq!(names(&fs::read_to_string(&path).unwrap()), names(text));
}

#[test]
fn an_unset_language_and_folder_are_written_as_null() {
    let text = json::write(&FuseSettings::default()).unwrap();
    assert!(text.contains(r#""Language": null"#) && text.contains(r#""ScreenshotFolder": null"#), "{text}");
    assert_eq!(json::read(text.as_bytes()).unwrap(), FuseSettings::default());
}

#[test]
fn quoted_numbers_and_padded_enum_names_keep_other_settings() {
    for text in [
        r#"{"SummonKey":"2","IslandEdge":" Right ","Language":" 1 ","SoundEnabled":false}"#,
        r#"{"SummonKey":" RightCtrl ","IslandEdge":"3","Language":" english ","SoundEnabled":false}"#,
    ] {
        let folder = TempFolder::new();
        let path = folder.file("settings.json");
        fs::write(&path, text).unwrap();
        let store = SettingsFile::open(path.clone());
        assert_eq!(store.current(), FuseSettings { summon_key: SummonKey::RightCtrl, island_edge: ScreenEdge::Right, sound_enabled: false, ..english() });
        assert!(path.exists() && store.unreadable_file().is_none());
    }
    for bad in ["-1", "6", "2.0", " ", "Right Ctrl"] {
        assert!(json::read(format!(r#"{{"SummonKey":"{bad}"}}"#).as_bytes()).is_err());
    }
}

#[test]
fn a_file_saved_by_an_editor_that_marks_its_encoding_is_read() {
    let text = r#"{ "Language": "english", "SummonKey": 5 }"#;
    let expected = FuseSettings { summon_key: SummonKey::Pause, ..english() };
    let utf16: Vec<u8> = std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    for bytes in [[b"\xEF\xBB\xBF", text.as_bytes()].concat(), utf16] {
        assert_eq!(json::read(&bytes).unwrap(), expected);
    }
}

#[test]
fn someone_who_used_fuse_in_vietnamese_keeps_their_settings_and_gets_english() {
    let folder = TempFolder::new();
    fs::write(folder.file("settings.json"), r#"{ "Language": "Vietnamese", "VoiceEnabled": true }"#).unwrap();
    let store = SettingsFile::open(folder.file("settings.json"));
    assert_eq!(store.current(), FuseSettings { voice_enabled: true, ..english() });
}

#[test]
fn settings_from_an_older_version_get_defaults_for_what_is_missing() {
    let folder = TempFolder::new();
    fs::write(folder.file("settings.json"), r#"{ "Language": "English", "RemovedLater": 1 }"#).unwrap();
    assert_eq!(SettingsFile::open(folder.file("settings.json")).current(), english());
}

#[test]
fn damaged_file_is_kept_aside_and_reported() {
    for content in ["", "null", r#"{ "Language": "Eng"#, r#"{ "Language": "Klingon" }"#, "[]", r#"{ "VoiceEnabled": null }"#] {
        let folder = TempFolder::new();
        fs::write(folder.file("settings.json"), content).unwrap();
        let store = SettingsFile::open(folder.file("settings.json"));
        // The user may have turned these off, and the file that said so is gone.
        assert_eq!(store.current(), FuseSettings { keep_brand: false, share_usage: false, ..FuseSettings::default() });
        assert_eq!(fs::read_to_string(store.unreadable_file().unwrap()).unwrap(), content);
        assert!(!folder.file("settings.json").exists());
        // Opened again before anything was saved, it still does not know what the user chose.
        let again = SettingsFile::open(folder.file("settings.json"));
        assert_eq!((again.current(), again.unreadable_file()), (store.current(), None));
        // Their next choice counts.
        assert_eq!(again.save(FuseSettings { share_usage: true, ..again.current() }), Ok(()));
        assert!(SettingsFile::open(folder.file("settings.json")).current().share_usage);
    }
}

#[test]
fn starting_with_windows_stays_as_it_is_when_the_settings_are_lost() {
    for now in [false, true] {
        let folder = TempFolder::new();
        let path = folder.file("settings.json");
        fs::write(&path, "{ damaged").unwrap();
        let store = SettingsFile::open_knowing(&path, || now);
        assert_eq!(store.current().start_with_windows, now);
        assert_eq!(SettingsFile::open_knowing(&path, || now).current().start_with_windows, now);
        // As the app saves it after such a start; then the file knows.
        assert_eq!(store.save(FuseSettings { language: Some(UiLanguage::English), ..store.current() }), Ok(()));
        assert_eq!(SettingsFile::open_knowing(&path, || !now).current().start_with_windows, now);
        // On in a new Fuse.
        assert!(SettingsFile::open_knowing(folder.file("new").join("settings.json"), || false).current().start_with_windows);
    }
}

#[test]
fn settings_that_are_there_but_cannot_be_opened_are_not_a_first_launch() {
    // A folder in the file's place: Windows refuses to read it, though something is there.
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    fs::create_dir(&path).unwrap();
    let store = SettingsFile::open_patiently(path.clone(), 2, Duration::ZERO, || false);
    assert!(store.read_problem().is_some() && !store.current().share_usage && !store.current().keep_brand);
    assert!(!store.current().start_with_windows);
    assert!(store.save(english()).is_err() && path.is_dir());
}

#[test]
fn failed_save_keeps_the_old_settings() {
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    let mut store = SettingsFile::open(&path);
    store.write_patience = Duration::from_millis(100);
    assert_eq!(store.save(english()), Ok(()));
    let held = hold(&path);
    let refused = store.save(FuseSettings { language: Some(UiLanguage::Vietnamese), ..FuseSettings::default() });
    drop(held);
    assert!(message(refused).0.starts_with("Windows did not let Fuse write to"));
    assert_eq!(store.current(), english());
    assert_eq!(SettingsFile::open(&path).current(), english());
}

#[test]
fn saves_at_the_same_time_do_not_collide() {
    let folder = TempFolder::new();
    let store = SettingsFile::open(folder.file("settings.json"));
    thread::scope(|scope| {
        for i in 0..20 {
            let store = &store;
            scope.spawn(move || assert_eq!(store.save(with_folder(i)), Ok(())));
        }
    });
    assert_eq!(SettingsFile::open(folder.file("settings.json")).current(), store.current());
}

#[test]
fn many_quick_saves_end_with_the_last_one_in_the_file() {
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    let store = SettingsFile::open(&path);
    let (heard, _listening) = announced(&store);
    for i in 0..50 {
        assert_eq!(store.save(with_folder(i)), Ok(()));
    }
    let last = with_folder(49);
    assert_eq!(SettingsFile::open(&path).current(), last);
    assert_eq!(store.current(), last);
    assert_eq!(heard.lock().unwrap().last(), Some(&last));
    assert_eq!(files_in(path.parent().unwrap()), [path]);
}

#[test]
fn a_file_held_by_another_program_is_read_once_it_is_let_go() {
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    let saved = FuseSettings { voice_enabled: true, ..english() };
    assert_eq!(SettingsFile::open(&path).save(saved.clone()), Ok(()));
    let held = hold(&path);
    let letting_go = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        drop(held);
    });
    let store = SettingsFile::open_patiently(path, 200, Duration::from_millis(20), || true);
    letting_go.join().unwrap();
    assert_eq!(store.read_problem(), None);
    assert_eq!(store.current(), saved);
}

#[test]
fn a_file_that_stays_held_is_reported_and_never_saved_over() {
    let folder = TempFolder::new();
    let path = folder.file("settings.json");
    assert_eq!(SettingsFile::open(&path).save(FuseSettings { voice_enabled: true, ..english() }), Ok(()));
    let before = fs::read(&path).unwrap();
    let held = hold(&path);
    let store = SettingsFile::open_patiently(path.clone(), 3, Duration::from_millis(10), || true);
    drop(held);

    // The user may have turned these off; until the file can be read they stay off. And it is not a first launch.
    let current = store.current();
    assert!(!current.share_usage && !current.keep_brand && current.tutorial_done);
    assert!(current.language.is_some());
    let problem = store.read_problem().cloned().unwrap();
    assert!(problem.to_string().contains("could not read its settings file"), "{problem}");
    assert_eq!(store.unreadable_file(), None);
    assert_eq!(store.save(english()), Err(problem));
    assert_eq!(fs::read(&path).unwrap(), before);
}

/// ERROR_ENCRYPTION_FAILED: Windows is still starting its encryption service.
const ENCRYPTION_FAILED: i32 = 6000;
const DISK_FULL: i32 = 112;

fn with_writer(
    folder: &TempFolder,
    patience_ms: u64,
    write: impl Fn(&FuseSettings) -> io::Result<()> + Send + Sync + 'static,
) -> SettingsFile {
    let mut store = SettingsFile::open_patiently(folder.file("settings.json"), 1, Duration::ZERO, || true);
    store.write = Box::new(write);
    store.write_patience = Duration::from_millis(patience_ms);
    store.write_pause = Duration::from_millis(5);
    store
}

/// A writer that fails until told to work, with what it wrote.
fn switchable(folder: &TempFolder, patience_ms: u64) -> (SettingsFile, Arc<AtomicBool>, Arc<Mutex<Vec<FuseSettings>>>) {
    let (works, written) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(vec![])));
    let (is_working, list) = (works.clone(), written.clone());
    let store = with_writer(folder, patience_ms, move |settings| {
        if !is_working.load(SeqCst) {
            return Err(io::Error::from_raw_os_error(ENCRYPTION_FAILED));
        }
        list.lock().unwrap().push(settings.clone());
        Ok(())
    });
    (store, works, written)
}

fn wait_until(is_done: impl Fn() -> bool) {
    let since = Instant::now();
    while !is_done() {
        assert!(since.elapsed() < Duration::from_secs(20), "It never happened.");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_write_that_fails_a_few_times_and_then_works_is_a_saved_setting() {
    let folder = TempFolder::new();
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = tries.clone();
    let store = with_writer(&folder, 30_000, move |_| match counted.fetch_add(1, SeqCst) {
        0 => Err(io::Error::from_raw_os_error(ENCRYPTION_FAILED)),
        1 | 2 => Err(io::ErrorKind::PermissionDenied.into()),
        _ => Ok(()),
    });
    let (heard, _listening) = announced(&store);
    let changed = FuseSettings { voice_enabled: true, ..english() };
    assert_eq!(store.save(changed.clone()), Ok(()));
    assert_eq!(tries.load(SeqCst), 4);
    assert_eq!(store.current(), changed);
    assert_eq!(*heard.lock().unwrap(), [changed]);
}

#[test]
fn a_write_that_always_fails_says_what_to_do_and_keeps_the_old_settings() {
    for (error, says) in [(ENCRYPTION_FAILED, "Windows did not let Fuse write to"), (DISK_FULL, "the disk is full")] {
        let folder = TempFolder::new();
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = tries.clone();
        let store = with_writer(&folder, 100, move |_| {
            counted.fetch_add(1, SeqCst);
            Err(io::Error::from_raw_os_error(error))
        });
        let before = store.current();
        let (heard, _listening) = announced(&store);
        let (message, detail) = message(store.save(english()));
        assert!(message.starts_with(says), "{message}");
        let cause = io::Error::from_raw_os_error(error).to_string();
        assert!(!message.contains(&cause));
        assert_eq!(detail, cause);
        assert!(tries.load(SeqCst) > 1);
        assert_eq!(store.current(), before);
        assert!(heard.lock().unwrap().is_empty(), "Nothing was saved.");
    }
}

#[test]
fn a_change_made_while_another_is_being_saved_builds_on_it_and_both_are_saved() {
    let folder = TempFolder::new();
    let (store, works, written) = switchable(&folder, 30_000);
    let both = FuseSettings { share_usage: false, voice_enabled: true, ..FuseSettings::default() };
    thread::scope(|scope| {
        let first = scope.spawn(|| store.save(FuseSettings { share_usage: false, ..store.current() }));
        // The change shows at once, though the file can't be written yet.
        wait_until(|| !store.current().share_usage);
        assert!(!first.is_finished());
        let second = scope.spawn(|| store.save(FuseSettings { voice_enabled: true, ..store.current() }));
        wait_until(|| store.current().voice_enabled);
        works.store(true, SeqCst);
        assert_eq!((first.join().unwrap(), second.join().unwrap()), (Ok(()), Ok(())));
    });
    assert_eq!(written.lock().unwrap().last(), Some(&both));
    assert_eq!(store.current(), both);
}

#[test]
fn saves_waiting_together_all_fail_together_and_a_later_one_can_work() {
    let folder = TempFolder::new();
    let (store, works, written) = switchable(&folder, 300);
    thread::scope(|scope| {
        let saves: Vec<_> = (0..3)
            .map(|i| {
                let save = scope.spawn({
                    let store = &store;
                    move || store.save(with_folder(i))
                });
                wait_until(|| store.current() == with_folder(i));
                save
            })
            .collect();
        // None may report success after the change was given up, which writing the old settings again would look like.
        for save in saves {
            assert!(save.join().unwrap().is_err());
        }
    });
    assert_eq!(store.current(), FuseSettings::default());
    assert!(written.lock().unwrap().is_empty());

    works.store(true, SeqCst);
    let later = FuseSettings { voice_enabled: true, ..store.current() };
    assert_eq!(store.save(later.clone()), Ok(()));
    assert_eq!(*written.lock().unwrap(), [later]);
}

#[test]
fn a_number_json_cannot_hold_is_refused_and_not_written() {
    let folder = TempFolder::new();
    let mut store = SettingsFile::open(folder.file("settings.json"));
    store.write_patience = Duration::ZERO;
    assert!(store.save(FuseSettings { island_at: f64::NAN, ..english() }).is_err());
    assert_eq!(store.current(), FuseSettings::default());
    assert!(!folder.file("settings.json").exists());
}

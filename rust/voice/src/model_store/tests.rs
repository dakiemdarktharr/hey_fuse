use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};

use fuse_contracts::Fail;

use super::*;
use crate::testing::{Bytes, FakeWeb, TempFolder, file, message, reply};

const NAME: &str = "m/model.bin";

fn content() -> Vec<u8> {
    (0..5000).map(|i| i as u8).collect()
}

fn store(folder: &TempFolder, web: Arc<dyn Web>) -> ModelStore {
    ModelStore { folder: folder.path().into(), files: vec![file(NAME, &content())], web, silence: SILENCE }
}

fn part(store: &ModelStore) -> PathBuf {
    store.path_of("m/model.bin.part")
}

#[test]
fn a_model_is_downloaded_once_with_progress_and_then_reused() {
    let folder = TempFolder::new();
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    let store = store(
        &folder,
        FakeWeb::new(move |_, _, _| {
            counted.fetch_add(1, SeqCst);
            reply(200, content())
        }),
    );
    let seen = Mutex::new(vec![]);
    store.ensure(&|p| seen.lock().unwrap().push(p), &Cancel::new()).unwrap();
    store.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(requests.load(SeqCst), 1);
    let last = seen.lock().unwrap().last().cloned();
    assert_eq!(last, Some(VoiceDownload { file: NAME.into(), bytes_done: 5000, total_bytes: 5000, has_stopped: false }));
    assert_eq!(fs::read(store.path_of(NAME)).unwrap(), content());
}

#[test]
fn a_partial_file_is_continued() {
    let folder = TempFolder::new();
    let store = store(&folder, FakeWeb::new(|_, from, _| reply(206, content()[from.unwrap() as usize..].to_vec())));
    fs::create_dir_all(folder.path().join("m")).unwrap();
    fs::write(part(&store), &content()[..2000]).unwrap();
    store.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(fs::read(store.path_of(NAME)).unwrap(), content());
}

#[test]
fn a_server_that_starts_over_replaces_the_partial_file() {
    let folder = TempFolder::new();
    let store = store(&folder, FakeWeb::new(|_, _, _| reply(200, content())));
    fs::create_dir_all(folder.path().join("m")).unwrap();
    fs::write(part(&store), &content()[..2000]).unwrap();
    store.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(fs::read(store.path_of(NAME)).unwrap(), content());
}

#[test]
fn a_finished_download_that_only_missed_its_name_is_not_downloaded_again() {
    let folder = TempFolder::new();
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    let store = store(
        &folder,
        FakeWeb::new(move |_, _, _| {
            counted.fetch_add(1, SeqCst);
            reply(200, content())
        }),
    );
    fs::create_dir_all(folder.path().join("m")).unwrap();
    fs::write(part(&store), content()).unwrap();
    store.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(requests.load(SeqCst), 0);
    assert_eq!(fs::read(store.path_of(NAME)).unwrap(), content());

    // As long as the right one, but damaged.
    fs::remove_file(store.path_of(NAME)).unwrap();
    fs::write(part(&store), vec![0; content().len()]).unwrap();
    store.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(requests.load(SeqCst), 1);
    assert_eq!(fs::read(store.path_of(NAME)).unwrap(), content());
}

/// Sends the first bytes, then goes silent.
fn stalls(first: usize) -> Arc<FakeWeb> {
    FakeWeb::new(move |_, _, cancel| {
        Ok(crate::win::web::Reply { status: 200, body: Box::new(Bytes::then_silence(content()[..first].to_vec(), cancel)) })
    })
}

#[test]
fn a_silent_connection_ends_with_a_message_and_the_next_try_continues() {
    let folder = TempFolder::new();
    let mut stalled = store(&folder, stalls(2000));
    stalled.silence = Duration::from_millis(300);
    let started = Instant::now();
    let error = stalled.ensure(&|_| {}, &Cancel::new()).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(message(&error).contains("network"));
    assert_eq!(fs::metadata(part(&stalled)).unwrap().len(), 2000);

    let asked = Arc::new(AtomicU64::new(0));
    let from_where = asked.clone();
    let healthy = store(
        &folder,
        FakeWeb::new(move |_, from, _| {
            from_where.store(from.unwrap(), SeqCst);
            reply(206, content()[from.unwrap() as usize..].to_vec())
        }),
    );
    healthy.ensure(&|_| {}, &Cancel::new()).unwrap();
    assert_eq!(asked.load(SeqCst), 2000);
    assert_eq!(fs::read(healthy.path_of(NAME)).unwrap(), content());
}

#[test]
fn a_download_that_ends_always_says_so() {
    let folder = TempFolder::new();
    let last = |store: &ModelStore, cancel: &Cancel| {
        let seen = Mutex::new(vec![]);
        let end = store.ensure(&|p| seen.lock().unwrap().push(p), cancel);
        (end.is_ok(), seen.into_inner().unwrap().pop().unwrap())
    };
    let mut stalled = store(&folder, stalls(2000));
    stalled.silence = Duration::from_millis(300);
    let (is_there, end) = last(&stalled, &Cancel::new());
    assert!(!is_there && end.has_stopped);

    // Turned off meanwhile.
    let cancel = Cancel::new();
    let (is_there, end) = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(100));
            cancel.cancel();
        });
        last(&store(&folder, stalls(2000)), &cancel)
    });
    assert!(!is_there && end.has_stopped);

    // Everything was here but for the name.
    let store = store(&folder, FakeWeb::new(|_, _, _| reply(200, content())));
    fs::write(part(&store), content()).unwrap();
    let (is_there, end) = last(&store, &Cancel::new());
    assert!(is_there && !end.has_stopped);
    assert_eq!(end.bytes_done, end.total_bytes);
}

#[test]
fn the_callers_own_cancellation_is_not_reported_as_a_silent_network() {
    let folder = TempFolder::new();
    let store = store(&folder, stalls(0));
    let cancel = Cancel::new();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(200));
            cancel.cancel();
        });
        assert_eq!(store.ensure(&|_| {}, &cancel), Err(Fail::Cancelled));
    });
}

#[test]
fn a_file_with_the_wrong_hash_is_rejected_and_removed() {
    let folder = TempFolder::new();
    let mut store = store(&folder, FakeWeb::new(|_, _, _| reply(200, content())));
    store.files[0].sha256 = "0".repeat(64);
    let error = store.ensure(&|_| {}, &Cancel::new()).unwrap_err();
    assert!(message(&error).contains("damaged"));
    assert!(!store.path_of(NAME).exists() && !part(&store).exists());
}

#[test]
fn a_network_failure_gives_a_plain_message() {
    let folder = TempFolder::new();
    let store = store(&folder, FakeWeb::new(|_, _, _| Err(io::Error::other("offline"))));
    let error = store.ensure(&|_| {}, &Cancel::new()).unwrap_err();
    assert!(message(&error).contains("Check the network"));
}

#[test]
fn the_shipped_files_are_pinned() {
    for file in shipped_models() {
        assert!(file.url.starts_with("https://huggingface.co/") && !file.url.contains("/main/"), "{}", file.url);
        assert!(file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }
}

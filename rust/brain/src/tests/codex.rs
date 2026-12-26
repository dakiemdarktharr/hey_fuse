//! Pictures, from a real child process that prints what Codex prints.

use std::time::Instant;

use serde_json::Value;

use super::*;
use crate::{CodexImageGenerator, CodexOptions};

struct Studio {
    codex: CodexImageGenerator,
    log: Log,
    home: Folder,
}

fn studio(timeout: Duration) -> Studio {
    let (home, log) = (Folder::new(), Log::default());
    home.write("login.txt", "Logged in using ChatGPT");
    let options =
        CodexOptions { codex_path: Some(stand_in("fake_codex")), codex_home: Some(home.to_path_buf()), timeout, ..Default::default() };
    Studio { codex: CodexImageGenerator::new(options, log.sink()), log, home }
}

fn request(scenario: &str) -> ImageRequest {
    let prompt = format!("Một con mèo. scenario:{scenario}");
    ImageRequest { prompt, tier: ImageTier::Draft, references: vec![], mask: None, portrait: false }
}

impl Studio {
    fn new() -> Self {
        studio(Duration::from_secs(30))
    }

    fn generate(&self, request: &ImageRequest) -> Outcome<GeneratedImage> {
        self.codex.generate(request, &Cancel::new())
    }

    fn seen(&self) -> Value {
        serde_json::from_slice(&fs::read(self.home.join("seen.json")).unwrap()).unwrap()
    }

    fn arguments(&self) -> Vec<String> {
        serde_json::from_value(self.seen()["args"].clone()).unwrap()
    }

    fn argument(&self, name: &str) -> String {
        let arguments = self.arguments();
        arguments[arguments.iter().position(|argument| argument == name).unwrap() + 1].clone()
    }
}

#[test]
fn the_picture_is_returned_without_a_price_and_no_files_are_left() {
    let studio = Studio::new();
    let pictures = studio.home.join("generated_images");
    fs::create_dir_all(pictures.join("the-users-own")).unwrap();
    let image = studio.generate(&request("picture")).unwrap();
    assert_eq!((&*image.png, image.cost_usd), (&[1, 2, 3][..], None));
    let left: Vec<_> = fs::read_dir(pictures).unwrap().map(|folder| folder.unwrap().file_name()).collect();
    assert_eq!(left, ["the-users-own"]);
    assert!(!Path::new(&studio.argument("-C")).exists());
    assert!(studio.seen()["request"].as_str().unwrap().contains("Một con mèo"));
    assert_eq!(studio.log.lines(), ["Codex picture: {\"input_tokens\":5}"]);
}

#[test]
fn codex_gets_no_shell_no_user_settings_and_no_api_key() {
    let studio = Studio::new();
    studio.generate(&request("picture")).unwrap();
    assert_eq!(studio.seen()["leaked"], serde_json::json!([]));
    let arguments = studio.arguments();
    assert!(arguments.iter().any(|argument| argument == "--ignore-user-config"));
    assert!(arguments.iter().any(|argument| argument == "shell_tool"));
    assert_eq!((studio.argument("-s").as_str(), studio.argument("-m").as_str()), ("read-only", "gpt-6-astra"));
}

#[test]
fn references_are_attached_and_named_in_order() {
    let studio = Studio::new();
    let references = vec![[0xFF, 0xD8, 9][..].into(), [0x89, 0x50, 9, 9][..].into()];
    studio.generate(&ImageRequest { portrait: true, references, ..request("picture") }).unwrap();
    let seen = studio.seen();
    let files = seen["references"].as_array().unwrap().iter();
    let files: Vec<_> = files.map(|file| (file["name"].as_str().unwrap().rsplit('\\').next().unwrap(), file["size"].as_u64())).collect();
    assert_eq!(files, [("reference1.jpeg", Some(3)), ("reference2.png", Some(4))]);
    let said = seen["request"].as_str().unwrap();
    assert!(said.find("reference1.jpeg") < said.find("reference2.png") && said.contains("portrait"), "{said}");
    assert!(studio.argument("-i").ends_with("reference1.jpeg"));
}

#[test]
fn a_reference_that_is_no_picture_and_too_many_of_them_are_refused() {
    let studio = Studio::new();
    let refused = |references| message(studio.generate(&ImageRequest { references, ..request("picture") }));
    assert!(refused(vec![[1, 2][..].into()]).contains("PNG, JPG or WEBP"));
    assert!(refused(vec![[0x89, 0x50][..].into(); 17]).contains("at most 16"));
    assert!(!studio.home.join("seen.json").exists());
}

#[test]
fn failures_say_what_to_do() {
    for (scenario, expected) in [
        ("limit", "no Codex usage left"),
        ("expired", "isn't signed in"),
        ("offline", "Check your connection"),
        ("old", "Update the Codex app"),
        ("declined", "It answered: The request is not allowed."),
        ("garbage", "can't read"),
    ] {
        let said = message(Studio::new().generate(&request(scenario)));
        assert!(said.contains(expected), "{scenario}: {said}");
    }
}

#[test]
fn nothing_is_asked_when_signed_out_or_billed_by_key() {
    let studio = Studio::new();
    studio.home.write("login.txt", "Logged in using an API key - sk-***");
    assert!(message(studio.generate(&request("picture"))).contains("would cost money"));
    fs::remove_file(studio.home.join("login.txt")).unwrap();
    assert!(message(studio.generate(&request("picture"))).contains("isn't signed in"));
    let masked = ImageRequest { mask: Some([1][..].into()), ..request("picture") };
    assert!(message(studio.generate(&masked)).contains("only part"));
    assert!(!studio.home.join("seen.json").exists());
}

#[test]
fn a_missing_program_is_reported() {
    let home = Folder::new();
    let options = CodexOptions { codex_path: Some(home.join("codex.exe")), ..Default::default() };
    let missing = CodexImageGenerator::new(options, Arc::new(|_| {}));
    assert!(!missing.is_configured());
    assert!(message(missing.generate(&request("picture"), &Cancel::new())).contains("isn't installed"));
}

#[test]
fn cancelling_or_waiting_too_long_ends_codex_and_its_children() {
    for is_cancelled in [true, false] {
        let studio = studio(Duration::from_secs(if is_cancelled { 30 } else { 5 }));
        let cancel = Cancel::new();
        let (running, end) = thread::scope(|scope| {
            let drawing = scope.spawn(|| studio.codex.generate(&request("hang"), &cancel));
            let ids = studio.home.join("pids.txt");
            let until = Instant::now() + Duration::from_secs(20);
            while !ids.exists() && Instant::now() < until {
                thread::sleep(Duration::from_millis(20));
            }
            let ids = fs::read_to_string(ids).unwrap();
            let running: Vec<_> = ids.split(' ').map(|id| win::open(id.parse().unwrap()).unwrap()).collect();
            if is_cancelled {
                cancel.cancel();
            }
            (running, drawing.join().unwrap())
        });
        if is_cancelled {
            assert_eq!(end, Err(Fail::Cancelled));
        } else {
            assert!(message(end).contains("took too long"));
        }
        assert_eq!(running.len(), 2);
        assert!(running.iter().all(ends));
        assert!(!Path::new(&studio.argument("-C")).exists());
    }
}

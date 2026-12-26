//! Stands in for claude.exe in tests. The user's request picks the behaviour; message shapes were copied from Claude Code 2.1.346.

use std::io::{BufRead, Write, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;
use std::{env, fs, process, thread};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["fake-install", home, mode] => install(Path::new(home), mode),
        ["auth", "login", ..] => login(),
        ["--version"] => probe(true),
        ["auth", "status", ..] => probe(false),
        _ => talk(&args),
    }
}

fn wait_forever() -> ! {
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

fn text_of(file: &str, or_else: &str) -> String {
    fs::read_to_string(file).map_or(or_else.into(), |text| text.trim().to_owned())
}

/// Stands in for PowerShell running Anthropic's installer: "fake-install <home> <mode>" writes where the real one does.
fn install(home: &Path, mode: &str) -> ExitCode {
    let downloads = home.join(".claude").join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    let download = downloads.join("claude-9.9.9-win32-x64.exe");
    if mode == "region" {
        eprintln!(
            "Failed to get a valid version from downloads.claude.ai (got unexpected content). See https://www.anthropic.com/supported-countries"
        );
        return ExitCode::FAILURE;
    }
    let mut file = fs::File::create(&download).unwrap();
    for _ in 0..10 {
        file.write_all(&[0; 100_000]).unwrap();
        thread::sleep(Duration::from_millis(if mode == "hang" { 1000 } else { 150 }));
    }
    drop(file);
    if mode == "hang" {
        wait_forever();
    }
    println!("Setting up Claude Code...");
    fs::remove_file(&download).unwrap();
    if mode == "broken" {
        eprintln!("Installation failed (exit code 1)");
        return ExitCode::FAILURE;
    }
    if mode == "installed" {
        let bin = home.join(".local").join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::copy(env::current_exe().unwrap(), bin.join("claude.exe")).unwrap();
    }
    println!("\u{2705} Installation complete!");
    ExitCode::SUCCESS
}

/// Sign-in: "login.txt" in the working folder picks what happens; success writes "signed-in" for the probe.
fn login() -> ExitCode {
    let how = text_of("login.txt", "ok");
    if how == "fail" {
        eprintln!("OAuth error: access denied");
        return ExitCode::FAILURE;
    }
    println!("Opening browser to sign in… If it didn't open, visit: https://claude.ai/oauth/authorize?code=true&state=test");
    if how == "wait" {
        wait_forever();
    }
    // Success only once the test has seen the page ("page-seen.txt"), so the order never depends on timing.
    while !Path::new("page-seen.txt").exists() {
        thread::sleep(Duration::from_millis(10));
    }
    // Whole, so a probe never reads half of it. A probe may be reading the old one just now.
    fs::write("probe.tmp", "signed-in").unwrap();
    while fs::rename("probe.tmp", "probe.txt").is_err() {
        thread::sleep(Duration::from_millis(10));
    }
    println!("Login successful.");
    if how == "stay" {
        wait_forever();
    }
    ExitCode::SUCCESS
}

/// A file "probe.txt" in the working folder picks the answer, so tests running at once do not share it.
fn probe(is_version: bool) -> ExitCode {
    let probe = text_of("probe.txt", "signed-in");
    match probe.as_str() {
        "broken" => return ExitCode::FAILURE,
        "stuck" => {
            fs::write("pid.tmp", process::id().to_string()).unwrap();
            fs::rename("pid.tmp", "pid.txt").unwrap();
            wait_forever();
        }
        _ if is_version => println!("2.1.346 (Claude Code)"),
        "garbled" => println!("not json"),
        _ => println!("{}", json!({ "loggedIn": probe == "signed-in", "authMethod": "claude.ai", "email": "someone@example.com" })),
    }
    ExitCode::SUCCESS
}

fn write(message: &Value) {
    let mut out = stdout().lock();
    // When Fuse is gone, so is this.
    if writeln!(out, "{message}").and_then(|()| out.flush()).is_err() {
        process::exit(0);
    }
}

fn event(event: Value) {
    write(&json!({ "type": "stream_event", "event": event }));
}
fn delta(text: &str) {
    event(json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": text } }));
}
fn begin_with(tokens: i64) {
    event(json!({ "type": "message_start", "message": { "usage": { "input_tokens": 2, "cache_read_input_tokens": tokens } } }));
}
fn begin() {
    begin_with(1000);
}
fn end_with(stop: &str) {
    event(json!({ "type": "message_delta", "delta": { "stop_reason": stop } }));
    write(&json!({ "type": "result", "subtype": "success", "is_error": false, "result": "" }));
}
fn end() {
    end_with("end_turn");
}
fn answer(text: &str) {
    begin();
    delta(text);
    end();
}
/// One character per chunk.
fn answer_slowly(text: &str) {
    begin();
    text.chars().for_each(|c| delta(c.encode_utf8(&mut [0; 4])));
    end();
}
fn init() {
    write(&json!({ "type": "system", "subtype": "init", "tools": ["WebSearch"] }));
}

fn talk(args: &[String]) -> ExitCode {
    let pid = process::id();
    let mut turns = 0;
    let mut waiting = String::new();
    let mut again: Option<String> = None;
    for line in stdin().lock().lines() {
        let Ok(line) = line else { break };
        let root: Value = serde_json::from_str(&line).unwrap();
        if root["type"] == "control_request" {
            if waiting == "stubborn" {
                continue;
            }
            write(&json!({ "type": "control_response", "response": { "subtype": "success", "request_id": root["request_id"] } }));
            delta("LATE TEXT");
            write(&json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }));
            waiting.clear();
            continue;
        }
        if root["type"] == "control_response" {
            let given = &root["response"]["response"];
            // Encoded, because the raw answer could look like one of Fuse's tags.
            if waiting == "details" {
                delta(&BASE64_STANDARD.encode(given.to_string()));
            } else {
                delta(given["behavior"].as_str().unwrap());
            }
            waiting.clear();
            end();
            continue;
        }

        turns += 1;
        let content = root["message"]["content"].as_array().unwrap();
        let prompt = content.last().unwrap()["text"].as_str().unwrap();
        // A message without a request is Fuse asking again: "say first||second" answers the second part then.
        let Some((_, request)) = prompt.rsplit_once("<user_request>\n") else {
            init();
            answer(again.take().as_deref().unwrap_or("ok"));
            continue;
        };
        let mut request = request.replace("\n</user_request>", "");
        if request.starts_with("say ")
            && let Some((first, second)) = request.clone().split_once("||")
        {
            again = Some(second.into());
            request = first.into();
        }
        init();
        let mut words = request.split(' ');
        let kind = words.next().unwrap_or_default();
        let next = words.next().unwrap_or_default();
        let last = words.next().unwrap_or_default();
        match kind {
            "who" => answer(&format!("{pid}/{turns}")),
            "full" => {
                begin_with(1_000_000);
                delta(&format!("{pid}/{turns}"));
                end();
            }
            "prompt" => answer(prompt),
            "promptfile" => {
                fs::write(format!("{next}.txt"), prompt).unwrap();
                answer("[POINT:10,20:Lưu]Bấm nút Lưu");
            }
            // A mockup whose brand is the remembered brand it was given.
            "brandecho" => {
                let block = prompt.split_once("brand description\">\n").and_then(|(_, rest)| rest.split_once("\n</"));
                let mut brand: Vec<_> = block.map_or("", |(lines, _)| lines).split('\n').filter(|line| !line.is_empty()).collect();
                brand.push("Logo mới thấy");
                let elements = json!([{ "id": "a", "kind": "box", "box": [0, 0, 9, 9] }]);
                answer(&format!("[MOCKUP]{}[/MOCKUP]", json!({ "brand": brand, "background": "#FFFFFF", "elements": elements })));
            }
            "blocks" => answer(&content.iter().map(|block| block["type"].as_str().unwrap()).collect::<Vec<_>>().join(",")),
            // How many it was sent, as search words and as a layout.
            "pictures" => {
                let pictures = content.iter().filter(|block| block["type"] == "image").count();
                answer(&format!("SEARCH: {pictures} pictures\nIDEA: {pictures} pictures | x\n<svg>1</svg>"));
            }
            // Encoded, because the arguments hold the system prompt and its example tags.
            "start" => {
                let names: Vec<_> = env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
                let start = json!({ "args": args, "env": names, "cwd": env::current_dir().unwrap() });
                answer(&BASE64_STANDARD.encode(start.to_string()));
            }
            "say" => answer_slowly(&request[4..]),
            // The request arrives with its tags escaped.
            "draw" => answer_slowly(&request[5..].replace("&lt;", "<")),
            "raw" => {
                begin();
                let mut out = stdout().lock();
                writeln!(out, r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"half \ud83d done"}}}}}}"#)
                    .unwrap();
                drop(out);
                end();
            }
            "search" => {
                begin();
                delta("Để mình tra.");
                event(json!({ "type": "content_block_start", "content_block": { "type": "tool_use", "name": "WebSearch" } }));
                event(json!({ "type": "content_block_start", "content_block": { "type": "text", "text": "" } }));
                delta("Xong.");
                end();
            }
            "endless" | "stubborn" => {
                begin();
                delta("a");
                waiting = kind.into();
            }
            "permission" => {
                begin();
                if last == "details" {
                    waiting = last.into();
                }
                let query = if last == "long" { "a".repeat(151) } else { "figma price".into() };
                let input = json!({ "query": query, "allowed_domains": ["secret.example"] });
                let asked = json!({ "subtype": "can_use_tool", "tool_name": next, "input": input });
                write(&json!({ "type": "control_request", "request_id": "p1", "request": asked }));
            }
            "silent" => {}
            // Claude Code says so each time it tries again.
            "offline" => {
                for attempt in 1..=1_000 {
                    write(&json!({ "type": "system", "subtype": "api_retry", "attempt": attempt }));
                    thread::sleep(Duration::from_millis(100));
                }
            }
            "crash" => {
                begin();
                delta("Một nửa");
                eprintln!("boom");
                return ExitCode::from(3);
            }
            "garbage" => {
                println!("this is not json");
            }
            "stop" => {
                begin();
                end_with(next);
            }
            "error" => {
                let text = json!([{ "type": "text", "text": "Not logged in" }]);
                write(&json!({ "type": "assistant", "error": next, "message": { "content": text } }));
                write(&json!({ "type": "result", "subtype": "success", "is_error": true, "api_error": last, "result": "Not logged in" }));
            }
            _ => answer("ok"),
        }
    }
    ExitCode::SUCCESS
}

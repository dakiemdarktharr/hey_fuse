//! Stands in for codex.exe. The word after "scenario:" in the request picks what happens; messages are copied from the real 0.167.0.
//! CODEX_HOME/login.txt holds what "login status" prints, and no file means signed out.

use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;
use std::{env, fs, io, process, thread};

use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let home = PathBuf::from(env::var_os("CODEX_HOME").unwrap());
    if args == ["login", "status"] {
        let login = fs::read_to_string(home.join("login.txt"));
        eprintln!("{}", login.as_deref().unwrap_or("Not logged in"));
        return if login.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    if args == ["child"] {
        thread::sleep(Duration::from_secs(60));
        return ExitCode::SUCCESS;
    }

    let request = io::read_to_string(io::stdin()).unwrap();
    let names = env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned());
    let leaked: Vec<_> = names.filter(|n| n.starts_with("OPENAI_") || n.starts_with("CODEX_") && n != "CODEX_HOME").collect();
    let files = fs::read_dir(env::current_dir().unwrap()).unwrap().flatten();
    let mut references: Vec<_> = files.map(|file| (file.path(), file.metadata().unwrap().len())).collect();
    references.sort();
    let references: Vec<_> = references.into_iter().map(|(name, size)| json!({ "name": name, "size": size })).collect();
    let seen = json!({ "args": args, "request": request, "leaked": leaked, "references": references });
    fs::write(home.join("seen.json"), seen.to_string()).unwrap();

    let id = format!("0198c5a7-{:04x}-7000-8000-{:012x}", process::id() & 0xffff, process::id());
    eprintln!("Reading additional input from stdin...");
    say(&json!({ "type": "thread.started", "thread_id": id }));
    say(&json!({ "type": "turn.started" }));
    match request.rsplit("scenario:").next().unwrap().trim() {
        "picture" => {
            let folder = home.join("generated_images").join(id);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("exec-1.png"), [1, 2, 3]).unwrap();
            reply("done");
            say(&json!({ "type": "turn.completed", "usage": { "input_tokens": 5 } }));
            ExitCode::SUCCESS
        }
        "declined" => {
            reply("The request is not allowed.");
            ExitCode::SUCCESS
        }
        "limit" => fail("You've hit your usage limit. Try again later."),
        "expired" => fail("unexpected status 401 Unauthorized: Missing bearer or basic authentication in header"),
        "offline" => fail("workspace routing discovery failed"),
        "old" => fail("The 'gpt-6-astra' model is not supported when using Codex with a ChatGPT account."),
        "garbage" => {
            println!("not json");
            ExitCode::SUCCESS
        }
        "hang" => {
            let mut child = Command::new(env::current_exe().unwrap()).arg("child").spawn().unwrap();
            fs::write(home.join("pids.tmp"), format!("{} {}", process::id(), child.id())).unwrap();
            fs::rename(home.join("pids.tmp"), home.join("pids.txt")).unwrap();
            let _ = child.wait();
            ExitCode::SUCCESS
        }
        _ => ExitCode::from(9),
    }
}

fn say(message: &Value) {
    println!("{message}");
}

fn reply(text: &str) {
    say(&json!({ "type": "item.completed", "item": { "id": "item_0", "type": "agent_message", "text": text } }));
}

fn fail(message: &str) -> ExitCode {
    say(&json!({ "type": "turn.failed", "error": { "message": message } }));
    ExitCode::FAILURE
}

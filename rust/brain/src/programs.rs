//! Where Claude Code is, how it is started, and what it says about itself without being asked a question.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs};

use fuse_contracts::{Cancel, Fail, Outcome};

use crate::options::BrainOptions;
use crate::process::{Ended, Event, Program, Stopped, command};
use crate::{json, win};

/// What the diagnostics panel shows about Claude Code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClaudeCodeStatus {
    /// claude.exe exists where Fuse looks for it.
    pub found: bool,
    /// Such as "2.1.346"; None when it could not be read.
    pub version: Option<String>,
    /// None when Claude Code did not say.
    pub signed_in: Option<bool>,
    /// What went wrong, in English for the log and report; None when all was read.
    pub problem: Option<String>,
}

fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len()).is_some_and(|n| n.eq_ignore_ascii_case(start))
}

/// Anything that would bill an API key, change the endpoint, load other code, or tie the child to a Claude session Fuse was launched
/// from.
pub fn is_removed(name: &str) -> bool {
    // The exception is a subscription sign-in made with `claude setup-token`.
    !name.eq_ignore_ascii_case("CLAUDE_CODE_OAUTH_TOKEN")
        && (starts_with(name, "ANTHROPIC_")
            || starts_with(name, "CLAUDE_CODE_")
            || ["CLAUDECODE", "NODE_OPTIONS", "OPENAI_API_KEY"].iter().any(|n| name.eq_ignore_ascii_case(n)))
}

/// The same for Codex: API keys and other endpoints, which would bill the API, and ties to a Codex session Fuse was launched from.
pub fn is_removed_for_codex(name: &str) -> bool {
    // NODE_OPTIONS can make a Node program load other code.
    starts_with(name, "OPENAI_") || starts_with(name, "CODEX_") || name.eq_ignore_ascii_case("NODE_OPTIONS")
}

/// The official installer's folder comes first and is read from disk each time, not from this process's PATH, so a Claude Code
/// installed while Fuse runs is found by the next question without restarting Fuse.
pub fn find(home: Option<&Path>, search_path: bool) -> Option<PathBuf> {
    let installed = home.map_or_else(win::profile, Path::to_path_buf).join(".local").join("bin").join("claude.exe");
    if installed.is_file() {
        return Some(installed);
    }
    if search_path { on_path("claude.exe", env::var("PATH").ok().as_deref()) } else { None }
}

/// The first folder of PATH that holds the program. Entries such as "." or "bin" mean another folder wherever Fuse is started, so they
/// are skipped.
pub fn on_path(program: &str, path: Option<&str>) -> Option<PathBuf> {
    // `is_absolute` asks for a drive and a root, or a network share.
    path?.split(';').map(str::trim).map(Path::new).filter(|folder| folder.is_absolute()).map(|f| f.join(program)).find(|p| p.is_file())
}

/// Whether Claude Code is there, which version, and whether it is signed in, without sending a prompt: `claude --version` and
/// `claude auth status --json`, which only read local state. Only the sign-in flag is read from the status, never the account.
/// A program that cannot be started is told in the status, not as a failure.
pub fn probe(options: &BrainOptions, home: Option<&Path>, search_path: bool, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
    let status = |found, version, signed_in, problem| Ok(ClaudeCodeStatus { found, version, signed_in, problem });
    let Some(path) = options.claude_path.clone().or_else(|| find(home, search_path)).filter(|p| p.is_file()) else {
        return status(false, None, None, Some("claude.exe was not found in ~/.local/bin or PATH.".into()));
    };
    let could_not_start = |e: String| status(true, None, None, Some(format!("Claude Code could not start: {e}")));
    if let Err(e) = fs::create_dir_all(&options.working_directory) {
        return could_not_start(e.to_string());
    }
    let (code, output) = match short_run(&path, &["--version"], &options.working_directory, cancel)? {
        Ok(end) => end,
        Err(e) => return could_not_start(e),
    };
    if code != Some(0) {
        return status(true, None, None, Some(format!("`claude --version` failed ({}).", ending(code))));
    }
    let version = output.trim().split(' ').next().unwrap_or_default().to_owned();
    let (signed_in, problem) = signed_in(&path, &options.working_directory, cancel)?;
    status(true, Some(version), signed_in, problem)
}

/// Only `claude auth status --json`, and only its sign-in flag; or why it is not known.
pub fn signed_in(path: &Path, folder: &Path, cancel: &Cancel) -> Outcome<(Option<bool>, Option<String>)> {
    let end = match short_run(path, &["auth", "status", "--json"], folder, cancel)? {
        Ok((code, output)) => match json::parse(&output).ok().and_then(|status| status.get("loggedIn")?.bool()) {
            Some(is_signed_in) => return Ok((Some(is_signed_in), None)),
            None => ending(code),
        },
        Err(e) => e,
    };
    Ok((None, Some(format!("`claude auth status` gave no sign-in answer ({end})."))))
}

fn ending(code: Option<i32>) -> String {
    code.map_or("no answer in 10 s".into(), |code| format!("exit code {code}"))
}

/// The exit code, or None when it did not finish in 10 seconds, and what it wrote; or why it could not start.
type ShortRun = Result<(Option<i32>, String), String>;

fn short_run(path: &Path, arguments: &[&str], folder: &Path, cancel: &Cancel) -> Outcome<ShortRun> {
    cancel.check()?;
    let mut program = match Program::start(command(path, arguments.iter().copied(), Some(folder), is_removed)) {
        Ok(program) => program,
        Err(e) => return Ok(Err(e.to_string())),
    };
    program.close_input();
    let mut output = String::new();
    let end = program.run(Instant::now() + Duration::from_secs(10), None, cancel, &mut |event| {
        if let Event::Line(line) = event {
            output.push_str(&line);
            output.push('\n');
        }
        Ok::<(), Fail>(())
    });
    match end {
        Ok(code) => Ok(Ok((Some(code), output))),
        Err(Ended::Stopped(Stopped::TooLate)) => Ok(Ok((None, String::new()))),
        Err(Ended::Stopped(Stopped::Cancelled)) => Err(Fail::Cancelled),
        Err(Ended::Early(fail)) => Err(fail),
    }
}

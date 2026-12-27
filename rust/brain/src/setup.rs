use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use std::{fs, io};

use fuse_contracts::{Cancel, Fail, Outcome, Sink};
use regex::Regex;

use crate::options::BrainOptions;
use crate::process::{Ended, Event, Program, Stopped, command};
use crate::programs::{self, ClaudeCodeStatus, is_removed};
use crate::win;

/// The command from Anthropic's setup page (code.claude.com/docs/en/setup), for PowerShell. It needs no administrator rights.
const OFFICIAL_COMMAND: &str = "irm https://claude.ai/install.ps1 | iex";

const MB: u64 = 1024 * 1024;
/// The download is about 310 MB, then the same again once installed.
const NEEDED_BYTES: u64 = 800 * MB;

/// How the installer is run. Tests swap the program; Fuse uses [`Installer::official`].
pub struct Installer {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// The user's own folder.
    pub home: PathBuf,
    pub download_bytes: u64,
    pub free_bytes: fn(&Path) -> io::Result<u64>,
    pub install_timeout: Duration,
    pub sign_in_timeout: Duration,
    pub poll_interval: Duration,
    /// Also look for claude.exe on PATH, as Fuse does; tests look only in `home`.
    pub search_path: bool,
}

impl Installer {
    fn official() -> Self {
        Self {
            program: win::system_folder().join("WindowsPowerShell").join("v1.0").join("powershell.exe"),
            arguments: ["-NoProfile", "-NonInteractive", "-Command", OFFICIAL_COMMAND].map(str::to_owned).into(),
            home: win::profile(),
            download_bytes: 320_000_000,
            free_bytes: win::free_bytes,
            install_timeout: Duration::from_secs(15 * 60),
            sign_in_timeout: Duration::from_secs(5 * 60),
            poll_interval: Duration::from_secs(2),
            search_path: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupEvent {
    /// Every line the installer and the sign-in write, for the log. Sign-in links appear here too; nothing secret is printed by either.
    Output(String),
    /// The sign-in page's address once Claude Code prints it, so the panel can offer to open it again if no browser came up.
    SignInPage(String),
}

/// Installs Claude Code with Anthropic's official Windows installer and starts Claude Code's own sign-in, so nobody needs a terminal.
/// Fuse never reads, copies or stores the sign-in: Claude Code keeps it, and Fuse only asks whether there is one.
pub struct ClaudeCodeSetup {
    options: BrainOptions,
    installer: Installer,
    events: Sink<SetupEvent>,
}

impl ClaudeCodeSetup {
    pub fn new(options: BrainOptions, events: Sink<SetupEvent>) -> Self {
        Self::with(options, Installer::official(), events)
    }

    pub(crate) fn with(options: BrainOptions, installer: Installer, events: Sink<SetupEvent>) -> Self {
        Self { options, installer, events }
    }

    fn output(&self, line: impl Into<String>) {
        (self.events)(SetupEvent::Output(line.into()));
    }

    /// The exact command [`Self::install`] runs, for the log and the diagnostics report.
    pub fn install_command(&self) -> String {
        let mut command = format!("\"{}\"", self.installer.program.display());
        for argument in &self.installer.arguments {
            command += &if argument.contains(' ') { format!(" \"{argument}\"") } else { format!(" {argument}") };
        }
        command
    }

    /// Found, version and sign-in, without sending a prompt.
    pub fn check(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
        programs::probe(&self.options, Some(&self.installer.home), self.installer.search_path, cancel)
    }

    /// Runs the official installer hidden and returns what [`Self::check`] found afterwards: always found.
    ///
    /// `progress` goes from 0 to 1. The download is most of it, measured by the file it writes; the rest is told as it finishes.
    pub fn install(&self, cancel: &Cancel, progress: &mut dyn FnMut(f64)) -> Outcome<ClaudeCodeStatus> {
        let home = &self.installer.home;
        let free = (self.installer.free_bytes)(home).map_err(|e| {
            Fail::new("Fuse couldn't see how much space your drive has. Press Retry.", format!("Free space of {}: {e}", home.display()))
        })?;
        if free < NEEDED_BYTES {
            return Err(Fail::new(
                format!(
                    "The drive with your user folder has only {} MB free; Claude Code needs about {} MB. Free some space, then press Retry.",
                    free / MB,
                    NEEDED_BYTES / MB
                ),
                format!("{free} bytes free for {}", home.display()),
            ));
        }

        let command = self.install_command();
        self.output(format!("> {command}"));
        progress(0.0);
        let folder = home.join(".claude").join("downloads");
        // Only files that were not there before are this install's. Creation times can't tell: Windows gives a file made again under a
        // recently deleted name the old one's creation time.
        let before: HashSet<_> = downloads(&folder).map(|(name, _)| name).collect();
        let is_new = |(name, _): &(String, PathBuf)| !before.contains(name);
        let mut lines = vec![];
        let program = self.start(&self.installer.program, self.installer.arguments.iter().map(String::as_str), None)?;
        let until = Instant::now() + self.installer.install_timeout;
        let mut next_look = Instant::now();
        let ended = program.run(until, Some(Duration::from_millis(250)), cancel, &mut |event| {
            if let Event::Line(line) | Event::Error(line) = event {
                self.output(line.as_str());
                if line.starts_with("Setting up Claude Code") {
                    progress(0.95);
                }
                lines.push(line);
            } else if Instant::now() >= next_look {
                next_look = Instant::now() + Duration::from_millis(200);
                // A folder listing can show an old size for a file being written; asking about the file itself does not.
                let sizes = downloads(&folder).filter(is_new).filter_map(|(_, file)| Some(fs::metadata(file).ok()?.len()));
                let size = sizes.max().unwrap_or(0);
                if size > 0 {
                    progress((0.9 * size as f64 / self.installer.download_bytes as f64).min(0.9));
                }
            }
            Ok::<(), Fail>(())
        });
        if cancel.is_cancelled() {
            self.remove_leftovers(downloads(&folder).filter(is_new));
        }
        let code = match ended {
            Ok(code) => Some(code),
            Err(Ended::Stopped(Stopped::TooLate)) => None,
            Err(Ended::Stopped(Stopped::Cancelled)) => return Err(Fail::Cancelled),
            Err(Ended::Early(fail)) => return Err(fail),
        };

        let said = lines[lines.len().saturating_sub(20)..].join("\n");
        if code != Some(0) {
            self.output(code.map_or("The installer did not finish in time and was stopped.".into(), |code| {
                format!("The installer ended with exit code {code}.")
            }));
            let message = if said.contains("supported-countries") {
                "Couldn't download Claude Code: the service can't be reached or isn't available in your region. Check your connection, then press Retry."
            } else if said.contains("32-bit") {
                "Claude Code needs 64-bit Windows."
            } else if code.is_none() {
                "Installing Claude Code took too long, so Fuse stopped it. Check your connection, then press Retry."
            } else {
                "Claude Code didn't install. Check your connection, then press Retry; the details are in the log."
            };
            let end = code.map_or("timed out".into(), |code| format!("exit code {code}"));
            return Err(Fail::new(message, format!("{command} -> {end}\n{said}").trim()));
        }

        let status = self.check(cancel)?;
        if !status.found || status.version.is_none() {
            return Err(Fail::new(
                "The installer finished but Fuse can't run Claude Code. Press Retry; if it still fails, send the diagnostics report.",
                format!("{command} -> exit code 0, then {status:?}\n{said}").trim(),
            ));
        }
        progress(1.0);
        Ok(status)
    }

    /// Starts Claude Code's own sign-in (`claude auth login --claudeai`), which opens the browser, and returns once
    /// `claude auth status` says signed in. Returns at once when already signed in.
    pub fn sign_in(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
        static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://\S+").unwrap());
        let status = self.check(cancel)?;
        let path = self.options.claude_path.clone().or_else(|| programs::find(Some(&self.installer.home), self.installer.search_path));
        let Some(path) = path.filter(|_| status.found) else {
            return Err(Fail::new("Claude Code isn't installed yet. Press Install first.", "Sign-in without claude.exe"));
        };
        if status.signed_in == Some(true) {
            return Ok(status);
        }

        let folder = &self.options.working_directory;
        let program = self.start(&path, ["auth", "login", "--claudeai"], Some(folder))?;
        let until = Instant::now() + self.installer.sign_in_timeout;
        let mut next_look = Instant::now() + self.installer.poll_interval;
        let ended = program.run(until, Some(self.installer.poll_interval), cancel, &mut |event| {
            if let Event::Line(line) | Event::Error(line) = event {
                let page = LINK.find(&line).map(|link| link.as_str().to_owned());
                // The page's address is a key to the user's account, so it stays out of what is shown and logged.
                self.output(LINK.replace_all(&line, "<link>"));
                if let Some(page) = page {
                    (self.events)(SetupEvent::SignInPage(page));
                }
            }
            if Instant::now() < next_look {
                return Ok(());
            }
            // Cheap: one short local command that reads Claude Code's own state, at most every two seconds.
            let looked = programs::signed_in(&path, folder, cancel);
            next_look = Instant::now() + self.installer.poll_interval;
            match looked {
                Ok((Some(true), _)) => Err(Ok(())),
                Ok(_) => Ok(()),
                Err(fail) => Err(Err(fail)),
            }
        });
        // Whatever happened, the sign-in program has not outlived the call above.
        let code = match ended {
            Ok(code) => Some(code),
            Err(Ended::Early(Ok(()))) => return self.check(cancel),
            Err(Ended::Early(Err(fail))) => return Err(fail),
            Err(Ended::Stopped(Stopped::Cancelled)) => return Err(Fail::Cancelled),
            Err(Ended::Stopped(Stopped::TooLate)) => None,
        };
        let (is_signed_in, problem) = programs::signed_in(&path, folder, cancel)?;
        if is_signed_in == Some(true) {
            return self.check(cancel);
        }
        Err(match code {
            Some(code) => Fail::new(
                "Signing in to Claude didn't finish. Press Sign in to try again; you need a Claude plan (Pro or Max).",
                format!("claude auth login ended with exit code {code} while not signed in. {}", problem.unwrap_or_default()).trim(),
            ),
            None => Fail::new("Sign-in wasn't finished within 5 minutes. Press Sign in to open the page again.", "Sign-in timed out"),
        })
    }

    /// Its input stays open and empty: a program waiting for typing waits, rather than reading the end of the input as an answer.
    fn start<'a>(&self, program: &Path, arguments: impl IntoIterator<Item = &'a str>, folder: Option<&Path>) -> Outcome<Program> {
        Program::start(command(program, arguments, folder, is_removed)).map_err(|e| {
            Fail::new(
                "Windows didn't let Fuse run this program. Press Retry; if it still fails, send the diagnostics report.",
                format!("{}: {e}", program.display()),
            )
        })
    }

    /// A stopped installer can't clean up its own download, which is 310 MB on a drive that may be nearly full.
    fn remove_leftovers(&self, files: impl Iterator<Item = (String, PathBuf)>) {
        for (name, file) in files {
            self.output(match fs::remove_file(&file) {
                Ok(()) => format!("Removed the unfinished download {name}."),
                Err(e) => format!("Could not remove {}: {e}", file.display()),
            });
        }
    }
}

/// The installer's downloads: each one's name in lower case, and the file.
fn downloads(folder: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let named = files.map(|file| (file.file_name().to_string_lossy().to_lowercase(), file.path()));
    named.filter(|(name, _)| name.starts_with("claude-") && name.ends_with(".exe"))
}

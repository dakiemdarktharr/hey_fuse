use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, io};

use fuse_contracts::{Cancel, Fail, GeneratedImage, ImageGenerator, ImageRequest, Outcome, Sink};

use crate::json::{self, Json};
use crate::process::{Ended, Event, Program, Stopped, command};
use crate::programs::{is_removed_for_codex, on_path};
use crate::text::{length, lower};
use crate::win;

const MAX_REFERENCES: usize = 16;

/// Each of these adds instructions or tools to every request, and some reach the user's files and accounts.
#[rustfmt::skip]
const UNUSED: [&str; 16] = [
    "shell_tool", "unified_exec", "shell_snapshot", "plugins", "remote_plugin", "apps", "hooks", "multi_agent", "goals", "skill_search",
    "tool_suggest", "workspace_dependencies", "browser_use", "browser_use_external", "in_app_browser", "computer_use",
];

#[derive(Clone, Debug)]
pub struct CodexOptions {
    /// None looks for the installed Codex.
    pub codex_path: Option<PathBuf>,
    /// None uses CODEX_HOME, or .codex in the user's folder. Only the pictures Fuse asked for are read from it.
    pub codex_home: Option<PathBuf>,
    pub model: String,
    /// A picture usually takes under a minute.
    pub timeout: Duration,
}

impl Default for CodexOptions {
    fn default() -> Self {
        Self { codex_path: None, codex_home: None, model: "gpt-6-astra".into(), timeout: Duration::from_secs(5 * 60) }
    }
}

/// Pictures from the Codex program, paid for by the ChatGPT plan it is signed in with. Nothing is retried and no other source is tried.
/// Codex chooses the quality, so both tiers give the same picture.
pub struct CodexImageGenerator {
    options: CodexOptions,
    report: Sink<String>,
}

/// Why Codex gave no output to use.
enum Trouble {
    Fail(Fail),
    /// It wrote something that is not its protocol.
    Unreadable(String),
}

impl From<Fail> for Trouble {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}

/// What Codex said about a picture.
#[derive(Default)]
struct Said {
    failure: Option<String>,
    reply: Option<String>,
}

/// Is removed with all in it. A leftover file must not lose a finished picture, so a failure to remove it is not told.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl CodexImageGenerator {
    /// `report` is told what each request used of the ChatGPT plan, in tokens. For logs.
    pub fn new(options: CodexOptions, report: Sink<String>) -> Self {
        Self { options, report }
    }

    fn home(&self) -> PathBuf {
        let from_environment = || env::var_os("CODEX_HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
        self.options.codex_home.clone().or_else(from_environment).unwrap_or_else(|| win::profile().join(".codex"))
    }

    fn find(&self) -> Option<PathBuf> {
        if let Some(path) = &self.options.codex_path {
            return Some(path.clone()).filter(|path| path.is_file());
        }
        // Each update of the Codex app puts its program in a new folder.
        let versions = fs::read_dir(win::local_app_data().join("OpenAI").join("Codex").join("bin")).into_iter().flatten().flatten();
        let programs = versions.map(|version| version.path().join("codex.exe")).filter(|path| path.is_file());
        let newest = programs.max_by_key(|path| fs::metadata(path).and_then(|file| file.modified()).ok());
        newest.or_else(|| on_path("codex.exe", env::var("PATH").ok().as_deref()))
    }

    /// Codex can also be signed in with an API key, which would bill every picture without the user choosing that.
    fn check_sign_in(&self, path: &Path, folder: &Path, until: Instant, cancel: &Cancel) -> Result<(), Trouble> {
        let mut status = String::new();
        let code = self.run(path, folder, &["login", "status"], "", until, cancel, &mut |event| {
            if let Event::Line(line) | Event::Error(line) = event {
                status.push_str(&line);
                status.push('\n');
            }
            Ok(())
        })?;
        if code != 0 {
            return Err(signed_out(format!("codex login status: exit {code}")).into());
        }
        if lower(&status).contains("chatgpt") {
            return Ok(());
        }
        Err(Fail::new(
            "Codex is signed in with an API key, so each picture would cost money. Sign in to Codex with ChatGPT, then try again.",
            "Codex is not signed in with ChatGPT",
        )
        .into())
    }

    #[expect(clippy::too_many_arguments, reason = "one call for both things Codex is asked")]
    fn run(
        &self,
        path: &Path,
        folder: &Path,
        arguments: &[&str],
        input: &str,
        until: Instant,
        cancel: &Cancel,
        on: &mut dyn FnMut(Event) -> Result<(), String>,
    ) -> Result<i32, Trouble> {
        let mut command = command(path, arguments.iter().copied(), Some(folder), is_removed_for_codex);
        command.env("CODEX_HOME", self.home());
        let mut program = Program::start(command)
            .map_err(|e| Fail::new("Codex couldn't start. Update the Codex app, then try again.", format!("{}: {e}", path.display())))?;
        let stopped = |stopped| match stopped {
            Stopped::Cancelled => Fail::Cancelled,
            Stopped::TooLate => Fail::new(
                "Codex took too long, so Fuse stopped it. Try again in a few minutes.",
                format!("No picture within {:?}", self.options.timeout),
            ),
        };
        // When it quits before reading, its exit code and output say why.
        let _ = program.write(input.into(), until, cancel).map_err(stopped)?;
        program.close_input();
        program.run(until, None, cancel, on).map_err(|ended| match ended {
            Ended::Stopped(why) => stopped(why).into(),
            Ended::Early(unreadable) => Trouble::Unreadable(unreadable),
        })
    }

    /// Reads one line of what Codex tells. Gives the name of the folder with its pictures when it says so.
    fn read(&self, line: &str, said: &mut Said) -> Result<Option<String>, String> {
        let e = json::parse(line)?;
        let text = |json: &Json, name: &str| -> Result<Option<String>, String> {
            let value = json.field(name)?;
            if value.is_null() { Ok(None) } else { value.text().map(|t| Some(t.into())).ok_or_else(|| format!("\"{name}\" is not text.")) }
        };
        match text(&e, "type")?.as_deref() {
            // Codex saves every picture itself, in a folder named after the conversation.
            Some("thread.started") => return Ok(text(&e, "thread_id")?.and_then(|id| conversation_id(&id))),
            Some("turn.completed") => {
                if let Some(usage) = e.get("usage") {
                    (self.report)(format!("Codex picture: {}", usage.raw(line)));
                }
            }
            Some("turn.failed") => said.failure = text(e.field("error")?, "message")?,
            Some("item.completed") => {
                let item = e.field("item")?;
                if text(item, "type")?.as_deref() == Some("agent_message") {
                    said.reply = text(item, "text")?;
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn picture(&self, request: &ImageRequest, path: &Path, cancel: &Cancel) -> Result<GeneratedImage, Trouble> {
        let until = Instant::now() + self.options.timeout;
        let could_not_save = |e: io::Error| {
            Fail::new("Fuse couldn't save what Codex needs. Check that your drive has free space, then try again.", e.to_string())
        };
        let folder = Folder(env::temp_dir().join(format!("fuse-image-{}", win::random_hex::<8>())));
        fs::create_dir(&folder.0).map_err(could_not_save)?;
        self.check_sign_in(path, &folder.0, until, cancel)?;

        let mut references = vec![];
        for (i, image) in request.references.iter().enumerate() {
            let file = folder.0.join(format!("reference{}.{}", i + 1, format(image)?));
            fs::write(&file, image).map_err(could_not_save)?;
            references.push(file.to_string_lossy().into_owned());
        }

        let at = folder.0.to_string_lossy();
        #[rustfmt::skip]
        let mut arguments = vec![
            "exec", "-m", &self.options.model, "-c", "model_reasoning_effort=low", "--json", "--ephemeral", "--skip-git-repo-check",
            "-C", &at, "-s", "read-only",
            // Without the user's settings, skills and project notes a request is about a tenth of the size.
            "--ignore-user-config", "--ignore-rules", "-c", "skills.include_instructions=false", "-c", "project_doc_max_bytes=0",
            "-c", "web_search=disabled",
        ];
        arguments.extend(UNUSED.iter().flat_map(|name| ["--disable", *name]));
        arguments.extend(references.iter().flat_map(|file| ["-i", file.as_str()]));
        // The request comes on standard input, which has no length limit.
        arguments.push("-");

        let mut said = Said::default();
        // The caller has the picture once this returns, and they are about 2 MB each.
        let mut pictures: Option<Folder> = None;
        let instructions = instructions(request, &references);
        let code = self.run(path, &folder.0, &arguments, &instructions, until, cancel, &mut |event| {
            if let Event::Line(line) = event
                && let Some(id) = self.read(&line, &mut said)?
            {
                pictures = Some(Folder(self.home().join("generated_images").join(id)));
            }
            Ok(())
        })?;

        let files = pictures.iter().flat_map(|folder| fs::read_dir(&folder.0)).flatten().flatten().map(|file| file.path());
        let files = files.filter(|file| file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("png")));
        let newest = files.max_by_key(|file| fs::metadata(file).and_then(|file| file.modified()).ok());
        let newest = newest.ok_or_else(|| failure(&said, code))?;
        let png = fs::read(newest)
            .map_err(|e| Fail::new("Fuse couldn't open the picture Codex made. Try again.", format!("The picture: {e}")))?;
        Ok(GeneratedImage { png: png.into(), cost_usd: None })
    }
}

impl ImageGenerator for CodexImageGenerator {
    /// Codex is installed. Whether it is signed in is checked when a picture is asked for.
    fn is_configured(&self) -> bool {
        self.find().is_some()
    }

    fn generate(&self, request: &ImageRequest, cancel: &Cancel) -> Outcome<GeneratedImage> {
        cancel.check()?;
        if request.mask.is_some() {
            return Err(Fail::new(
                "Codex can't edit only part of a picture. Describe the change in words, then try again.",
                "Codex's image tool takes no mask",
            ));
        }
        if request.references.len() > MAX_REFERENCES {
            return Err(Fail::new(
                format!("A picture can use at most {MAX_REFERENCES} references. Remove some, then try again."),
                format!("{} references", request.references.len()),
            ));
        }
        let path = self.find().ok_or_else(|| {
            Fail::new(
                "Codex isn't installed. Install the Codex app, sign in with ChatGPT, then try again.",
                "codex.exe was not found in %LOCALAPPDATA%\\OpenAI\\Codex\\bin or PATH",
            )
        })?;
        self.picture(request, &path, cancel).map_err(|trouble| match trouble {
            Trouble::Fail(fail) => fail,
            Trouble::Unreadable(detail) => {
                Fail::new("Codex sent back something Fuse can't read. Update Codex and Fuse, then try again.", detail)
            }
        })
    }
}

/// The id of a conversation as it names a folder. Anything else could name a folder of the user's, which would then be removed.
fn conversation_id(text: &str) -> Option<String> {
    let id = text.trim();
    let is_id = id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() });
    is_id.then(|| id.to_ascii_lowercase())
}

fn instructions(request: &ImageRequest, references: &[String]) -> String {
    let shape = if request.portrait { "portrait, 2:3 (1024x1536)" } else { "landscape, 3:2 (1536x1024)" };
    let files = if references.is_empty() {
        String::new()
    } else {
        format!("Pass these files to the tool as referenced_image_paths, in this order:\n{}", references.join("\n"))
    };
    format!(
        "Call the built-in image_gen tool exactly once to make the picture described below, then reply \"done\". Use no other tool.\n\
         The picture must be {shape}; say so in the prompt you give the tool.\n\
         {files}\n\
         If no picture can be made, do not try again: reply with the reason in one short English sentence.\n\
         \n\
         Description:\n\
         {}",
        request.prompt
    )
}

fn signed_out(detail: String) -> Fail {
    Fail::new("Codex isn't signed in. Open the Codex app, sign in with ChatGPT, then try again.", detail)
}

fn failure(said: &Said, code: i32) -> Fail {
    let (failure, reply) = (said.failure.as_deref(), said.reply.as_deref().unwrap_or_default());
    let detail = format!("exit {code}; error: {}; reply: {} characters", failure.unwrap_or("none"), length(reply));
    let all = lower(&format!("{} {reply}", failure.unwrap_or_default()));
    let says = |words: &[&str]| words.iter().any(|word| all.contains(&lower(word)));
    if says(&["401 Unauthorized", "log in again", "sign in again"]) {
        return signed_out(detail);
    }
    let answered = format!("Codex didn't make the picture. It answered: {}", reply.trim());
    let message = if says(&["usage limit", "rate limit", "usage_limit", "rate_limit", "429 Too Many", "quota"]) {
        "The ChatGPT account has no Codex usage left right now. Wait until it resets, then try again."
    } else if says(&["is not supported when using Codex", "requires a newer version"]) {
        "Codex on this PC can't use the picture model. Update the Codex app, then try again."
    } else if failure.is_none() && !reply.is_empty() && length(reply) <= 300 {
        &answered
    } else if says(&["error sending request", "stream disconnected", "workspace routing discovery failed"]) {
        "Codex couldn't connect. Check your connection, then try again."
    } else {
        "Codex didn't make the picture. Change the description, then try again."
    };
    Fail::new(message, detail)
}

/// The file ending of a picture, by its first bytes.
fn format(image: &[u8]) -> Outcome<&'static str> {
    match image {
        [0x89, 0x50, ..] => Ok("png"),
        [0xFF, 0xD8, ..] => Ok("jpeg"),
        [0x52, 0x49, 0x46, 0x46, ..] => Ok("webp"),
        _ => Err(Fail::new(
            "Fuse can only show Codex PNG, JPG or WEBP pictures. Use another one, then try again.",
            "References must be PNG, JPEG or WebP.",
        )),
    }
}

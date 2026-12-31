//! One long-lived Claude Code process speaking JSON lines both ways, and the turns taken with it. The approach comes from buddy's
//! ClaudeBridge (MIT, yxshv/buddy).

use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{fs, io};

use fuse_contracts::{Cancel, Fail, Outcome, Sink};
use serde_json::{Value, json};

use crate::json::{self, Json};
use crate::options::BrainOptions;
use crate::process::{Event, Program, Stopped, command};
use crate::programs::{find, is_removed};
use crate::text::add_line;
use crate::turns::{Turn, Turns};
use crate::win;

/// Why a turn did not end well.
#[derive(Debug)]
pub enum Trouble {
    /// Called off, or something with its own words for the user.
    Fail(Fail),
    /// Nothing arrived in time.
    Silent(String),
    /// The process ended, or said something that is not its protocol.
    Broken(String),
}

impl From<Fail> for Trouble {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}

impl From<String> for Trouble {
    fn from(detail: String) -> Self {
        Self::Broken(detail)
    }
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Self {
        Self::Broken(e.to_string())
    }
}

/// The last part of what the process wrote to its error output, for the log.
const MAX_ERRORS: usize = 2000;

pub struct ClaudeProcess {
    program: Program,
    errors: Arc<Mutex<String>>,
}

impl ClaudeProcess {
    /// `tools` are the built-in tools the model may ask for, separated by spaces; empty for none.
    fn start(options: &BrainOptions, system_prompt: &str, tools: &str) -> Outcome<Self> {
        let path = options.claude_path.clone().or_else(|| find(None, true)).ok_or_else(|| {
            Fail::new(
                "Claude Code isn't installed. Install it, sign in, then try again.",
                "claude.exe was not found in ~/.local/bin or PATH",
            )
        })?;
        let could_not =
            |e: io::Error| Fail::new("Claude Code couldn't start. Reinstall it, then try again.", format!("{}: {e}", path.display()));
        fs::create_dir_all(&options.working_directory).map_err(could_not)?;
        #[rustfmt::skip]
        let arguments = [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
            "--model", &options.model, "--effort", &options.effort, "--no-session-persistence",
            // No settings, plugins, hooks, skills or MCP servers of the user's: they can cost 70 thousand tokens and seconds of startup.
            "--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands",
            // Every tool use is put to Fuse first: a web search query is text that leaves this PC.
            "--tools", tools, "--permission-mode", "default", "--permission-prompt-tool", "stdio",
            "--system-prompt", system_prompt,
        ];
        let program = Program::start(command(&path, arguments, Some(&options.working_directory), is_removed)).map_err(could_not)?;
        Ok(Self { program, errors: Arc::default() })
    }

    fn keep_error(&self, line: &str) {
        let mut errors = self.errors.lock().unwrap();
        add_line(&mut errors, line);
        let extra = errors.len().saturating_sub(MAX_ERRORS);
        let start = (extra..=errors.len()).find(|at| errors.is_char_boundary(*at)).unwrap_or(0);
        errors.drain(..start);
    }

    pub fn send(&mut self, message: &Value, timeout: Duration, cancel: &Cancel) -> Result<(), Trouble> {
        match self.program.write(format!("{message}\n").into_bytes(), Instant::now() + timeout, cancel) {
            Ok(written) => Ok(written?),
            Err(Stopped::Cancelled) => Err(Fail::Cancelled.into()),
            Err(Stopped::TooLate) => Err(Trouble::Silent("Claude Code did not take the message in time.".into())),
        }
    }

    /// The next message of the answer. Claude Code's notes about itself ("system"), such as each retry without a network, are passed
    /// over and do not extend the wait: otherwise a PC that is offline would wait for as long as Claude Code keeps trying.
    fn read(&mut self, timeout: Duration, cancel: &Cancel) -> Result<Json, Trouble> {
        let until = Instant::now() + timeout;
        loop {
            match self.program.next(until, cancel) {
                Ok(Event::Line(line)) => {
                    let message = json::parse(&line)?;
                    if message.text_of("type") != Some("system") {
                        return Ok(message);
                    }
                }
                Ok(Event::Error(line)) => self.keep_error(&line),
                Ok(Event::OutputEnded) => return Err(Trouble::Broken("Claude Code closed its output.".into())),
                Ok(Event::ErrorsEnded | Event::Wake) => {}
                Err(Stopped::Cancelled) => return Err(Fail::Cancelled.into()),
                Err(Stopped::TooLate) => {
                    return Err(Trouble::Silent(format!(
                        "Claude Code sent no part of an answer for {:.0} seconds.",
                        timeout.as_secs_f64()
                    )));
                }
            }
        }
    }

    /// Ends the process and gives the last of what it wrote to its error output.
    fn close(mut self, kill: bool) -> String {
        if !kill {
            // Closing its input is how Claude Code is told to exit; it needs about a second.
            self.program.close_input();
            let until = Instant::now() + Duration::from_secs(3);
            while !self.program.has_exited() {
                match self.program.next(until, &Cancel::new()) {
                    // Both pipes close when it exits, a moment before Windows says that it has.
                    Ok(Event::OutputEnded) => thread::sleep(Duration::from_millis(10)),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
        self.program.end();
        let rest: Vec<_> = self.program.waiting().collect();
        for event in rest {
            if let Event::Error(line) = event {
                self.keep_error(&line);
            }
        }
        self.errors.lock().unwrap().trim().to_owned()
    }
}

/// What happens while Claude answers, for the one who asked.
pub enum Heard<'a> {
    Text(&'a str),
    /// Text starts again, after a web search.
    NewText,
    /// Claude wants to use a tool, and waits for the answer to this message.
    Asked {
        id: Option<&'a str>,
        asked: &'a Json,
    },
}

/// The words of a kind of question for what can end every one of them.
#[derive(Clone, Copy)]
pub struct Words {
    pub refused: &'static str,
    pub too_long: &'static str,
    pub stopped: &'static str,
}

/// The process and what belongs to it. Lives in the memory of [`Turns`], so only one question at a time touches it.
#[derive(Default)]
pub struct Conversation {
    process: Option<ClaudeProcess>,
    pub context_tokens: i64,
    /// Whether an answer is still being written.
    pub is_answering: bool,
    /// Whether the running process has been told what was said before it. An objection does not tell it.
    pub is_recapped: bool,
    /// The clock that closes a process nobody asks anything.
    idle: Option<(Cancel, JoinHandle<()>)>,
}

impl Conversation {
    pub fn is_open(&mut self) -> bool {
        self.process.as_mut().is_some_and(|p| !p.program.has_exited())
    }

    pub fn open(&mut self, options: &BrainOptions, system_prompt: &str, tools: &str) -> Outcome<()> {
        self.close(false);
        self.process = Some(ClaudeProcess::start(options, system_prompt, tools)?);
        Ok(())
    }

    /// Ends the process, if there is one, and gives the last of its error output.
    pub fn close(&mut self, kill: bool) -> String {
        self.context_tokens = 0;
        self.is_answering = false;
        self.is_recapped = false;
        self.process.take().map(|process| process.close(kill)).unwrap_or_default()
    }

    pub fn send(&mut self, message: &Value, timeout: Duration, cancel: &Cancel) -> Result<(), Trouble> {
        self.process.as_mut().ok_or_else(|| Trouble::Broken("No process.".into()))?.send(message, timeout, cancel)
    }

    /// Sends what the user says and hears the answer to its end.
    pub fn ask(
        &mut self,
        content: Vec<Value>,
        options: &BrainOptions,
        words: Words,
        cancel: &Cancel,
        on: &mut dyn FnMut(&mut Self, Heard) -> Result<(), Trouble>,
    ) -> Result<(), Trouble> {
        let silence = options.silence_timeout;
        self.is_answering = true;
        self.send(&json!({ "type": "user", "message": { "role": "user", "content": content } }), silence, cancel)?;
        let (mut error, mut stop) = (None, None);
        let mut has_text = false;
        loop {
            let message = self.process.as_mut().ok_or_else(|| Trouble::Broken("No process.".into()))?.read(silence, cancel)?;
            match message.text_of("type") {
                Some("stream_event") => {
                    let event = message.field("event")?;
                    match event.text_of("type") {
                        Some("message_start") => {
                            let usage = event.field("message")?.field("usage")?;
                            self.context_tokens = 0;
                            for part in ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"] {
                                self.context_tokens += i64::from(usage.get(part).and_then(Json::whole_number).unwrap_or(0));
                            }
                        }
                        Some("content_block_start") if has_text && event.field("content_block")?.text_of("type") == Some("text") => {
                            on(self, Heard::NewText)?;
                        }
                        Some("content_block_delta") if event.field("delta")?.text_of("type") == Some("text_delta") => {
                            has_text = true;
                            on(self, Heard::Text(event.field("delta")?.text_of("text").unwrap_or_default()))?;
                        }
                        Some("message_delta") => {
                            if let Some(reason) = event.field("delta")?.text_of("stop_reason") {
                                stop = Some(reason.to_owned());
                            }
                        }
                        _ => {}
                    }
                }
                Some("control_request") => {
                    let asked = message.field("request")?;
                    if asked.text_of("subtype") == Some("can_use_tool") {
                        on(self, Heard::Asked { id: message.text_of("request_id"), asked })?;
                    }
                }
                Some("assistant") => {
                    if let Some(code) = message.text_of("error") {
                        error = Some(code.to_owned());
                    }
                }
                Some("result") => {
                    self.is_answering = false;
                    match stop.as_deref() {
                        Some("refusal") => return Err(Fail::new(words.refused, "stop_reason refusal").into()),
                        Some("max_tokens") => return Err(Fail::new(words.too_long, "stop_reason max_tokens").into()),
                        _ => {}
                    }
                    let is_error = message.field("is_error")?.bool().ok_or_else(|| "is_error is not true or false.".to_owned())?;
                    if is_error {
                        return Err(failure(error.as_deref(), message.text_of("api_error"), message.text_of("result")).into());
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    /// Answers a tool use: allowed with this input, or refused with what Claude is told.
    pub fn answer_tool(&mut self, id: Option<&str>, answer: Value, timeout: Duration, cancel: &Cancel) -> Result<(), Trouble> {
        let response = json!({ "subtype": "success", "request_id": id, "response": answer });
        self.send(&json!({ "type": "control_response", "response": response }), timeout, cancel)
    }

    /// Whatever went wrong, the next question gets a clean process. This is also how a new sign-in is picked up.
    pub fn end_badly(&mut self, trouble: Trouble, words: Words) -> Fail {
        let errors = self.close(true);
        let (message, detail) = match trouble {
            Trouble::Fail(fail) => return fail,
            Trouble::Silent(detail) => ("Claude isn't responding. Check your connection, then try again.", detail),
            Trouble::Broken(detail) => (words.stopped, detail),
        };
        Fail::new(message, format!("{detail}\n{errors}").trim())
    }

    /// Stops the running answer but keeps the conversation; a process that does not stop is killed.
    pub fn interrupt(&mut self, timeout: Duration) {
        if self.stops(timeout).is_err() {
            self.close(true);
        }
        self.is_answering = false;
    }

    fn stops(&mut self, timeout: Duration) -> Result<(), Trouble> {
        let until = Instant::now() + timeout;
        let nobody = Cancel::new();
        let message = json!({ "type": "control_request", "request_id": win::random_hex::<16>(), "request": { "subtype": "interrupt" } });
        self.send(&message, timeout, &nobody)?;
        let process = self.process.as_mut().ok_or_else(|| Trouble::Broken("No process.".into()))?;
        while process.read(until.saturating_duration_since(Instant::now()), &nobody)?.text_of("type") != Some("result") {}
        Ok(())
    }

    /// Stops the clock that would close the process. Its thread never waits for the turn, so this never waits long.
    pub fn stay_open(&mut self) {
        if let Some((clock, thread)) = self.idle.take() {
            clock.cancel();
            let _ = thread.join();
        }
    }
}

impl Drop for Conversation {
    fn drop(&mut self) {
        self.stay_open();
        self.close(false);
    }
}

/// Something that holds a conversation in the memory of its turns.
pub trait Talks: Send + 'static {
    fn conversation(&mut self) -> &mut Conversation;
}

impl Talks for Conversation {
    fn conversation(&mut self) -> &mut Conversation {
        self
    }
}

/// Ends a turn. The process is closed after this long without another, to free its memory.
pub fn end_turn<T: Talks>(turns: &Turns<T>, mut turn: Turn<T>, idle: Duration) {
    let talk = turn.conversation();
    talk.stay_open();
    if talk.process.is_some() {
        let (clock, turns) = (Cancel::new(), turns.clone());
        let mine = clock.clone();
        let thread = thread::Builder::new().name("fuse-brain idle".into()).spawn(move || {
            if mine.sleep(idle).is_ok()
                // When a question is running, its end starts the clock again.
                && let Some(mut turn) = turns.try_take()
            {
                turn.conversation().close(false);
            }
        });
        match thread {
            Ok(thread) => talk.idle = Some((clock, thread)),
            // Without a clock it would stay open for good.
            Err(_) => drop(talk.close(false)),
        }
    }
}

/// Waits for the last turn and ends its process and clock.
pub fn end_all<T: Talks>(turns: &Turns<T>) {
    if let Ok(mut turn) = turns.take(&Cancel::new()) {
        turn.conversation().stay_open();
        turn.conversation().close(false);
    }
}

pub fn failure(error: Option<&str>, api_error: Option<&str>, result: Option<&str>) -> Fail {
    let message = match (error, api_error) {
        (Some("authentication_failed" | "oauth_org_not_allowed"), _) => {
            "Claude Code isn't signed in. Open Terminal, run claude, sign in, then try again."
        }
        (Some("rate_limit" | "billing_error"), _) => "You've reached your Claude usage limit. Wait for it to reset, then try again.",
        (_, Some("connection_failed")) => "Couldn't reach Claude. Check your connection, then try again.",
        (Some("model_not_found"), _) => "This Claude account can't use the model Fuse needs. Update Claude Code or switch accounts.",
        (Some("overloaded" | "server_error"), _) => "Claude is overloaded or having trouble. Try again in a few minutes.",
        _ => "Claude reported an error and couldn't answer. Try again.",
    };
    Fail::new(message, format!("{}/{}: {}", error.unwrap_or_default(), api_error.unwrap_or_default(), result.unwrap_or_default()))
}

/// One Claude Code conversation without any tools, answering in plain text as it is written. Nothing in a picture can make it search
/// or read anything. One question at a time; failures are fit for the user.
pub struct PlainClaude {
    pub options: BrainOptions,
    pub system_prompt: &'static str,
    /// Past this the next question starts a new conversation.
    pub context_token_limit: i64,
    pub words: Words,
    /// What Claude is told, and the log, when it asks for a tool it was never offered.
    pub no_tools: (&'static str, &'static str),
    pub report: Sink<String>,
    turns: Turns<Conversation>,
}

pub const STOPPED: &str = "Claude Code stopped unexpectedly. Try again.";
pub const DECLINED: &str = "Claude declined this request. Say it differently, then try again.";

impl PlainClaude {
    pub fn new(
        options: BrainOptions,
        system_prompt: &'static str,
        context_token_limit: i64,
        too_long: &'static str,
        report: Sink<String>,
    ) -> Self {
        Self {
            options,
            system_prompt,
            context_token_limit,
            words: Words { refused: DECLINED, too_long, stopped: STOPPED },
            no_tools: ("No tools are available. Answer in text.", "A tool was refused: this conversation has none."),
            report,
            turns: Turns::new(Conversation::default()),
        }
    }

    /// `fresh` starts a new conversation. `content` builds the message; it is told whether the conversation is new, so what was sent
    /// once can be sent again. A part that `on` refuses ends the answer.
    pub fn ask(
        &self,
        fresh: bool,
        content: impl FnOnce(bool) -> Outcome<Vec<Value>>,
        cancel: &Cancel,
        on: &mut dyn FnMut(&str) -> Outcome<()>,
    ) -> Outcome<()> {
        let mut turn = self.turns.take(cancel)?;
        turn.stay_open();
        let answered = self.answer(&mut turn, fresh, content, cancel, on);
        // An answer left half-way, by a stop or a failure, would run into the next one.
        let answered = answered.map_err(|trouble| turn.end_badly(trouble, self.words));
        end_turn(&self.turns, turn, self.options.idle_timeout);
        answered
    }

    fn answer(
        &self,
        talk: &mut Conversation,
        fresh: bool,
        content: impl FnOnce(bool) -> Outcome<Vec<Value>>,
        cancel: &Cancel,
        on: &mut dyn FnMut(&str) -> Outcome<()>,
    ) -> Result<(), Trouble> {
        let is_new = fresh || !talk.is_open() || talk.context_tokens > self.context_token_limit;
        if is_new {
            talk.open(&self.options, self.system_prompt, "")?;
        }
        talk.ask(content(is_new)?, &self.options, self.words, cancel, &mut |talk, heard| match heard {
            Heard::Text("") | Heard::NewText => Ok(()),
            Heard::Text(text) => Ok(on(text)?),
            Heard::Asked { id, .. } => {
                // It has no tools, so this should never come; if it does, nothing is allowed.
                let (told, logged) = self.no_tools;
                (self.report)(logged.into());
                talk.answer_tool(id, json!({ "behavior": "deny", "message": told }), self.options.silence_timeout, cancel)
            }
        })
    }

    /// The whole answer in one piece.
    pub fn ask_whole(&self, fresh: bool, content: Vec<Value>, cancel: &Cancel) -> Outcome<String> {
        let mut reply = String::new();
        self.ask(fresh, |_| Ok(content), cancel, &mut |part| {
            reply.push_str(part);
            Ok(())
        })?;
        Ok(reply)
    }
}

impl PlainClaude {
    /// Waits for the last question and ends the process.
    pub fn close(&self) {
        end_all(&self.turns);
    }
}

impl Drop for PlainClaude {
    fn drop(&mut self) {
        self.close();
    }
}

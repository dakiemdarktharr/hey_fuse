//! A program Fuse started, with its input, output and errors. Everything it writes is read as it comes, so a full pipe can never
//! stall it, and none of its threads is left behind when it is dropped.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{env, io};

use fuse_contracts::Cancel;

use crate::win;

const NO_WINDOW: u32 = 0x0800_0000;

/// What a program did, in the order it was seen.
#[derive(Debug)]
pub enum Event {
    /// A line of its output, never empty.
    Line(String),
    /// A line of its error output, never empty.
    Error(String),
    /// It closed its output.
    OutputEnded,
    /// It closed its error output.
    ErrorsEnded,
    /// Nothing: somebody only has to look whether the work was called off.
    Wake,
}

/// Why nothing more came.
#[derive(Debug, PartialEq)]
pub enum Stopped {
    Cancelled,
    TooLate,
}

/// A thread that reads or writes a pipe, and the pipe, so that it can be told to stop.
struct Worker {
    thread: JoinHandle<()>,
    pipe: OwnedHandle,
}

impl Worker {
    fn start(name: &str, pipe: OwnedHandle, work: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        Ok(Self { thread: thread::Builder::new().name(format!("fuse-brain {name}")).spawn(work)?, pipe })
    }

    /// Gives it this long to finish by itself.
    fn finish(self, time: Duration) {
        if !win::wait(self.thread.as_handle(), time) {
            // It may be between two reads just now, so it is told until it hears it.
            loop {
                win::stop_io(&self.pipe);
                if win::wait(self.thread.as_handle(), Duration::from_millis(5)) {
                    break;
                }
            }
        }
        let _ = self.thread.join();
    }
}

pub struct Program {
    child: Child,
    input: Option<ChildStdin>,
    readers: Vec<Worker>,
    events: Receiver<Event>,
    wake: Sender<Event>,
}

/// Leaves these variables of Fuse's own environment out of the program's.
fn without(command: &mut Command, names: impl Iterator<Item = OsString>, is_removed: fn(&str) -> bool) {
    for name in names {
        if name.to_str().is_some_and(is_removed) {
            command.env_remove(name);
        }
    }
}

/// Reads lines until the end. Bytes that are not UTF-8 become the replacement character.
fn read_lines(from: impl Read, mut each: impl FnMut(String)) {
    let mut from = BufReader::new(from);
    let mut is_first = true;
    let mut bytes = vec![];
    loop {
        bytes.clear();
        if !matches!(from.read_until(b'\n', &mut bytes), Ok(1..)) {
            return;
        }
        let text = String::from_utf8_lossy(&bytes);
        let text = if is_first { text.trim_start_matches('\u{feff}') } else { &text };
        is_first = false;
        text.split(['\n', '\r']).filter(|line| !line.is_empty()).for_each(|line| each(line.into()));
    }
}

impl Program {
    /// Starts it hidden, with all three pipes. The arguments go to the program itself, never through a shell.
    pub fn start(mut command: Command) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW);
        let mut child = command.spawn()?;
        let (send, events) = channel();
        let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        // From here on, dropping this ends the program, whatever fails below.
        let mut program = Self { child, input, readers: vec![], events, wake: send.clone() };
        if let Some(output) = output {
            let send = send.clone();
            program.readers.push(Worker::start("output", output.as_handle().try_clone_to_owned()?, move || {
                read_lines(output, |line| drop(send.send(Event::Line(line))));
                let _ = send.send(Event::OutputEnded);
            })?);
        }
        if let Some(errors) = errors {
            program.readers.push(Worker::start("errors", errors.as_handle().try_clone_to_owned()?, move || {
                read_lines(errors, |line| drop(send.send(Event::Error(line))));
                let _ = send.send(Event::ErrorsEnded);
            })?);
        }
        Ok(program)
    }

    pub fn has_exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// The next thing it does.
    pub fn next(&self, until: Instant, cancel: &Cancel) -> Result<Event, Stopped> {
        let wake = self.wake.clone();
        let _wake = cancel.on_cancel(move || drop(wake.send(Event::Wake)));
        loop {
            if cancel.is_cancelled() {
                return Err(Stopped::Cancelled);
            }
            let left = until.saturating_duration_since(Instant::now());
            // Looked at here too, because events that wait are given at once.
            if left.is_zero() {
                return Err(Stopped::TooLate);
            }
            match self.events.recv_timeout(left) {
                Ok(Event::Wake) => {}
                Ok(event) => return Ok(event),
                // This end holds a sender, so it is never the last.
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Err(Stopped::TooLate),
            }
        }
    }

    /// What it wrote until now that nobody asked for yet.
    pub fn waiting(&self) -> impl Iterator<Item = Event> {
        self.events.try_iter()
    }

    /// Writes to its input. One that cannot be written whole leaves the pipe unusable, so the program is ended then.
    pub fn write(&mut self, bytes: Vec<u8>, until: Instant, cancel: &Cancel) -> Result<io::Result<()>, Stopped> {
        let Some(mut input) = self.input.take() else { return Ok(Err(io::ErrorKind::BrokenPipe.into())) };
        let (done, end) = channel();
        let called_off = done.clone();
        let written = input.as_handle().try_clone_to_owned().and_then(|pipe| {
            Worker::start("input", pipe, move || {
                let result = input.write_all(&bytes).and_then(|()| input.flush());
                let _ = done.send(Some((input, result)));
            })
        });
        let worker = match written {
            Ok(worker) => worker,
            Err(e) => return Ok(Err(e)),
        };
        let guard = cancel.on_cancel(move || drop(called_off.send(None)));
        let end = end.recv_timeout(until.saturating_duration_since(Instant::now()));
        drop(guard);
        match end {
            Ok(Some((input, result))) => {
                worker.finish(Duration::from_secs(1));
                self.input = Some(input);
                Ok(result)
            }
            stopped => {
                self.kill();
                worker.finish(Duration::ZERO);
                Err(if stopped.is_ok() { Stopped::Cancelled } else { Stopped::TooLate })
            }
        }
    }

    pub fn close_input(&mut self) {
        self.input = None;
    }

    /// Ends it and everything it started.
    pub fn kill(&mut self) {
        if !self.has_exited() {
            win::end_tree(self.child.as_handle(), self.child.id());
        }
    }

    /// Kills it and waits a moment, so that its files can be removed.
    pub fn end(&mut self) {
        self.kill();
        win::wait(self.child.as_handle(), Duration::from_secs(5));
    }

    /// Hears all it does until it has ended, and [`Event::Wake`] each time this long has passed without a word.
    /// Returns its exit code. Whatever stops this early also ends the program.
    pub fn run<E>(
        mut self,
        until: Instant,
        look: Option<Duration>,
        cancel: &Cancel,
        on: &mut dyn FnMut(Event) -> Result<(), E>,
    ) -> Result<i32, Ended<E>> {
        // At once, inside the cancelling call: when Fuse quits, this thread may not get to run any more.
        let _stop = self.child.as_handle().try_clone_to_owned().ok().map(|process| {
            let id = self.child.id();
            cancel.on_cancel(move || win::end_tree(process.as_handle(), id))
        });
        let mut open = 2;
        while open > 0 {
            let next_look = look.map_or(until, |look| until.min(Instant::now() + look));
            match self.next(next_look, cancel) {
                Ok(Event::OutputEnded | Event::ErrorsEnded) => open -= 1,
                Ok(event) => on(event).map_err(Ended::Early)?,
                Err(Stopped::TooLate) if Instant::now() < until => {
                    on(Event::Wake).map_err(Ended::Early)?;
                    // Another program that it started, such as a browser, can hold the pipes open for hours.
                    if self.has_exited() {
                        self.waiting()
                            .filter(|event| matches!(event, Event::Line(_) | Event::Error(_)))
                            .try_for_each(&mut *on)
                            .map_err(Ended::Early)?;
                        break;
                    }
                }
                Err(stopped) => return Err(Ended::Stopped(stopped)),
            }
        }
        // It closed both, so its end is near; but it may take its time.
        while !win::wait(self.child.as_handle(), Duration::from_millis(20)) {
            if cancel.is_cancelled() {
                return Err(Ended::Stopped(Stopped::Cancelled));
            }
            if Instant::now() >= until {
                return Err(Ended::Stopped(Stopped::TooLate));
            }
        }
        // It may have been ended just now, and then its exit code says nothing.
        if cancel.is_cancelled() {
            return Err(Ended::Stopped(Stopped::Cancelled));
        }
        Ok(self.child.wait().ok().and_then(|status| status.code()).unwrap_or(-1))
    }
}

/// Why [`Program::run`] did not reach the end.
#[derive(Debug)]
pub enum Ended<E> {
    Stopped(Stopped),
    /// Whoever listened had heard enough.
    Early(E),
}

impl Drop for Program {
    fn drop(&mut self) {
        self.close_input();
        self.end();
        for reader in self.readers.drain(..) {
            // A program started by this one, and not ended with it, may still hold the pipe.
            reader.finish(Duration::from_secs(1));
        }
    }
}

/// A command with its arguments and folder, and without the variables given.
pub fn command<'a>(
    program: &Path,
    arguments: impl IntoIterator<Item = &'a str>,
    folder: Option<&Path>,
    is_removed: fn(&str) -> bool,
) -> Command {
    let mut command = Command::new(program);
    command.args(arguments);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    without(&mut command, env::vars_os().map(|(name, _)| name), is_removed);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(line: &str) -> Program {
        let mut command = Command::new(win::system_folder().join("cmd.exe"));
        command.raw_arg(format!("/d /c {line}"));
        Program::start(command).unwrap()
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(30)
    }

    #[test]
    fn both_outputs_are_read_to_the_end_and_the_exit_code_kept() {
        let (mut out, mut errors) = (vec![], vec![]);
        // Far more than a pipe holds.
        let code = cmd("(for /l %i in (1,1,3000) do @(echo out %i& echo error %i 1>&2)) & exit 7").run(
            soon(),
            None,
            &Cancel::new(),
            &mut |event| {
                match event {
                    Event::Line(line) => out.push(line),
                    Event::Error(line) => errors.push(line),
                    other => panic!("{other:?}"),
                }
                Ok::<(), ()>(())
            },
        );
        assert_eq!(code.unwrap(), 7);
        assert_eq!((out.len(), out[2999].as_str(), errors.len()), (3000, "out 3000", 3000));
    }

    #[test]
    fn a_program_that_does_not_read_cannot_hold_a_writer_up() {
        let mut program = cmd("ping -n 60 127.0.0.1 >nul");
        let started = Instant::now();
        let written = program.write(vec![b'x'; 10_000_000], started + Duration::from_millis(300), &Cancel::new());
        assert!(matches!(written, Err(Stopped::TooLate)));
        assert!(program.has_exited() || win::wait(program.child.as_handle(), Duration::from_secs(5)));

        let mut program = cmd("ping -n 60 127.0.0.1 >nul");
        let cancel = Cancel::new();
        let other = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            other.cancel();
        });
        assert!(matches!(program.write(vec![b'x'; 10_000_000], soon(), &cancel), Err(Stopped::Cancelled)));
        canceller.join().unwrap();
        drop(program);
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn dropping_it_ends_what_it_started_too() {
        let mut program = cmd("ping -n 60 127.0.0.1");
        // Its first line comes from the child's child.
        assert!(matches!(program.next(soon(), &Cancel::new()), Ok(Event::Line(_))));
        program.close_input();
        let started = Instant::now();
        // The reader ends at once only when ping, which holds the pipe, is gone.
        program.end();
        while !matches!(program.next(soon(), &Cancel::new()).unwrap(), Event::OutputEnded) {}
        drop(program);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_program_that_ended_is_not_waited_for_when_another_holds_its_pipes() {
        let started = Instant::now();
        let code = cmd("start /b ping -n 5 127.0.0.1 & exit 3")
            .run(soon(), Some(Duration::from_millis(100)), &Cancel::new(), &mut |_| Ok::<(), ()>(()));
        assert_eq!(code.unwrap(), 3);
        assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    }

    #[test]
    fn a_program_called_off_has_ended_when_the_call_returns() {
        let program = cmd("ping -n 60 127.0.0.1");
        let process = program.child.as_handle().try_clone_to_owned().unwrap();
        let cancel = Cancel::new();
        let token = cancel.clone();
        let (heard, begun) = channel();
        let running = thread::spawn(move || {
            program.run(soon(), None, &token, &mut |_| {
                let _ = heard.send(());
                Ok::<(), ()>(())
            })
        });
        begun.recv().unwrap();
        cancel.cancel();
        // Fuse may be gone a moment later, and with it the thread that ran the program.
        assert!(win::wait(process.as_handle(), Duration::ZERO));
        assert!(matches!(running.join().unwrap(), Err(Ended::Stopped(Stopped::Cancelled))));
    }

    #[test]
    fn variables_that_could_bill_or_redirect_are_left_out() {
        let names = [
            "ANTHROPIC_API_KEY",
            "anthropic_base_url",
            "OPENAI_API_KEY",
            "NODE_OPTIONS",
            "CODEX_API_KEY",
            "PATH",
            "CLAUDECODE",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
        ];
        let removed = |is_removed| {
            let mut command = Command::new("x");
            without(&mut command, names.iter().map(OsString::from), is_removed);
            let mut removed: Vec<_> =
                command.get_envs().map(|(name, value)| (name.to_str().unwrap().to_uppercase(), value.is_none())).collect();
            removed.sort();
            assert!(removed.iter().all(|(_, is_gone)| *is_gone));
            removed.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(
            removed(crate::programs::is_removed),
            ["ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "CLAUDECODE", "CLAUDE_CODE_USE_BEDROCK", "NODE_OPTIONS", "OPENAI_API_KEY"]
        );
        assert_eq!(removed(crate::programs::is_removed_for_codex), ["CODEX_API_KEY", "NODE_OPTIONS", "OPENAI_API_KEY"]);
    }

    #[test]
    fn what_a_program_writes_is_split_into_lines() {
        let mut lines = vec![];
        read_lines(&b"\xEF\xBB\xBFone\r\n\r\ntwo\rthree\n\xFFend"[..], |line| lines.push(line));
        assert_eq!(lines, ["one", "two", "three", "\u{fffd}end"]);
    }
}

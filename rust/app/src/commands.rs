//! Everything Fuse does besides answering, reachable by words: the text box matches them as the user types, voice runs an exact one,
//! and the tray and panels call the same entries. One list, so a feature is never only behind a button.

use std::sync::{Arc, Mutex};

use fuse_contracts::{CommandEntry, Overlay};

use crate::log::Say;
use crate::usage::{Track, snake};
use crate::win;

type Run = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Command {
    id: &'static str,
    label: String,
    /// What the user may type or say, Vietnamese and English.
    words: Vec<&'static str>,
    run: Run,
    is_available: Arc<dyn Fn() -> bool + Send + Sync>,
    rank: Arc<dyn Fn() -> i32 + Send + Sync>,
}

impl Command {
    pub fn new(id: &'static str, label: impl Into<String>, words: &[&'static str], run: impl Fn() + Send + Sync + 'static) -> Self {
        Self { id, label: label.into(), words: words.into(), run: Arc::new(run), is_available: Arc::new(|| true), rank: Arc::new(|| 0) }
    }
    /// Offered only while this holds.
    pub fn when(mut self, is_available: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.is_available = Arc::new(is_available);
        self
    }
    /// Its place among the actions offered in an empty text box, lower first; 0 means only when typed. Asked each time the list is
    /// published.
    pub fn ranked(mut self, rank: impl Fn() -> i32 + Send + Sync + 'static) -> Self {
        self.rank = Arc::new(rank);
        self
    }
}

/// Runs something on the UI thread.
type OnUi = Box<dyn Fn(Run) + Send + Sync>;

pub struct CommandBoard {
    overlay: Arc<dyn Overlay>,
    log: Say,
    track: Track,
    /// Whether an empty box lists every command, for someone new to Fuse.
    list_all: Box<dyn Fn() -> bool + Send + Sync>,
    /// Speech is heard on a background thread, where windows, the clipboard and quitting fail.
    on_ui: OnUi,
    all: Mutex<Vec<Command>>,
}

impl CommandBoard {
    pub fn new(overlay: Arc<dyn Overlay>, log: Say, track: Track, list_all: Box<dyn Fn() -> bool + Send + Sync>, on_ui: OnUi) -> Self {
        Self { overlay, log, track, list_all, on_ui, all: Mutex::default() }
    }

    pub fn add(&self, command: Command) {
        let mut all = self.all.lock().unwrap();
        assert!(all.iter().all(|c| c.id != command.id), "command {} is already listed", command.id);
        all.push(command);
    }

    /// Asked outside the lock: what a command looks at may take its time.
    fn available(&self) -> Vec<Command> {
        let mut all = self.all.lock().unwrap().clone();
        all.retain(|command| (command.is_available)());
        all
    }

    /// Hands the overlay what can be done right now. Call before the text box opens.
    pub fn publish(&self) {
        let entry = |command: Command| CommandEntry {
            id: command.id.into(),
            words: command.words.iter().map(|word| word.to_string()).collect(),
            empty_box_rank: (command.rank)(),
            label: command.label,
        };
        self.overlay.set_commands(self.available().into_iter().map(entry).collect(), (self.list_all)());
    }

    /// Runs what the user picked in the text box. False when the command is unknown or not available now.
    pub fn run(&self, id: &str) -> bool {
        let Some(command) = self.available().into_iter().find(|command| command.id == id) else {
            (self.log)(&format!("Command {id} is not available."));
            return false;
        };
        self.count(&command, "box");
        (command.run)();
        true
    }

    /// Speech runs a command only when the whole utterance is one of its words, so a question that merely mentions one is still asked.
    pub fn run_spoken(&self, said: &str) -> bool {
        let heard = normalize(said);
        if heard.is_empty() {
            return false;
        }
        let is_said = |command: &Command| command.words.iter().any(|word| normalize(word) == heard);
        let Some(command) = self.available().into_iter().find(is_said) else { return false };
        self.count(&command, "voice");
        (self.on_ui)(command.run);
        true
    }

    fn count(&self, command: &Command, via: &str) {
        (self.track)("command", &[("id", snake(command.id).as_str().into()), ("via", via.into())]);
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<(&'static str, Vec<&'static str>)> {
        self.all.lock().unwrap().iter().map(|command| (command.id, command.words.clone())).collect()
    }
}

/// Lower case, no accents (đ becomes d), punctuation and extra spaces removed.
pub fn normalize(text: &str) -> String {
    let is_accent = |c: &char| ('\u{300}'..='\u{36F}').contains(c);
    let plain: String = win::normalize(text, true)
        .to_lowercase()
        .chars()
        .filter(|c| !is_accent(c))
        .map(|c| match c {
            'đ' => 'd',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeOverlay;
    use crate::testing::Shared;

    #[test]
    fn a_spoken_command_runs_on_the_ui_thread() {
        let (posted, runs) = (Arc::<Shared<Vec<Run>>>::default(), Arc::<Shared<u32>>::default());
        let (post, count) = (posted.clone(), runs.clone());
        let on_ui = Box::new(move |run| post.with(|p| p.push(run)));
        let overlay = Arc::<FakeOverlay>::default();
        let board = CommandBoard::new(overlay, Arc::new(|_| {}), Arc::new(|_, _| {}), Box::new(|| false), on_ui);
        board.add(Command::new("test", "Try", &["mở thử"], move || count.with(|c| *c += 1)));

        assert!(board.run_spoken("Mở thử."));
        assert!(!board.run_spoken("mở thử cái này"));
        assert_eq!(runs.with(|r| *r), 0);
        let posted = posted.with(std::mem::take);
        assert_eq!(posted.len(), 1);
        posted[0]();
        assert_eq!(runs.with(|r| *r), 1);
    }

    #[test]
    fn words_match_without_accents_case_or_marks() {
        assert_eq!(normalize("  Hoàn TÁC! "), "hoan tac");
        assert_eq!(normalize("Đổi màu"), "doi mau");
    }
}

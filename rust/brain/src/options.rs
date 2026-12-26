use std::path::PathBuf;
use std::time::Duration;

use crate::win;

#[derive(Clone, Debug)]
pub struct BrainOptions {
    /// None looks for the installed Claude Code.
    pub claude_path: Option<PathBuf>,
    /// Where the child process runs. Kept empty, so no project instructions are picked up.
    pub working_directory: PathBuf,
    pub model: String,
    pub effort: String,
    /// A turn fails when Claude sends nothing at all for this long.
    pub silence_timeout: Duration,
    /// How long a cancelled turn may take to stop before the process is killed.
    pub interrupt_timeout: Duration,
    /// The process is closed after this long without a question, to free its memory.
    pub idle_timeout: Duration,
    /// Past this, the next question starts a new conversation with a short recap; every screenshot adds about 3000 tokens.
    pub context_token_limit: i64,
}

impl Default for BrainOptions {
    fn default() -> Self {
        Self {
            claude_path: None,
            working_directory: win::roaming_app_data().join("Fuse").join("brain"),
            model: "claude-sonnet-5-5".into(),
            effort: "low".into(),
            silence_timeout: Duration::from_secs(90),
            interrupt_timeout: Duration::from_secs(3),
            idle_timeout: Duration::from_secs(10 * 60),
            context_token_limit: 150_000,
        }
    }
}

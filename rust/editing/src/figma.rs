//! Edits the open Figma page through the Fuse Bridge plugin in `plugins/figma`. The plugin window has to stay open.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use fuse_contracts::{DesignApp, Fail, Outcome};
use serde_json::{Value as Json, json};

use crate::PictureShelf;
use crate::actions::{ActionSet, Value};
use crate::bridged::{Bridge, Bridged, Connector, plain_value};
use crate::win;

mod actions;
mod code_file;
mod http;
mod link;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod player;
mod proof;
mod strict_json;

use actions::ACTIONS;
use link::FigmaLink;
pub use link::PORT;

pub type FigmaEditor = Bridged<Figma>;

pub struct Figma {
    pictures: Arc<PictureShelf>,
    code_file: PathBuf,
    /// Where the plugin finds Fuse. Tests use a free port.
    port: u16,
    started: OnceLock<Started>,
    starting: Mutex<()>,
}

struct Started {
    link: FigmaLink,
    /// As the user types it, like ABCD-EFGH-2345.
    code: String,
}

impl FigmaEditor {
    pub fn new(pictures: Arc<PictureShelf>) -> Self {
        Self::over(Figma {
            pictures,
            code_file: win::local_app_data_folder().join("Fuse").join("figma-code.txt"),
            port: PORT,
            started: OnceLock::new(),
            starting: Mutex::new(()),
        })
    }

    /// Keeps the connection code, readable only by this Windows user, so it is typed only once.
    pub fn with_code_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.connector.code_file = file.into();
        self
    }

    #[cfg(test)]
    fn with_port(mut self, port: u16) -> Self {
        self.connector.port = port;
        self
    }

    /// Starts waiting for the plugin. Call once when the app starts.
    pub fn start(&self) -> Outcome<()> {
        let figma = &self.connector;
        let _one_at_a_time = figma.starting.lock().unwrap();
        if figma.started.get().is_some() {
            return Ok(());
        }
        let code = code_file::read_or_make(&figma.code_file)?;
        let link = FigmaLink::open(&code, figma.port).map_err(|e| {
            Fail::new(
                "Fuse couldn't open its connection for Figma. Another Fuse may be running; close it and start Fuse again.",
                format!("Port {}: {e}", figma.port),
            )
        })?;
        let code = format!("{}-{}-{}", &code[..4], &code[4..8], &code[8..]);
        figma.started.get_or_init(|| Started { link, code });
        Ok(())
    }

    /// What the user types into the plugin, like ABCD-EFGH-2345. It never leaves this PC. Empty until [`Self::start`].
    pub fn connection_code(&self) -> &str {
        self.connector.started.get().map_or("", |s| &s.code)
    }
}

impl Figma {
    fn connected(&self) -> Vec<Arc<link::Session>> {
        self.started.get().map(|s| s.link.connected()).unwrap_or_default()
    }
}

impl Connector for Figma {
    const APP: DesignApp = DesignApp::FigmaWeb;

    fn actions(&self) -> &'static ActionSet {
        &ACTIONS
    }

    /// Plugin windows that proved the code and are still polling. Zero before the start.
    fn connections(&self) -> usize {
        self.connected().len()
    }

    fn the_one(&self) -> Outcome<Arc<dyn Bridge>> {
        let mut windows = self.connected();
        match (windows.pop(), windows.len()) {
            (Some(only), 0) => Ok(only),
            (None, _) => Err(Fail::new(
                "Fuse isn't connected to Figma. Open the file to change and run the Fuse Bridge plugin in Figma.",
                if self.started.get().is_some() { "No plugin is polling." } else { "FigmaEditor::start was not called." },
            )),
            (Some(_), others) => Err(Fail::new(
                "The Fuse Bridge plugin is open in several Figma files, so Fuse can't tell which to change. Keep it open in one.",
                format!("{} plugins are polling.", others + 1),
            )),
        }
    }

    fn description_note(&self) -> String {
        format!("\nPictures: {}", self.pictures.list())
    }

    /// The plugin cannot read files, so a picture's name becomes its bytes here.
    fn value(&self, name: &str, value: &Value) -> Outcome<Json> {
        let ("picture", Value::Text(picture)) = (name, value) else { return Ok(plain_value(value)) };
        let bytes = std::fs::read(self.pictures.find(picture)?).map_err(|e| {
            Fail::new(format!("Fuse couldn't read the picture \"{picture}\". Drop it into Fuse again, then try again."), e.to_string())
        })?;
        Ok(json!(BASE64_STANDARD.encode(bytes)))
    }

    fn sentence(&self, code: &str, name: &str) -> Option<String> {
        Some(match code {
            "silent" => "Figma didn't answer. Check that the Fuse Bridge plugin window is still open, then try again.".into(),
            "moved" => "Another file or page is open in Figma now, so Fuse changed nothing. Ask again on the one you have open.".into(),
            "switched" => "Another page was opened in Figma, so Fuse stopped. Earlier steps can still be undone.".into(),
            "locked" => format!("The layer \"{name}\" is locked, so Fuse left it alone. Unlock it and try again."),
            "font" => format!("Figma has no font for \"{name}\", so Fuse skipped this step. Pick another font or add it to Figma."),
            "auto_layout" => {
                format!("\"{name}\" is inside an auto layout frame, which decides its position. Ask to change the frame's spacing instead.")
            }
            "no_auto_layout" => format!("\"{name}\" isn't an auto layout frame, so it has no spacing to change."),
            "partly" => "Figma did not undo everything. Check the page and use Ctrl+Z for anything left.".into(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;

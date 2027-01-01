//! Edits the open Blender scene through the Fuse Bridge add-on in `plugins/blender`.

use std::path::PathBuf;
use std::sync::Arc;

use fuse_contracts::{DesignApp, Fail, Outcome};

use crate::actions::ActionSet;
use crate::bridged::{Bridge, Bridged, Connector};
use crate::win;

mod actions;
mod link;
#[cfg(test)]
mod live_tests;

pub use actions::ACTIONS;
pub use link::PROCESS_NAME;

pub type BlenderEditor = Bridged<Blender>;

pub struct Blender {
    folder: PathBuf,
    /// The process that must still be alive for its bridge file to count. Tests point it at themselves.
    process_name: String,
}

impl Default for BlenderEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl BlenderEditor {
    pub fn new() -> Self {
        Self::over(Blender { folder: win::local_app_data_folder().join("Fuse").join("blender"), process_name: PROCESS_NAME.into() })
    }

    /// Where the add-on says which port it uses.
    pub fn with_bridge_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.connector.folder = folder.into();
        self
    }

    #[cfg(test)]
    fn with_process_name(mut self, name: String) -> Self {
        self.connector.process_name = name;
        self
    }
}

impl Connector for Blender {
    const APP: DesignApp = DesignApp::Blender;

    fn actions(&self) -> &'static ActionSet {
        &ACTIONS
    }

    /// Running Blenders whose add-on wrote its bridge file.
    fn connections(&self) -> usize {
        link::running(&self.folder, &self.process_name).len()
    }

    fn the_one(&self) -> Outcome<Arc<dyn Bridge>> {
        let mut links = link::running(&self.folder, &self.process_name);
        match (links.pop(), links.len()) {
            (Some(only), 0) => Ok(Arc::new(only)),
            (None, _) => Err(Fail::new(
                "Fuse isn't connected to Blender. Open Blender and turn on the Fuse Bridge add-on in Preferences, under Add-ons.",
                format!("No live bridge in {}.", self.folder.display()),
            )),
            (Some(_), others) => Err(Fail::new(
                "Several Blenders are open, so Fuse can't tell which one to change. Keep one open and try again.",
                format!("{} bridges are live.", others + 1),
            )),
        }
    }

    fn sentence(&self, code: &str, name: &str) -> Option<String> {
        Some(match code {
            "silent" => "Blender didn't answer. Check that it is still running and the Fuse Bridge add-on is on, then try again.".into(),
            "moved" => "Another file or scene is open in Blender now, so Fuse changed nothing. Ask again on the one you have open.".into(),
            "switched" => {
                "Another scene was opened in Blender, so Fuse stopped. To undo the earlier steps, go back to the first scene.".into()
            }
            "taken" => format!("The file already has \"{name}\", so Fuse didn't add another. Ask again."),
            "linked" => format!("\"{name}\" comes from another file and can't be changed here. Edit the original file."),
            "shared" => format!("\"{name}\" belongs to several scenes. Make a separate copy for this scene before editing it."),
            "animated" => {
                format!("\"{name}\" is animated, so the change would be overwritten. Edit its keyframes or clear the animation first.")
            }
            "flat" => format!("\"{name}\" is flat in that direction, so it can't be resized that way."),
            "materials" => {
                format!("\"{name}\" has several materials, so Fuse can't tell which to change. Change it in Material Properties.")
            }
            "shader" => format!("\"{name}\" uses textures or its own nodes, so Fuse left it alone. Change it in the Shader Editor."),
            "mode" => "Blender isn't in Object Mode. Switch to it and try again.".into(),
            "busy" => "Blender is busy or a tool is in use. Finish that and try again.".into(),
            "undo_off" => {
                "Global Undo is off, so Fuse changed nothing because it couldn't be undone. Turn it on in Preferences, under System.".into()
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempFolder, message, own_process_name};
    use fuse_contracts::{AppEditor, Cancel};
    use serde_json::json;

    fn bridge_file(folder: &TempFolder, name: &str, pid: u32) {
        folder.write(name, json!({ "port": 1, "token": "t", "pid": pid }).to_string().as_bytes());
    }

    #[test]
    fn counts_bridges_of_live_processes_only() {
        let folder = TempFolder::new();
        let editor = BlenderEditor::new().with_bridge_folder(folder.path()).with_process_name(own_process_name());
        assert_eq!(editor.connections(), 0);
        assert!(!editor.is_connected());

        // Left behind by a Blender that crashed.
        bridge_file(&folder, "gone.json", i32::MAX as u32);
        assert_eq!(editor.connections(), 0);
        assert!(message(editor.describe(&Cancel::new())).contains("isn't connected"));

        bridge_file(&folder, "live.json", std::process::id());
        assert_eq!(editor.connections(), 1);
        assert!(editor.is_connected() && editor.is_available(&Cancel::new()));

        folder.write("half.json", b"{\"po");
        folder.write("live.txt", b"");
        assert_eq!(editor.connections(), 1);

        bridge_file(&folder, "second.json", std::process::id());
        assert!(editor.is_connected() && !editor.is_available(&Cancel::new()));
        assert!(message(editor.describe(&Cancel::new())).contains("Several Blenders"));
    }

    #[test]
    fn a_plan_that_stops_because_another_scene_was_opened_says_so() {
        let said = BlenderEditor::new().connector.sentence("switched", "").unwrap();
        assert_eq!(said, "Another scene was opened in Blender, so Fuse stopped. To undo the earlier steps, go back to the first scene.");
    }

    #[test]
    fn without_its_folder_it_is_not_connected() {
        let folder = TempFolder::new();
        assert!(!BlenderEditor::new().with_bridge_folder(folder.file("missing")).is_connected());
    }
}

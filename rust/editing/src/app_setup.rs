//! Puts Fuse's add-ons where a user can install them. The add-ons are inside this program, so nothing is downloaded.

use std::io::{self, Write};
use std::os::windows::io::AsHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use std::{fs, thread};

use fuse_contracts::{Cancel, Fail, Outcome};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::{blender, win};

const OLDEST_BLENDER: (u32, u32) = (5, 0); // same as blender_version_min
const INSTALL_TIMEOUT: Duration = Duration::from_secs(120);

type Files = &'static [(&'static str, &'static [u8])];

const FIGMA_FILES: Files = &[
    ("code.js", include_bytes!("../../../plugins/figma/code.js")),
    ("manifest.json", include_bytes!("../../../plugins/figma/manifest.json")),
    ("ui.html", include_bytes!("../../../plugins/figma/ui.html")),
];
const BLENDER_FILES: Files = &[
    ("__init__.py", include_bytes!("../../../plugins/blender/fuse_bridge/__init__.py")),
    ("actions.py", include_bytes!("../../../plugins/blender/fuse_bridge/actions.py")),
    ("blender_manifest.toml", include_bytes!("../../../plugins/blender/fuse_bridge/blender_manifest.toml")),
    ("plan.py", include_bytes!("../../../plugins/blender/fuse_bridge/plan.py")),
    ("server.py", include_bytes!("../../../plugins/blender/fuse_bridge/server.py")),
];

/// What was written for the user, and what is left for them to do.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupGuide {
    /// The file the steps talk about.
    pub file: PathBuf,
    pub steps: Vec<String>,
}

pub struct AppSetup {
    folder: PathBuf,
    /// Instead of the user's own Blender settings. Has to exist, or Blender reads the user's anyway.
    blender_settings: Option<PathBuf>,
    blender_is_open: fn() -> bool,
    find_blender: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

impl Default for AppSetup {
    fn default() -> Self {
        Self::new()
    }
}

impl AppSetup {
    pub fn new() -> Self {
        Self {
            folder: win::local_app_data_folder().join("Fuse").join("plugins"),
            blender_settings: None,
            blender_is_open: || !win::processes_named(blender::PROCESS_NAME).is_empty(),
            find_blender: Box::new(find_blender),
        }
    }

    /// Writes the Figma plugin and says how to add it. Figma reads these files each time the plugin runs,
    /// so writing them again after an update is enough.
    pub fn write_figma_plugin(&self) -> Outcome<SetupGuide> {
        let folder = self.folder.join("figma");
        let write = || {
            fs::create_dir_all(&folder)?;
            FIGMA_FILES.iter().try_for_each(|(name, bytes)| fs::write(folder.join(name), bytes))
        };
        write().map_err(|e| self.not_written(&e))?;
        let manifest = folder.join("manifest.json");
        let steps = vec![
            "Open the Figma desktop app and the design file to edit. Figma in a browser can't add this plugin.".into(),
            "Right-click the canvas, then choose Plugins > Development > Import plugin from manifest.".into(),
            format!("In the file window, paste this path and press Enter: {}", manifest.display()),
            "Right-click again and choose Plugins > Development > Fuse Bridge.".into(),
            "Type \"figma code\" in Fuse's text box to copy the Figma code, then paste it into the Fuse Bridge window. You only do this once.".into(),
            "Keep the Fuse Bridge window open while Fuse edits.".into(),
        ];
        Ok(SetupGuide { file: manifest, steps })
    }

    /// Writes the Blender add-on and says how to install it by hand, for when [`Self::install_blender_add_on`] can't.
    pub fn write_blender_add_on(&self) -> Outcome<SetupGuide> {
        let file = self.folder.join("fuse_bridge.zip");
        let write = || {
            fs::create_dir_all(&self.folder)?;
            write_zip(&file, BLENDER_FILES)
        };
        write().map_err(|e| self.not_written(&e))?;
        let steps = vec![
            "Open Blender 5.0 or newer.".into(),
            "Open Edit > Preferences > Add-ons.".into(),
            "Click the arrow at the top right and choose Install from Disk.".into(),
            format!("Paste this path and confirm: {}", file.display()),
            "Check that Fuse Bridge is ticked in the list.".into(),
        ];
        Ok(SetupGuide { file, steps })
    }

    /// Installs and turns on the add-on in the newest Blender on this PC, or updates it. Changes the user's Blender preferences,
    /// so call it only when they asked. Fails when Blender is open, missing or refuses.
    pub fn install_blender_add_on(&self, cancel: &Cancel) -> Outcome<SetupGuide> {
        let Some(blender) = (self.find_blender)() else {
            return Err(Fail::new(
                "Fuse can't find Blender 5.0 or newer on this PC. Install Blender, or add the add-on by hand.",
                "No suitable blender.exe.",
            ));
        };
        // An open Blender can write its old preferences over the new ones when it closes.
        if (self.blender_is_open)() {
            return Err(Fail::new("Blender is open. Save your file, close Blender and try again.", "blender.exe is running."));
        }

        let file = self.write_blender_add_on()?.file;
        let mut command = Command::new(blender);
        command.args(["--command", "extension", "install-file", "--repo", "user_default", "--enable"]).arg(&file);
        if let Some(settings) = &self.blender_settings {
            if !settings.is_dir() {
                return Err(not_installed(format!("{} has to exist.", settings.display())));
            }
            command.env("BLENDER_USER_RESOURCES", settings);
        }
        let output = run(command, INSTALL_TIMEOUT, cancel)?;
        if !output.status.success() {
            let said = [output.stdout, output.stderr].concat();
            let code = output.status.code().unwrap_or_default();
            return Err(not_installed(format!("Exit code {code}: {}", String::from_utf8_lossy(&said))));
        }
        Ok(SetupGuide { file, steps: vec!["Installed. Open Blender and start asking Fuse for changes.".into()] })
    }

    fn not_written(&self, error: &io::Error) -> Fail {
        let message = format!("Fuse couldn't write to {}. Check the free disk space and try again.", self.folder.display());
        Fail::new(message, error.to_string())
    }
}

fn not_installed(detail: String) -> Fail {
    Fail::new("Blender couldn't install the Fuse Bridge add-on. Follow the steps to add it by hand.", detail)
}

/// Shows the written file in Explorer.
pub fn show_in_folder(guide: &SetupGuide) -> Outcome<()> {
    let explorer = win::windows_folder().join("explorer.exe");
    // Explorer reads its own command line, with the quotes around the path only.
    let started = Command::new(explorer).raw_arg(format!("/select,\"{}\"", guide.file.display())).spawn();
    started.map(drop).map_err(|e| Fail::new(format!("Fuse couldn't open the folder of {}.", guide.file.display()), e.to_string()))
}

fn write_zip(path: &Path, files: Files) -> io::Result<()> {
    let mut zip = ZipWriter::new(fs::File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in files {
        zip.start_file(*name, options)?;
        zip.write_all(bytes)?;
    }
    zip.finish()?.sync_all()
}

/// Runs a program to its end, and ends it with everything it started when it takes too long or the caller calls it off.
fn run(mut command: Command, limit: Duration, cancel: &Cancel) -> Outcome<Output> {
    cancel.check()?;
    command.creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| not_installed(e.to_string()))?;
    let tree = win::ProcessTree::of(child.as_handle()).inspect_err(|_| _ = child.kill()).map_err(|e| not_installed(e.to_string()))?;

    /// `None` when called off.
    type End = Option<io::Result<Output>>;
    let (tell, ends) = mpsc::channel::<End>();
    let tell_cancelled = tell.clone();
    let _guard = cancel.on_cancel(move || _ = tell_cancelled.send(None));
    let waiting = thread::spawn(move || _ = tell.send(Some(child.wait_with_output())));
    let end = ends.recv_timeout(limit);
    if !matches!(end, Ok(Some(_))) {
        tree.kill();
    }
    let _ = waiting.join(); // it only passes the end on
    match end {
        Ok(Some(output)) => output.map_err(|e| not_installed(e.to_string())),
        Ok(None) => Err(Fail::Cancelled),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(not_installed("Blender did not finish in time.".into())),
    }
}

/// Looks in the usual folder and at what opens .blend files, which covers Steam and portable copies that registered themselves.
fn find_blender() -> Option<PathBuf> {
    let usual = win::program_files_folder().join("Blender Foundation");
    let mut found: Vec<PathBuf> = fs::read_dir(usual).into_iter().flatten().flatten().map(|d| d.path()).collect();
    found.extend(registered_folder());
    // The opener is often blender-launcher.exe, so only its folder counts.
    let programs = found.into_iter().map(|folder| folder.join("blender.exe")).filter(|f| f.is_file());
    newest(programs.filter_map(|f| Some((win::product_version(&f)?, f))))
}

fn registered_folder() -> Option<PathBuf> {
    let kind = win::class_registration(".blend")?;
    folder_of_opener(&win::class_registration(&format!(r"{kind}\shell\open\command"))?)
}

fn folder_of_opener(command: &str) -> Option<PathBuf> {
    Path::new(command.split('"').nth(1)?).parent().map(Into::into)
}

/// The first of the newest that is not too old.
fn newest(programs: impl Iterator<Item = ((u32, u32), PathBuf)>) -> Option<PathBuf> {
    let suitable = programs.filter(|(version, _)| *version >= OLDEST_BLENDER);
    suitable.reduce(|best, next| if next.0 > best.0 { next } else { best }).map(|(_, file)| file)
}

#[cfg(test)]
mod tests;

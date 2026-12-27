//! Checks that answer "why isn't Fuse working?".

use fuse_brain::ClaudeCodeStatus;
use fuse_contracts::DiagnosticRow;
use fuse_voice::{SPEECH_LEVEL, VoiceState, VoiceStatus};

use crate::updater::FEED_VARIABLE;

/// What is known now, without asking anyone.
pub struct Health {
    pub version: String,
    /// False when this Fuse is only ever updated by hand.
    pub has_source: bool,
    /// The downloaded version waiting to be installed.
    pub ready: Option<String>,
    /// Whether the folder that updates are to come from is on this PC. None while none is named.
    pub feed_is_here: Option<bool>,
    pub is_open_to_others: bool,
    pub are_keys_working: bool,
    pub screens: i32,
    /// None in the launch edition, which has none of it.
    pub rest: Option<Rest>,
}

pub struct Rest {
    /// None until it was asked.
    pub claude: Option<ClaudeCodeStatus>,
    pub voice: VoiceStatus,
    /// The loudest moment of the last test.
    pub mic: Option<f32>,
    pub is_power_point_open: bool,
    pub is_figma_connected: bool,
    pub is_blender_connected: bool,
}

pub const MIC: &str = "mic";

fn row(id: &str, text: impl Into<String>, is_problem: bool, action: Option<&str>) -> DiagnosticRow {
    DiagnosticRow { id: id.into(), text: text.into(), is_problem, action_id: action.map(str::to_owned) }
}

/// Rows with a fix carry an action.
pub fn rows(health: &Health) -> Vec<DiagnosticRow> {
    let version = &health.version;
    let mut rows = vec![match &health.ready {
        _ if !health.has_source => row("version", format!("Fuse {version}, the full one: updated by hand"), false, None),
        Some(ready) => row("version", format!("Fuse {version}, {ready} is ready: click to update"), false, Some("update")),
        None => row("version", format!("Fuse {version}: click to look for a new version"), false, Some("update")),
    }];
    if let Some(is_here) = health.feed_is_here {
        let text = if is_here {
            format!("Updates come from a folder, not from GitHub ({FEED_VARIABLE})")
        } else {
            format!("Ignoring an update folder that is not on this PC ({FEED_VARIABLE})")
        };
        rows.push(row("feed", text, true, None));
    }
    if health.is_open_to_others {
        rows.push(row("folder", "Other accounts on this PC can change Fuse: click to lock it", true, Some("lockFolder")));
    }
    rows.push(if health.are_keys_working {
        row("keys", "The keys that call Fuse are listening", false, None)
    } else {
        row("keys", "The keys that call Fuse aren't working: click to restart them", true, Some("restartKeys"))
    });
    if let Some(rest) = &health.rest {
        rows.extend([claude(rest.claude.as_ref()), voice(&rest.voice), mic(rest.mic)]);
        rows.push(row("powerpoint", if rest.is_power_point_open { "PowerPoint: open" } else { "PowerPoint: not open" }, false, None));
        for (id, name, is_connected) in [("figma", "Figma", rest.is_figma_connected), ("blender", "Blender", rest.is_blender_connected)] {
            rows.push(if is_connected {
                row(id, format!("{name}: connected"), false, None)
            } else {
                row(id, format!("{name}: not connected, click to connect"), false, Some(id))
            });
        }
    }
    rows.push(row("screens", format!("{} screen(s)", health.screens), false, None));
    rows
}

fn claude(status: Option<&ClaudeCodeStatus>) -> DiagnosticRow {
    let Some(status) = status else { return row("claude", "Claude Code: checking…", false, None) };
    let version = status.version.as_ref().map(|version| format!(" {version}")).unwrap_or_default();
    match status.signed_in {
        _ if !status.found => row("claude", "Claude Code isn't installed: click to install it", true, Some("claudePage")),
        Some(false) => row("claude", "Claude Code isn't signed in: click to sign in", true, Some("claudePage")),
        Some(true) => row("claude", format!("Claude Code{version}, signed in"), false, None),
        None => row("claude", format!("Claude Code{version}, sign-in unknown"), false, None),
    }
}

fn voice(status: &VoiceStatus) -> DiagnosticRow {
    match status.state {
        VoiceState::Off => row("voice", "Voice: off (turn it on in Settings)", false, Some("settings")),
        VoiceState::Downloading => row("voice", format!("Voice: downloading {:.0}%", status.percent.unwrap_or_default()), false, None),
        VoiceState::Loading => row("voice", "Voice: loading", false, None),
        VoiceState::Ready => row("voice", "Voice: ready", false, None),
        VoiceState::Failed => {
            let problem = status.problem.as_deref().unwrap_or_default().trim_end_matches('.');
            row("voice", format!("Voice failed: {problem}. Click to open Settings"), true, Some("settings"))
        }
    }
}

fn mic(heard: Option<f32>) -> DiagnosticRow {
    let percent = |level: f32| format!("{:.0}%", level * 100.0);
    let (text, is_problem) = match heard {
        None => ("Microphone: click, then speak for 2 seconds".into(), false),
        Some(level) if level >= SPEECH_LEVEL => (format!("Microphone: heard you ({})", percent(level)), false),
        Some(level) => (format!("Microphone: almost nothing heard ({}). Check the microphone in Windows", percent(level)), true),
    };
    row(MIC, text, is_problem, Some("micTest"))
}

/// The same rows while the microphone is being tested.
pub fn while_listening(mut rows: Vec<DiagnosticRow>) -> Vec<DiagnosticRow> {
    for listening in rows.iter_mut().filter(|row| row.id == MIC) {
        *listening = row(MIC, "Microphone: listening…", false, None);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice_is(state: VoiceState) -> VoiceStatus {
        VoiceStatus { state, percent: None, problem: None }
    }

    fn well() -> Health {
        let claude = ClaudeCodeStatus { found: true, version: Some("2.1.346".into()), signed_in: Some(true), problem: None };
        Health {
            version: "1.2.3".into(),
            has_source: true,
            ready: None,
            feed_is_here: None,
            is_open_to_others: false,
            are_keys_working: true,
            screens: 2,
            rest: Some(Rest {
                claude: Some(claude),
                voice: voice_is(VoiceState::Ready),
                mic: Some(0.5),
                is_power_point_open: true,
                is_figma_connected: true,
                is_blender_connected: true,
            }),
        }
    }

    fn find(health: &Health, id: &str) -> DiagnosticRow {
        rows(health).into_iter().find(|row| row.id == id).unwrap()
    }

    #[test]
    fn when_all_is_well_no_row_is_a_problem() {
        let texts: Vec<_> = rows(&well()).into_iter().map(|row| (row.text, row.is_problem, row.action_id)).collect();
        let fine = |text: &str, action: Option<&str>| (text.to_owned(), false, action.map(str::to_owned));
        assert_eq!(
            texts,
            [
                fine("Fuse 1.2.3: click to look for a new version", Some("update")),
                fine("The keys that call Fuse are listening", None),
                fine("Claude Code 2.1.346, signed in", None),
                fine("Voice: ready", None),
                fine("Microphone: heard you (50%)", Some("micTest")),
                fine("PowerPoint: open", None),
                fine("Figma: connected", None),
                fine("Blender: connected", None),
                fine("2 screen(s)", None),
            ]
        );
    }

    #[test]
    fn the_launch_edition_tells_only_of_what_it_has() {
        let ids: Vec<_> = rows(&Health { rest: None, ..well() }).into_iter().map(|row| row.id).collect();
        assert_eq!(ids, ["version", "keys", "screens"]);
    }

    #[test]
    fn what_can_be_fixed_says_how_and_does_it_on_a_click() {
        let mut ill = Health { is_open_to_others: true, are_keys_working: false, feed_is_here: Some(false), ..well() };
        let rest = ill.rest.as_mut().unwrap();
        rest.claude = Some(ClaudeCodeStatus { found: false, version: None, signed_in: None, problem: None });
        rest.voice = VoiceStatus { state: VoiceState::Failed, percent: None, problem: Some("No microphone.".into()) };
        rest.mic = Some(0.0);
        let problems: Vec<_> = rows(&ill).into_iter().filter(|row| row.is_problem).map(|row| (row.id, row.action_id)).collect();
        let fixed_by = |id: &str, action: &str| (id.to_owned(), Some(action.to_owned()));
        assert_eq!(
            problems,
            [
                ("feed".to_owned(), None),
                fixed_by("folder", "lockFolder"),
                fixed_by("keys", "restartKeys"),
                fixed_by("claude", "claudePage"),
                fixed_by("voice", "settings"),
                fixed_by("mic", "micTest"),
            ]
        );
        assert_eq!(find(&ill, "voice").text, "Voice failed: No microphone. Click to open Settings");
        ill.rest.as_mut().unwrap().claude = Some(ClaudeCodeStatus { found: true, version: None, signed_in: Some(false), problem: None });
        assert_eq!(find(&ill, "claude").text, "Claude Code isn't signed in: click to sign in");
    }

    #[test]
    fn the_full_edition_is_not_offered_an_update_it_cannot_have() {
        let by_hand = find(&Health { has_source: false, ready: Some("9.9.9".into()), ..well() }, "version");
        assert_eq!((by_hand.text.as_str(), by_hand.action_id), ("Fuse 1.2.3, the full one: updated by hand", None));
        let ready = find(&Health { ready: Some("1.3.0".into()), ..well() }, "version");
        assert_eq!(ready.text, "Fuse 1.2.3, 1.3.0 is ready: click to update");
    }

    #[test]
    fn a_microphone_test_that_runs_cannot_be_started_again() {
        let rows = while_listening(rows(&well()));
        let mic = rows.iter().find(|row| row.id == MIC).unwrap();
        assert_eq!((mic.text.as_str(), &mic.action_id), ("Microphone: listening…", &None));
        assert_eq!(rows.len(), 9);
    }
}

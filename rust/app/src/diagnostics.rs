//! The text "Copy report" puts on the clipboard for whoever helps the user. It holds versions, check results and recent log lines, never
//! questions, answers, pictures, file or window names, the Windows user name or connection codes.

use std::fmt::Write;
use std::path::Path;
use std::sync::LazyLock;
use std::{fs, io};

use fuse_contracts::DiagnosticRow;
use regex::{NoExpand, Regex};

use crate::win;

pub const LOG_LINES: usize = 30;

/// `secrets`: exact strings to hide wherever they appear, such as the Figma connection code.
pub fn report(version: &str, rows: &[DiagnosticRow], log_tail: &[String], secrets: &[String]) -> String {
    let user = win::user_name();
    let redact = |line: &str| redact(line, secrets, &user);
    let mut text = format!("Fuse {version}\r\nWindows {}, x64\r\n\r\n", win::windows_version());
    for row in rows {
        let _ = write!(text, "{} {}: {}\r\n", if row.is_problem { "!" } else { "·" }, row.id, redact(&row.text));
    }
    text += "\r\nLog:\r\n";
    for line in log_tail {
        text += &redact(line);
        text += "\r\n";
    }
    text
}

/// The last lines of the log, or none when there is no log yet.
pub fn tail(path: &Path) -> io::Result<Vec<String>> {
    let text = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        read => read?,
    };
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<_> = text.split('\n').filter(|line| !line.is_empty()).collect();
    Ok(lines.iter().skip(lines.len().saturating_sub(LOG_LINES)).map(|line| line.trim_end_matches('\r').to_owned()).collect())
}

fn redact(line: &str, secrets: &[String], user: &str) -> String {
    /// Lines of older versions that went on with an answer or with search words.
    static SAID_BY_CLAUDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(asked again:|Reply:|Web search:|Refused:).*$").unwrap());
    /// A path may hold spaces, so it runs to the next character no path can have. Too much hidden is better than a client's name.
    static ANY_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:\b[A-Za-z]:[\\/]|\\\\)[^:*?"<>|\r\n]+"#).unwrap());
    /// Older versions wrote down the sign-in page's address, which is a key to the account.
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bhttps?://\S+").unwrap());
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").unwrap());
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"\r\n]{1,300}""#).unwrap());
    /// Not from the apostrophe in "can't" to the next one.
    static IN_SINGLE_QUOTES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[^\w])'[^'\r\n]{3,300}'").unwrap());

    let mut line = line.to_owned();
    for secret in secrets.iter().filter(|secret| secret.chars().count() >= 4) {
        line = hide(&line, &regex::escape(secret), "<hidden>");
    }
    line = SAID_BY_CLAUDE.replace(&line, "$1 <hidden>").into_owned();
    line = LINK.replace_all(&line, "<link>").into_owned();
    line = ANY_PATH.replace_all(&line, "<path>").into_owned();
    if user.chars().count() >= 2 {
        line = hide(&line, &format!(r"\b{}\b", regex::escape(user)), "<user>");
    }
    line = EMAIL.replace_all(&line, "<email>").into_owned();
    // Quoted text in the log can be a window title, a file name or words from the screen.
    line = QUOTED.replace_all(&line, "\"…\"").into_owned();
    IN_SINGLE_QUOTES.replace_all(&line, "$1\"…\"").into_owned()
}

/// In any case. The pattern is escaped text, so it is always valid.
fn hide(line: &str, pattern: &str, with: &str) -> String {
    let pattern = Regex::new(&format!("(?i){pattern}")).expect("escaped text is a valid pattern");
    pattern.replace_all(line, NoExpand(with)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempFolder;

    fn row(id: &str, text: &str, is_problem: bool) -> DiagnosticRow {
        DiagnosticRow { id: id.into(), text: text.into(), is_problem, action_id: None }
    }

    #[test]
    fn the_report_hides_user_folders_names_quotes_and_codes() {
        let user = win::user_name();
        let log = [
            r"2026-12-15 10:00:00 Saving C:\Users\Someone Else\Pictures\poster.png failed".to_owned(),
            format!(r"2026-12-15 10:00:01 Model folder D:\Fuse\models for {user}"),
            "2026-12-15 10:00:02 Window \"Q3 budget - secret.pptx\" is in front".into(),
            "2026-12-15 10:00:03 Figma code AB12-CD34 started".into(),
            "2026-12-15 10:00:04 Mail me at a.person@example.com".into(),
            r"2026-12-15 10:00:05 Could not open D:\Clients\Acme merger\deck.pptx: it is in use".into(),
            r"2026-12-15 10:00:06 Could not open \\server\Payroll 2026\list.docx".into(),
            r"2026-12-15 10:00:06 Could not open D:\O'Neil & Sons\list.docx".into(),
            "2026-12-15 10:00:06 Fuse can't use \"Harbour plan.png\". Drop a PNG or JPEG under 50 MB that is on this PC. (gone)".into(),
            "2026-12-15 10:00:06 Fuse can't use \"O'Hara plan.png\". It isn't there, 'Lakeside deck' is.".into(),
            "2026-12-15 10:00:07 Step too long (9 words), asked again: your salary is 12".into(),
            "2026-12-15 10:00:08 claude setup: visit https://claude.ai/oauth/authorize?code=true&state=Zq81 to sign in".into(),
            "2026-12-15 10:00:08 Web search: WebSearch {query: Project Falcon}".into(),
        ];
        let rows = [row("keys", "The keys that call Fuse are listening", false), row("claude", "Chưa có Claude Code", true)];
        let report = report("0.3.0", &rows, &log, &["AB12-CD34".into()]);
        for said in ["Fuse 0.3.0", "! claude: Chưa có Claude Code", "Saving <path>", "visit <link> to sign in", "it is in use"] {
            assert!(report.contains(said), "{said}: {report}");
        }
        for secret in [
            "Someone",
            "secret.pptx",
            "Q3 budget",
            "AB12-CD34",
            "a.person@example.com",
            "Acme",
            "Payroll",
            "Neil",
            "Sons",
            "Harbour",
            "Hara",
            "plan",
            "Lakeside",
            "salary",
            "Falcon",
            "oauth",
            "Zq81",
        ] {
            assert!(!report.contains(secret), "{secret}: {report}");
        }
        assert!(user.len() < 2 || !report.contains(&format!(" for {user}")));
    }

    #[test]
    fn the_tail_is_the_last_lines_and_reads_a_log_that_is_open_for_writing() {
        let folder = TempFolder::new();
        let path = folder.join("log.txt");
        assert!(tail(&path).unwrap().is_empty());
        fs::write(&path, (1..=50).map(|i| format!("line {i}\r\n")).collect::<String>()).unwrap();
        let _writer = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let tail = tail(&path).unwrap();
        assert_eq!((tail.len(), tail[LOG_LINES - 1].as_str()), (LOG_LINES, "line 50"));
    }
}

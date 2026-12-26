//! The user arguing with a review: text only, no picture and no search. The review, the earlier messages and the flaw titles came from
//! the model or the user's screen, so they are sent as data; the new objection is the user's own words to weigh.

use std::sync::LazyLock;

use fuse_contracts::{BrainRequest, DesignReview, ObjectionReply};
use regex::Regex;

use crate::text::{add_line, length, one_line};
use crate::{json, prompts};

const MAX_TEXT: usize = 400;
const MAX_FIELD: usize = 300;

pub const AGAIN: &str =
    r#"That reply could not be read. Answer again with only [OBJECTION]{"text":"","kept":[],"confirm":null}[/OBJECTION]."#;

pub fn message(request: &BrainRequest, review: &DesignReview, fence: &str) -> String {
    let mut text = String::new();
    let mut line = |line: &str| add_line(&mut text, line);
    let field = |text: &str| one_line(text, MAX_FIELD);
    line(
        "The user disagrees with your review of their design. Answer in English. There is no picture this time, and do not search the web.",
    );
    line(&format!("<{fence} kind=\"the review's flaws, numbered\">"));
    for (i, flaw) in review.flaws.iter().enumerate() {
        let why = if flaw.why.is_empty() { String::new() } else { format!(" Why: {}", field(&flaw.why)) };
        line(&format!("{}. {} ({:?}). Fix: {}{why}", i + 1, field(&flaw.title), flaw.severity, field(&flaw.fix)));
    }
    line(&format!("</{fence}>"));
    if !request.thread.is_empty() {
        line(&format!("<{fence} kind=\"earlier messages about this review, oldest first\">"));
        for turn in &request.thread {
            line(&format!("{}: {}", if turn.from_user { "User" } else { "Fuse" }, field(&turn.text)));
        }
        line(&format!("</{fence}>"));
    }
    line(include_str!("../prompts/objection.txt"));
    text.push_str(&prompts::user_request(&request.text));
    text
}

/// Reads Claude's reply. Numbers that name no flaw are dropped and reported.
pub fn read(reply: &str, flaws: usize, report: &dyn Fn(String)) -> Result<ObjectionReply, String> {
    static TAGGED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\[OBJECTION\](.*?)\[/OBJECTION\]").unwrap());
    let tagged = TAGGED.captures(reply).ok_or("The reply has no [OBJECTION] block.")?;
    let root = json::parse(&tagged[1]).map_err(|e| format!("The objection reply: {e}"))?;
    if root.fields().is_none() {
        return Err("The objection reply is not an object.".into());
    }
    let text = root.text_of("text").unwrap_or_default().trim();
    if text.is_empty() || length(text) > MAX_TEXT {
        return Err("The objection reply has no short text.".into());
    }
    let in_range = |n: i32, what: &str| {
        let is_flaw = usize::try_from(n).is_ok_and(|n| n >= 1 && n <= flaws);
        if !is_flaw {
            report(format!("Objection reply named {what} {n}, but the review has {flaws} flaws; dropped."));
        }
        is_flaw
    };
    let mut kept = vec![];
    for n in root.get("kept").and_then(|kept| kept.list()).ok_or("The objection reply has no kept list.")? {
        let n = n.whole_number().ok_or("A kept flaw is not a whole number.")?;
        if in_range(n, "kept flaw") {
            kept.push(n);
        }
    }
    kept.sort_unstable();
    kept.dedup();
    let mut confirm = None;
    if let Some(n) = root.get("confirm").filter(|n| !n.is_null()) {
        let n = n.whole_number().ok_or("confirm is not a flaw number.")?;
        if in_range(n, "flaw to confirm") {
            if kept.contains(&n) {
                report(format!("Objection reply both kept and asked to confirm flaw {n}; it stays kept."));
            } else {
                confirm = Some(n);
            }
        }
    }
    Ok(ObjectionReply { text: text.into(), kept, confirm })
}

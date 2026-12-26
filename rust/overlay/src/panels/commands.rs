//! What the text box can run besides a question, found from the words typed: accent- and case-blind, Vietnamese and English together,
//! each typed word the start of a word of the command, in order. Longer text is a question, unless it is a command's whole name or
//! starts with a slash, which says it is a command.

use fuse_contracts::CommandEntry;
use windows::Win32::Globalization::{NORM_FORM, NormalizationC, NormalizationD, NormalizeString};

pub const MOST_WORDS: usize = 3;
pub const MOST_OFFERED: usize = 2;

/// The command the words name best.
pub fn best_match<'a>(typed: &str, commands: &'a [CommandEntry]) -> Option<&'a CommandEntry> {
    let words = split(typed);
    // One letter matches too much to mean anything.
    let letters: usize = words.iter().map(|w| w.chars().count()).sum();
    if words.is_empty() || words.len() > MOST_WORDS && !is_command(typed) || letters < 2 {
        return None;
    }
    let scored = commands.iter().filter_map(|c| {
        let phrases = c.words.iter().chain([&c.label]);
        phrases.filter_map(|p| score(&words, &split(p))).min().map(|s| (s, c))
    });
    // The first of equals.
    scored.min_by_key(|(s, _)| *s).map(|(_, c)| c)
}

/// Starts with a slash: meant as a command, never as a question.
pub fn is_command(typed: &str) -> bool {
    typed.trim_start().starts_with('/')
}

/// The command whose whole name this text is, accents, case, spacing and a slash before it aside. Anything more, a question mark too,
/// is a question.
pub fn named<'a>(typed: &str, commands: &'a [CommandEntry]) -> Option<&'a CommandEntry> {
    let name = |s: &str| fold(s).trim_start().trim_start_matches('/').split_whitespace().collect::<Vec<_>>().join(" ");
    let text = name(typed);
    commands.iter().find(|c| !text.is_empty() && c.words.iter().chain([&c.label]).any(|n| name(n) == text))
}

/// Offered in an empty box: lowest rank first. `all` is for someone new to Fuse: every command, the ranked ones first, so the box
/// shows what Fuse can do.
pub fn for_empty_box(commands: &[CommandEntry], all: bool) -> Vec<&CommandEntry> {
    let (mut ranked, others): (Vec<_>, Vec<_>) = commands.iter().partition(|c| c.empty_box_rank > 0);
    ranked.sort_by_key(|c| c.empty_box_rank);
    if all {
        ranked.extend(others);
    } else {
        ranked.truncate(MOST_OFFERED);
    }
    ranked
}

/// Lower is better: from the first word of the command, then whole words, then a shorter command.
fn score(typed: &[String], phrase: &[String]) -> Option<usize> {
    let from = |(start, part): (usize, &[String])| {
        let fits = part.iter().zip(typed).all(|(p, t)| p.starts_with(t.as_str()));
        let partial = part.iter().zip(typed).filter(|(p, t)| p.len() != t.len()).count();
        fits.then_some(start * 1000 + partial * 100 + phrase.len())
    };
    phrase.windows(typed.len()).enumerate().filter_map(from).min()
}

fn split(text: &str) -> Vec<String> {
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(Into::into).collect()
}

/// Lower case, without accents: "Hoàn tác" and "hoan tac" are the same, and đ is d.
pub fn fold(text: &str) -> String {
    let apart = normalize(text, NormalizationD);
    let is_accent =
        |c: char| matches!(c as u32, 0x300..=0x36F | 0x483..=0x487 | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F);
    let plain: String = apart
        .chars()
        .filter(|c| !is_accent(*c))
        .flat_map(|c| if matches!(c, 'đ' | 'Đ') { 'd' } else { c }.to_lowercase())
        // The dot of a Turkish İ comes apart from it only here.
        .filter(|c| !is_accent(*c))
        .collect();
    normalize(&plain, NormalizationC)
}

fn normalize(text: &str, form: NORM_FORM) -> String {
    if text.is_ascii() {
        return text.into();
    }
    let from: Vec<u16> = text.encode_utf16().collect();
    // One letter comes apart into at most 18 units.
    let mut to = vec![0u16; from.len() * 18];
    // SAFETY: both slices live through the call and give their own lengths.
    let length = unsafe { NormalizeString(form, &from, Some(&mut to)) };
    // It fails only for text that is not Unicode, which a str cannot be.
    if length <= 0 { text.into() } else { String::from_utf16_lossy(&to[..length as usize]) }
}

/// A stable English id for assistive tools, from the command's id: review becomes CommandReview.
pub fn automation_id(id: &str) -> String {
    let mut letters = id.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    "Command".chars().chain(first).chain(letters).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn some() -> Vec<CommandEntry> {
        let all: [(&str, &str, &[&str], i32); 6] = [
            ("review", "Review this window", &["nhận xét", "review"], 1),
            ("undo", "Undo", &["hoàn tác", "undo"], 2),
            ("lastReview", "Last review", &["nhận xét lần trước", "last review"], 3),
            ("settings", "Settings", &["cài đặt", "settings"], 0),
            ("figma", "Connect Figma", &["nối figma", "connect figma"], 0),
            ("diagnose", "Diagnostics", &["chẩn đoán", "diagnose", "debug"], 0),
        ];
        let entry = |(id, label, words, rank): (&str, &str, &[&str], i32)| CommandEntry {
            id: id.into(),
            label: label.into(),
            words: words.iter().map(|w| w.to_string()).collect(),
            empty_box_rank: rank,
        };
        all.into_iter().map(entry).collect()
    }

    #[test]
    fn commands_are_found_from_the_start_of_their_words_whatever_the_accents() {
        for (typed, id) in [
            ("hoan", "undo"),
            ("HOÀN TÁC", "undo"),
            ("Undo", "undo"),
            ("fig", "figma"),
            ("noi fig", "figma"),
            ("chan", "diagnose"),
            ("/debug", "diagnose"),
            ("cài", "settings"),
            ("cai dat", "settings"),
            ("nhan xet", "review"),
            ("nhận xét lần", "lastReview"),
            ("h", ""),
            ("hoan tac di nhe", ""),
            ("tác hoàn", ""),
            ("làm sao để căn giữa tiêu đề này cho đẹp hơn", ""),
            ("", ""),
        ] {
            assert_eq!(best_match(typed, &some()).map_or("", |c| &c.id), id, "{typed}");
        }
    }

    #[test]
    fn only_a_whole_name_is_a_name() {
        let id = |typed: &str| named(typed, &some()).map(|c| c.id.clone());
        assert_eq!(id("  /review   THIS window "), Some("review".into()));
        assert_eq!(id("nhan xet lan truoc"), Some("lastReview".into()));
        assert_eq!(id("undo?"), None);
        assert_eq!(id("/"), None);
    }

    #[test]
    fn an_empty_box_offers_two_and_someone_new_sees_them_all() {
        let all = some();
        let ids = |all_of_them| for_empty_box(&all, all_of_them).iter().map(|c| c.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids(false), ["review", "undo"]);
        assert_eq!(ids(true), ["review", "undo", "lastReview", "settings", "figma", "diagnose"]);
    }

    #[test]
    fn folding_takes_every_accent_whether_it_was_typed_whole_or_apart() {
        assert_eq!(fold("Đặt lại ẢNH"), "dat lai anh");
        assert_eq!(fold("e\u{302}\u{301}"), "e");
        assert_eq!(automation_id("lastReview"), "CommandLastReview");
    }
}

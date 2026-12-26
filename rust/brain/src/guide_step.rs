//! A step of a guide is one line of fewer than seven words, pointing at one control. Vietnamese counts by syllables, which are
//! separated by spaces like English words, so both count the same way. The prompt asks for this; this checks it.

const MAX_WORDS: usize = 6;

/// What Claude writes before its line when the goal is reached: the only line of a guide that points at nothing.
pub const DONE: &str = "[DONE]";

pub fn is_done(text: &str) -> bool {
    text.contains(DONE)
}

/// None when the step keeps the rule, otherwise what is wrong, in English for Claude and the log.
///
/// `needs_point` is false without a screenshot, when there is nothing to point at. `may_be_done` is false for a first step: a change
/// just asked for is not done yet.
pub fn problem(text: &str, points: usize, needs_point: bool, may_be_done: bool) -> Option<String> {
    let is_done = is_done(text);
    if is_done && !may_be_done {
        return Some("it said the goal was reached before the first step".into());
    }
    let text = text.replace(DONE, "");
    let lines: Vec<&str> = text.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect();
    let words = match lines[..] {
        [] => return Some("it was empty".into()),
        [line] => line.split_whitespace().count(),
        _ => return Some(format!("it had {} lines", lines.len())),
    };
    if words > MAX_WORDS {
        return Some(format!("it had {words} words"));
    }
    match points {
        0 if needs_point && !is_done => Some("it pointed at nothing".into()),
        0 | 1 => None,
        _ => Some(format!("it pointed at {points} places")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_have_fewer_than_seven_words_on_one_line() {
        for (step, expected) in [
            ("Type the color 5E4B34", None),
            ("Một hai ba bốn năm sáu", None),
            ("Một hai ba bốn năm sáu bảy", Some("it had 7 words")),
            ("Một\nhai", Some("it had 2 lines")),
            ("  Bấm Lưu \n\n", None),
            ("", Some("it was empty")),
        ] {
            assert_eq!(problem(step, 1, true, false).as_deref(), expected, "{step}");
        }
    }
}

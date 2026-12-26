//! Every sentence the user reads, from `words.txt`: one `Name=text` a line.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;

static ALL: LazyLock<HashMap<&str, &str>> =
    LazyLock::new(|| include_str!("words.txt").lines().filter_map(|line| line.split_once('=')).collect());

pub fn find(name: &str) -> Option<&'static str> {
    ALL.get(name).copied()
}

pub fn get(name: &str) -> &'static str {
    find(name).unwrap_or_else(|| panic!("There is no text named \"{name}\"."))
}

/// With `{0}`, `{1}` and so on replaced by the values. `{0:0.0}` shows a number with one decimal.
pub fn fill(name: &str, values: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = get(name);
    // The values themselves are never looked into: a file may be called {1}.
    while let Some((before, (hole, after))) = rest.split_once('{').and_then(|(b, r)| Some((b, r.split_once('}')?))) {
        out.push_str(before);
        let (index, format) = hole.split_once(':').unwrap_or((hole, ""));
        let value = index.parse().ok().and_then(|i: usize| values.get(i));
        let value = value.unwrap_or_else(|| panic!("\"{name}\" needs a value for {{{hole}}}."));
        out += &if format == "0.0" { format!("{value:.1}") } else { value.to_string() };
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_into_their_places_and_are_not_looked_into() {
        assert_eq!(fill("RemoveFile", &[&"{1}.png"]), "Remove file {1}.png");
        assert_eq!(fill("PlanStopped", &[&2, &5]), "Stopped, 2 of 5 done");
        assert_eq!(fill("ContrastWhite", &[&4.549_f64]), "White text 4.5:1");
    }

    #[test]
    fn every_text_is_there_once_and_says_something() {
        let lines: Vec<_> = include_str!("words.txt").lines().collect();
        assert_eq!(lines.len(), ALL.len());
        assert!(ALL.iter().all(|(name, text)| !name.is_empty() && !text.trim().is_empty()));
    }
}

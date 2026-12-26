//! How .NET writes and reads numbers. What is measured goes to a model as text, so it has to match the C# digit for digit.

/// A number as the custom formats "0", "0.0", "0.###" print it in .NET: taken to 15 significant digits first, then halves go up,
/// and at least `least` and at most `most` decimals are kept.
pub(crate) fn fixed(value: f64, least: usize, most: usize) -> String {
    if !value.is_finite() {
        return shortest(value);
    }
    let scientific = format!("{:.14e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|d| d - b'0').collect();
    // Leading zeros, so there is always a digit before the point.
    let mut point = exponent + 1;
    if point < 1 {
        let zeros = (1 - point) as usize;
        digits.splice(0..0, std::iter::repeat_n(0, zeros));
        point = 1;
    }
    let mut point = point as usize;
    let keep = point + most;
    let up = digits.get(keep).is_some_and(|d| *d >= 5);
    digits.resize(keep, 0);
    if up {
        let mut at = keep;
        loop {
            if at == 0 {
                digits.insert(0, 1);
                point += 1;
                break;
            }
            at -= 1;
            if digits[at] == 9 {
                digits[at] = 0;
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    while digits.len() > point + least && digits.last() == Some(&0) {
        digits.pop();
    }
    let mut out = String::new();
    if value.is_sign_negative() && digits.iter().any(|d| *d != 0) {
        out.push('-');
    }
    for (i, d) in digits.iter().enumerate() {
        if i == point {
            out.push('.');
        }
        out.push(char::from(b'0' + d));
    }
    out
}

/// A number as `double.ToString()` prints it: the shortest digits that read back the same.
pub(crate) fn shortest(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let count = mantissa.bytes().filter(u8::is_ascii_digit).count() as i32;
    if exponent + 1 > count.max(15) || exponent + 1 < -3 {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}E{sign}{:02}", exponent.abs())
    } else {
        format!("{value}")
    }
}

/// A number as `double.TryParse` reads it with `NumberStyles.Float` in the invariant culture.
pub(crate) fn number(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(|c| matches!(c, '\t'..='\r' | ' '));
    // Rust also reads "inf", which .NET does not.
    let named = ["nan", "infinity", "+infinity", "-infinity", "+nan", "-nan"].iter().any(|n| trimmed.eq_ignore_ascii_case(n));
    let digits = trimmed.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'));
    if named || digits { trimmed.parse().ok() } else { None }
}

/// The length .NET gives a string: in UTF-16 units.
pub(crate) fn length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `ToLowerInvariant`: one character for one character.
pub(crate) fn lower(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut low = c.to_lowercase();
            match (low.next(), low.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_go_up_and_near_halves_are_taken_as_halves() {
        assert_eq!(fixed(12.5, 0, 0), "13");
        assert_eq!(fixed(12.499999999999999, 0, 0), "13");
        assert_eq!(fixed(0.0, 0, 0), "0");
        assert_eq!(fixed(99.96, 1, 1), "100.0");
        assert_eq!(fixed(0.0005, 0, 3), "0.001");
        assert_eq!(fixed(-0.0001, 0, 3), "0");
        assert_eq!(fixed(2.0, 0, 4), "2");
    }

    #[test]
    fn very_small_and_very_large_numbers_are_written_with_an_exponent() {
        assert_eq!(shortest(0.0001), "0.0001");
        assert_eq!(shortest(0.00001), "1E-05");
        assert_eq!(shortest(1e15), "1E+15");
        assert_eq!(shortest(-0.0), "-0");
        assert_eq!(shortest(320.5), "320.5");
    }
}

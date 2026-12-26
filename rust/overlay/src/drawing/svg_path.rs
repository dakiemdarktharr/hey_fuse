//! SVG path data as a shape.

use fuse_ui::{Path, PathBuilder, Point, pt};

use super::svg::Unreadable;

pub fn parse(data: &str) -> Result<Path, Unreadable> {
    let mut result = Ok(());
    let path = Path::build(|b| result = Reader { text: data.as_bytes(), at: 0 }.read(b));
    result.map(|()| path)
}

const BAD: Unreadable = Unreadable("The path cannot be read.");

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn read(&mut self, b: &mut PathBuilder) -> Result<(), Unreadable> {
        let (mut at, mut start, mut control) = (Point::default(), Point::default(), Point::default());
        let (mut command, mut previous) = (0u8, 0u8);
        while self.skip() {
            let next = self.text[self.at];
            if next.is_ascii_alphabetic() {
                command = next;
                self.at += 1;
            } else {
                command = match command {
                    0 | b'Z' | b'z' => return Err(BAD),
                    // Extra pairs after a move are lines.
                    b'M' => b'L',
                    b'm' => b'l',
                    same => same,
                };
            }
            let kind = command.to_ascii_uppercase();
            let from = if command.is_ascii_lowercase() { at } else { Point::default() };
            if previous == 0 && kind != b'M' {
                return Err(BAD);
            }
            let mirror = |c: Point| at * 2.0 - c;
            match kind {
                b'M' => {
                    at = self.pair(from)?;
                    start = at;
                    b.move_to(at);
                }
                b'Z' => {
                    b.close();
                    at = start;
                }
                b'L' => {
                    at = self.pair(from)?;
                    b.line_to(at);
                }
                b'H' => {
                    at.x = self.number()? + from.x;
                    b.line_to(at);
                }
                b'V' => {
                    at.y = self.number()? + from.y;
                    b.line_to(at);
                }
                b'C' | b'S' => {
                    let first = match (kind, previous) {
                        (b'C', _) => self.pair(from)?,
                        (_, b'C' | b'S') => mirror(control),
                        _ => at,
                    };
                    control = self.pair(from)?;
                    at = self.pair(from)?;
                    b.cubic_to(first, control, at);
                }
                b'Q' | b'T' => {
                    control = match (kind, previous) {
                        (b'Q', _) => self.pair(from)?,
                        (_, b'Q' | b'T') => mirror(control),
                        _ => at,
                    };
                    at = self.pair(from)?;
                    b.quad_to(control, at);
                }
                b'A' => {
                    let (rx, ry, angle) = (self.number()?.abs(), self.number()?.abs(), self.number()?);
                    let (large, sweep) = (self.flag()?, self.flag()?);
                    at = self.pair(from)?;
                    if rx == 0.0 || ry == 0.0 { b.line_to(at) } else { b.arc_to(at, rx, ry, angle, large, sweep) }
                }
                _ => return Err(BAD),
            }
            previous = kind;
        }
        if previous == 0 { Err(BAD) } else { Ok(()) }
    }

    fn pair(&mut self, from: Point) -> Result<Point, Unreadable> {
        let (x, y) = (self.number()?, self.number()?);
        Ok(from + pt(x, y))
    }
    /// Over spaces and commas. False at the end.
    fn skip(&mut self) -> bool {
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.at += 1;
        }
        self.at < self.text.len()
    }
    /// One digit: flags may stand against what follows them.
    fn flag(&mut self) -> Result<bool, Unreadable> {
        if !self.skip() || !matches!(self.text[self.at], b'0' | b'1') {
            return Err(BAD);
        }
        self.at += 1;
        Ok(self.text[self.at - 1] == b'1')
    }
    fn number(&mut self) -> Result<f64, Unreadable> {
        if !self.skip() {
            return Err(BAD);
        }
        let from = self.at;
        let is = |s: &Self, set: &[u8]| s.text.get(s.at).is_some_and(|c| set.contains(c));
        let digits = |s: &mut Self| {
            while s.text.get(s.at).is_some_and(u8::is_ascii_digit) {
                s.at += 1;
            }
        };
        if is(self, b"+-") {
            self.at += 1;
        }
        digits(self);
        if is(self, b".") {
            self.at += 1;
            digits(self);
        }
        if is(self, b"eE") {
            self.at += 1;
            if is(self, b"+-") {
                self.at += 1;
            }
            digits(self);
        }
        let text = str::from_utf8(&self.text[from..self.at]).map_err(|_| BAD)?;
        text.parse().ok().filter(|n: &f64| n.abs() < 1e6).ok_or(BAD)
    }
}

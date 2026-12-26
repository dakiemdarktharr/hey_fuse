//! A small, strict XML tree: what the sanitizer, the page filler and the slop check read and write. It refuses what .NET's
//! `XmlReader` refuses, always refuses a DTD (so there are no entities of anyone's making and nothing is ever fetched), and writes
//! elements back as `XElement.ToString` does.

pub(crate) const SVG: &str = "http://www.w3.org/2000/svg";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

/// Deep enough for any drawing, and shallow enough that walking the tree cannot exhaust the stack.
pub(crate) const MAX_TREE_DEPTH: usize = 256;

#[derive(Clone, Debug, Default)]
pub(crate) struct Element {
    /// The namespace, "" for none.
    pub ns: String,
    pub prefix: String,
    /// The local name.
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub children: Vec<Node>,
    /// It was written as an empty tag, `<a />`, or was built and never given anything.
    pub empty: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Attribute {
    pub ns: String,
    pub prefix: String,
    pub name: String,
    pub value: String,
}

impl Attribute {
    pub fn is_declaration(&self) -> bool {
        self.prefix == "xmlns" || (self.prefix.is_empty() && self.name == "xmlns")
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
    CData(String),
    Comment(String),
    Instruction(String),
}

impl Element {
    pub fn svg(name: &str) -> Self {
        Self { ns: SVG.into(), name: name.into(), empty: true, ..Self::default() }
    }

    /// The value of an attribute that has no namespace.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|a| a.ns.is_empty() && a.name == name).map(|a| a.value.as_str())
    }

    /// Sets an attribute without a namespace; one that is there keeps its place.
    pub fn set(&mut self, name: &str, value: &str) {
        match self.attributes.iter_mut().find(|a| a.ns.is_empty() && a.name == name) {
            Some(found) => found.value = value.into(),
            None => self.attributes.push(Attribute { ns: String::new(), prefix: String::new(), name: name.into(), value: value.into() }),
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.attributes.retain(|a| !(a.ns.is_empty() && a.name == name));
    }

    pub fn push(&mut self, node: Node) {
        self.empty = false;
        self.children.push(node);
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        })
    }

    /// All the text inside, as `XElement.Value`.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        for child in &self.children {
            match child {
                Node::Element(e) => e.collect_text(out),
                Node::Text(t) | Node::CData(t) => out.push_str(t),
                _ => {}
            }
        }
    }

    pub fn write(&self) -> String {
        let mut out = String::new();
        self.write_into(&mut out, "");
        out
    }

    fn write_into(&self, out: &mut String, inherited: &str) {
        let name = if self.prefix.is_empty() { self.name.clone() } else { format!("{}:{}", self.prefix, self.name) };
        out.push('<');
        out.push_str(&name);
        let mut default = None;
        for a in &self.attributes {
            if a.prefix.is_empty() && a.name == "xmlns" {
                default = Some(a.value.as_str());
            }
            out.push(' ');
            if !a.prefix.is_empty() {
                out.push_str(&a.prefix);
                out.push(':');
            }
            out.push_str(&a.name);
            out.push_str("=\"");
            escape(out, &a.value, true);
            out.push('"');
        }
        if default.is_none() && self.prefix.is_empty() && self.ns != inherited {
            out.push_str(" xmlns=\"");
            escape(out, &self.ns, true);
            out.push('"');
            default = Some(&self.ns);
        }
        if self.empty && self.children.is_empty() {
            out.push_str(" />");
            return;
        }
        out.push('>');
        for child in &self.children {
            match child {
                Node::Element(e) => e.write_into(out, default.unwrap_or(inherited)),
                Node::Text(t) => escape(out, t, false),
                Node::CData(t) => {
                    out.push_str("<![CDATA[");
                    lines(out, t);
                    out.push_str("]]>");
                }
                Node::Comment(t) => {
                    out.push_str("<!--");
                    lines(out, t);
                    out.push_str("-->");
                }
                Node::Instruction(t) => {
                    out.push_str("<?");
                    lines(out, t);
                    out.push_str("?>");
                }
            }
        }
        out.push_str("</");
        out.push_str(&name);
        out.push('>');
    }
}

/// .NET writes every line break in content as the Windows one.
fn lines(out: &mut String, text: &str) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            _ => out.push(c),
        }
    }
}

fn escape(out: &mut String, text: &str, in_attribute: bool) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if in_attribute => out.push_str("&quot;"),
            '\t' if in_attribute => out.push_str("&#x9;"),
            '\n' if in_attribute => out.push_str("&#xA;"),
            '\r' if in_attribute => out.push_str("&#xD;"),
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            _ => out.push(c),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum XmlError {
    TooDeep,
    /// What is wrong, in words that never quote the document.
    Invalid(&'static str),
}

type Parsed<T> = Result<T, XmlError>;

fn invalid<T>(why: &'static str) -> Parsed<T> {
    Err(XmlError::Invalid(why))
}

fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn starts_name(c: char) -> bool {
    matches!(c,
        'A'..='Z' | 'a'..='z' | '_' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}'
        | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}')
}

fn continues_name(c: char) -> bool {
    starts_name(c) || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

/// Parses one document. `keep_space` keeps text that is only white space; `max_depth` is the deepest a node may lie below the root.
pub(crate) fn parse(text: &str, keep_space: bool, max_depth: usize) -> Parsed<Element> {
    // Line breaks are one character before anything else is looked at, as XML says.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    if !text.chars().all(is_char) {
        return invalid("A character XML does not allow.");
    }
    Parser { rest: text, keep_space, max_depth, open: Vec::new(), bindings: Vec::new(), root: None }.document()
}

struct Open {
    element: Element,
    /// The name as written, which the end tag has to repeat.
    written: String,
    /// How many namespace bindings there were before this element.
    bindings: usize,
}

struct Parser<'a> {
    rest: &'a str,
    keep_space: bool,
    max_depth: usize,
    open: Vec<Open>,
    bindings: Vec<(String, String)>,
    root: Option<Element>,
}

impl<'a> Parser<'a> {
    fn eat(&mut self, start: &str) -> bool {
        match self.rest.strip_prefix(start) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn until(&mut self, end: &str) -> Parsed<&'a str> {
        let at = self.rest.find(end).ok_or(XmlError::Invalid("Something is not closed."))?;
        let found = &self.rest[..at];
        self.rest = &self.rest[at + end.len()..];
        Ok(found)
    }

    fn space(&mut self) -> bool {
        let before = self.rest.len();
        self.rest = self.rest.trim_start_matches(is_space);
        self.rest.len() < before
    }

    /// A name, with at most one colon that has a name on both sides.
    fn name(&mut self) -> Parsed<&'a str> {
        let end = self.rest.find(|c| !(continues_name(c) || c == ':')).unwrap_or(self.rest.len());
        let name = &self.rest[..end];
        let parts = name.split(':').count();
        if parts > 2 || !name.split(':').all(|p| p.starts_with(starts_name)) {
            return invalid("A name is not valid.");
        }
        self.rest = &self.rest[end..];
        Ok(name)
    }

    fn document(mut self) -> Parsed<Element> {
        if self.rest.starts_with("<?xml") && self.rest[5..].starts_with(is_space) {
            self.declaration()?;
        }
        while !self.rest.is_empty() {
            if self.eat("<!--") {
                let comment = self.until("--")?;
                if !self.eat(">") {
                    return invalid("A comment holds two dashes.");
                }
                self.add(Node::Comment(comment.into()))?;
            } else if self.eat("<![CDATA[") {
                if self.open.is_empty() {
                    return invalid("Data outside the root element.");
                }
                let data = self.until("]]>")?;
                self.add(Node::CData(data.into()))?;
            } else if self.rest.starts_with("<!") {
                return invalid("A DTD is not allowed.");
            } else if self.eat("<?") {
                self.instruction()?;
            } else if self.eat("</") {
                self.end_tag()?;
            } else if self.eat("<") {
                self.start_tag()?;
            } else {
                self.characters()?;
            }
        }
        if !self.open.is_empty() {
            return invalid("An element is not closed.");
        }
        self.root.ok_or(XmlError::Invalid("There is no root element."))
    }

    fn declaration(&mut self) -> Parsed<()> {
        self.rest = &self.rest[5..];
        let inside = self.until("?>")?;
        let pattern = concat!(
            r#"\A[ \t\n]+version[ \t\n]*=[ \t\n]*("1\.0"|'1\.0')"#,
            r#"([ \t\n]+encoding[ \t\n]*=[ \t\n]*("[A-Za-z][A-Za-z0-9._-]*"|'[A-Za-z][A-Za-z0-9._-]*'))?"#,
            r#"([ \t\n]+standalone[ \t\n]*=[ \t\n]*("(yes|no)"|'(yes|no)'))?[ \t\n]*\z"#
        );
        match regex::Regex::new(pattern) {
            Ok(valid) if valid.is_match(inside) => Ok(()),
            _ => invalid("The XML declaration is not valid."),
        }
    }

    fn instruction(&mut self) -> Parsed<()> {
        let inside = self.until("?>")?;
        let end = inside.find(is_space).unwrap_or(inside.len());
        let target = &inside[..end];
        let named = target.starts_with(starts_name) && target.chars().all(continues_name);
        if !named || target.eq_ignore_ascii_case("xml") {
            return invalid("A processing instruction is not valid.");
        }
        self.add(Node::Instruction(inside.into()))
    }

    /// Puts a node where the reader stands, refusing one that lies too deep.
    fn add(&mut self, node: Node) -> Parsed<()> {
        if self.open.len() > self.max_depth {
            return Err(XmlError::TooDeep);
        }
        if let Some(open) = self.open.last_mut() {
            open.element.push(node);
        }
        Ok(())
    }

    fn characters(&mut self) -> Parsed<()> {
        let end = self.rest.find('<').unwrap_or(self.rest.len());
        let raw = &self.rest[..end];
        self.rest = &self.rest[end..];
        if raw.contains("]]>") {
            return invalid("\"]]>\" in text.");
        }
        let blank = raw.chars().all(is_space);
        if self.open.is_empty() {
            return if blank { Ok(()) } else { invalid("Text outside the root element.") };
        }
        let text = decode(raw)?;
        if !self.keep_space && text.chars().all(is_space) {
            // It is dropped, but it was still read at this depth.
            return if self.open.len() > self.max_depth { Err(XmlError::TooDeep) } else { Ok(()) };
        }
        self.add(Node::Text(text))
    }

    fn start_tag(&mut self) -> Parsed<()> {
        if self.open.is_empty() && self.root.is_some() {
            return invalid("More than one root element.");
        }
        let written = self.name()?;
        let mut attributes: Vec<(&str, String)> = Vec::new();
        let empty = loop {
            let spaced = self.space();
            if self.eat("/>") {
                break true;
            }
            if self.eat(">") {
                break false;
            }
            if !spaced {
                return invalid("An element's tag is not valid.");
            }
            let name = self.name()?;
            self.space();
            if !self.eat("=") {
                return invalid("An attribute has no value.");
            }
            self.space();
            let quote = if self.eat("\"") {
                "\""
            } else if self.eat("'") {
                "'"
            } else {
                return invalid("An attribute's value is not quoted.");
            };
            let raw = self.until(quote)?;
            if raw.contains('<') {
                return invalid("\"<\" in an attribute.");
            }
            // Literal breaks and tabs become spaces; the ones written as references stay.
            attributes.push((name, decode(&raw.replace(['\t', '\n'], " "))?));
        };
        // Only a tag that reads well counts as too deep, as with .NET's reader.
        if self.open.len() > self.max_depth {
            return Err(XmlError::TooDeep);
        }
        let bindings = self.bindings.len();
        for (name, value) in &attributes {
            let Some(prefix) = (if *name == "xmlns" { Some("") } else { name.strip_prefix("xmlns:") }) else { continue };
            let reserved = prefix == "xmlns" || value == XMLNS_NS || (prefix == "xml") != (value == XML_NS);
            if reserved || (!prefix.is_empty() && value.is_empty()) {
                return invalid("A namespace declaration is not allowed.");
            }
            self.bindings.push((prefix.into(), value.clone()));
        }
        let mut element = Element { empty, ..Element::default() };
        let (prefix, local) = split(written);
        element.ns = self.namespace(prefix)?;
        element.prefix = prefix.into();
        element.name = local.into();
        let mut seen = std::collections::HashSet::new();
        for (name, value) in attributes {
            let (prefix, local) = split(name);
            let ns = match prefix {
                "" if local == "xmlns" => XMLNS_NS.into(),
                "" => String::new(),
                "xmlns" => XMLNS_NS.into(),
                _ => self.namespace(prefix)?,
            };
            if !seen.insert((ns.clone(), local)) {
                return invalid("An attribute is written twice.");
            }
            if ns == XML_NS && local == "space" && !matches!(value.trim_matches(is_space), "default" | "preserve") {
                return invalid("\"xml:space\" is neither \"default\" nor \"preserve\".");
            }
            // A plain "xmlns" is in no namespace as far as a lookup by name goes.
            let ns = if prefix.is_empty() && local == "xmlns" { String::new() } else { ns };
            element.attributes.push(Attribute { ns, prefix: prefix.into(), name: local.into(), value });
        }
        self.open.push(Open { element, written: written.into(), bindings });
        if empty {
            self.close()
        }
        Ok(())
    }

    fn namespace(&self, prefix: &str) -> Parsed<String> {
        if prefix == "xml" {
            return Ok(XML_NS.into());
        }
        match self.bindings.iter().rev().find(|(p, _)| p == prefix) {
            Some((_, uri)) => Ok(uri.clone()),
            None if prefix.is_empty() => Ok(String::new()),
            None => invalid("A prefix is not declared."),
        }
    }

    fn end_tag(&mut self) -> Parsed<()> {
        let written = self.name()?;
        self.space();
        if !self.eat(">") || self.open.last().is_none_or(|o| o.written != written) {
            return invalid("An end tag does not match.");
        }
        self.close();
        Ok(())
    }

    fn close(&mut self) {
        let Some(open) = self.open.pop() else { return };
        self.bindings.truncate(open.bindings);
        match self.open.last_mut() {
            Some(parent) => parent.element.push(Node::Element(open.element)),
            None => self.root = Some(open.element),
        }
    }
}

fn split(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("", name))
}

/// Text with the five built-in entities and character references resolved. There are no others without a DTD.
fn decode(raw: &str) -> Parsed<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';').ok_or(XmlError::Invalid("A reference is not closed."))?;
        let name = &rest[at + 1..at + end];
        rest = &rest[at + end + 1..];
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = match name.strip_prefix("#x") {
                    Some(hex) if hex.bytes().all(|b| b.is_ascii_hexdigit()) => u32::from_str_radix(hex, 16).ok(),
                    Some(_) => None,
                    None => name.strip_prefix('#').filter(|d| d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse().ok()),
                };
                number.and_then(char::from_u32).filter(|c| is_char(*c)).ok_or(XmlError::Invalid("A reference is not known."))?
            }
        });
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_well_formed_is_refused() {
        for text in [
            "<a",
            "<a></b>",
            "<a/><b/>",
            "<a x='1' x='2'/>",
            "<a x=1/>",
            "<a x='1'y='2'/>",
            "<a x='<'/>",
            "<a>&nbsp;</a>",
            "<a>&#0;</a>",
            "<a>& b</a>",
            "<a>]]></a>",
            "<a><!-- -- --></a>",
            "<p:a/>",
            "<a p:x='1'/>",
            "< a/>",
            "text<a/>",
            "<a/>text",
            "<a:b:c/>",
            "<a xml:space='keep'/>",
            "<a>\u{1}</a>",
            "<!DOCTYPE a><a/>",
            "<a><!ENTITY x 'y'></a>",
            "<a><?xml version='1.0'?></a>",
            "",
        ] {
            assert!(parse(text, true, 8).is_err(), "{text}");
        }
    }

    #[test]
    fn what_is_well_formed_is_read_and_written_back() {
        let text = "<?xml version=\"1.0\"?><!--c--><a xmlns=\"u\" x=\"1&#xA;2\"><b></b><c /><![CDATA[<x>]]>&lt;&#65;</a>";
        assert_eq!(parse(text, true, 8).unwrap().write(), "<a xmlns=\"u\" x=\"1&#xA;2\"><b></b><c /><![CDATA[<x>]]>&lt;A</a>");
    }

    #[test]
    fn deep_nesting_ends_early() {
        let deep = "<g>".repeat(100_000);
        assert_eq!(parse(&deep, true, 8).unwrap_err(), XmlError::TooDeep);
        assert_eq!(parse(&deep, false, MAX_TREE_DEPTH).unwrap_err(), XmlError::TooDeep);
    }
}

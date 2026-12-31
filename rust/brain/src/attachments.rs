//! Reads files the user dropped in, so the model needs no file tools of its own.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use fuse_contracts::{Cancel, Fail, Outcome};
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;
use serde_json::{Value, json};

use crate::text::length;

/// 5 MB once in Base64.
pub const MAX_IMAGE_BYTES: usize = 3_700_000;
const MAX_PDF_BYTES: usize = 20_000_000;
/// About 100 thousand tokens. Longer files are refused, never cut silently.
pub const MAX_CHARACTERS: usize = 300_000;
/// Formatting makes a Word file's XML far longer than its text. This only stops a file that unpacks to fill memory.
const MAX_WORD_XML: usize = 30_000_000;

const IMAGES: [(&str, &str); 5] =
    [("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("webp", "image/webp"), ("gif", "image/gif")];
const TEXT_FILES: [&str; 15] = ["txt", "md", "csv", "tsv", "json", "srt", "vtt", "html", "htm", "xml", "svg", "css", "log", "yaml", "yml"];

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

fn image_type(kind: &str) -> Option<&'static str> {
    IMAGES.iter().find(|(name, _)| *name == kind).map(|(_, media_type)| *media_type)
}

pub fn is_picture(path: &Path) -> bool {
    image_type(&extension(path)).is_some()
}

pub fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

pub fn image_block(media_type: &str, bytes: &[u8]) -> Value {
    json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": BASE64_STANDARD.encode(bytes) } })
}

/// Why a file cannot be used: with words for the user, or because it does not open.
enum Problem {
    Fail(Fail),
    Damaged(String),
}

impl From<Fail> for Problem {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}
impl From<io::Error> for Problem {
    fn from(e: io::Error) -> Self {
        Self::Damaged(e.to_string())
    }
}

/// Content blocks for the message. Text is wrapped in the fence, so it reads as data.
pub fn read(paths: &[PathBuf], fence: &str, cancel: &Cancel) -> Outcome<Vec<Value>> {
    let mut blocks = vec![];
    let mut characters = 0;
    for path in paths {
        cancel.check()?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        read_one(path, &name, fence, &mut characters, &mut blocks, cancel).map_err(|problem| match problem {
            Problem::Fail(fail) => fail,
            Problem::Damaged(detail) => {
                Fail::new(format!("Couldn't open \"{name}\". Check that it still exists and isn't locked by another app."), detail)
            }
        })?;
    }
    Ok(blocks)
}

fn read_one(path: &Path, name: &str, fence: &str, characters: &mut usize, blocks: &mut Vec<Value>, cancel: &Cancel) -> Result<(), Problem> {
    let kind = extension(path);
    if let Some(media_type) = image_type(&kind) {
        let bytes = read_limited(path, name, MAX_IMAGE_BYTES)?;
        blocks.push(text_block(&format!("<{fence} kind=\"attached image\" name=\"{name}\"/>")));
        blocks.push(image_block(media_type, &bytes));
        return Ok(());
    }
    if kind == "pdf" {
        let data = BASE64_STANDARD.encode(read_limited(path, name, MAX_PDF_BYTES)?);
        let source = json!({ "type": "base64", "media_type": "application/pdf", "data": data });
        blocks.push(json!({ "type": "document", "title": name, "source": source }));
        return Ok(());
    }
    let text = if kind == "docx" {
        read_word(File::open(path)?, name, cancel)?
    } else if TEXT_FILES.contains(&kind.as_str()) {
        if fs::metadata(path)?.len() > MAX_CHARACTERS as u64 * 4 {
            return Err(too_long(name).into());
        }
        decode(&fs::read(path)?)
    } else {
        return Err(Fail::new(
            format!("Fuse can't read this type of file: \"{name}\". Save it as PDF, DOCX, TXT or an image."),
            format!("Unsupported attachment type .{kind}"),
        )
        .into());
    };
    *characters += length(&text);
    if *characters > MAX_CHARACTERS {
        return Err(too_long(name).into());
    }
    blocks.push(text_block(&format!("<{fence} kind=\"attached file\" name=\"{name}\">\n{text}\n</{fence}>")));
    Ok(())
}

fn too_long(name: &str) -> Fail {
    Fail::new(
        format!("\"{name}\" is too long to read at once. Split the file and try again."),
        format!("Attachments exceed {MAX_CHARACTERS} characters"),
    )
}

fn read_limited(path: &Path, name: &str, limit: usize) -> Result<Vec<u8>, Problem> {
    if fs::metadata(path)?.len() > limit as u64 {
        return Err(Fail::new(
            format!("\"{name}\" is too large. The limit is {} MB.", limit as f64 / 1e6),
            format!("Attachment over {limit} bytes"),
        )
        .into());
    }
    Ok(fs::read(path)?)
}

/// UTF-8, or what the mark at the start says.
fn decode(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().map(|pair| read(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into(),
    }
}

/// Stops with an error after this many characters of UTF-8, or when the work is called off: one endless word would otherwise be read
/// whole before anybody looks.
struct Limited<'a, R> {
    from: R,
    left: usize,
    /// Bytes that only go on with a character belong to one that was counted, at most three to each. More than that is not text.
    owed: usize,
    cancel: &'a Cancel,
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other("Called off."));
        }
        let read = self.from.read(buffer)?;
        let too_much = || io::Error::other("The document unpacks to too much.");
        // Every character has exactly one byte that does not start with 10.
        let characters = buffer[..read].iter().filter(|b| **b & 0xC0 != 0x80).count();
        self.left = self.left.checked_sub(characters).ok_or_else(too_much)?;
        self.owed = (self.owed + 3 * characters).checked_sub(read - characters).ok_or_else(too_much)?;
        Ok(read)
    }
}

/// Reads as a stream and stops at the limit, so no document can fill memory.
fn read_word(file: File, name: &str, cancel: &Cancel) -> Result<String, Problem> {
    let damaged = |e: &dyn ToString| Problem::Damaged(e.to_string());
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| damaged(&e))?;
    let document = zip.by_name("word/document.xml").map_err(|_| damaged(&"No word/document.xml in the file."))?;
    let mut xml = NsReader::from_reader(BufReader::new(Limited { from: document, left: MAX_WORD_XML, owed: 0, cancel }));
    let mut reading = Word::default();
    let mut buffer = vec![];
    loop {
        cancel.check()?;
        buffer.clear();
        let (namespace, event) = xml.read_resolved_event_into(&mut buffer).map_err(|e| match cancel.check() {
            Ok(()) => damaged(&e),
            Err(fail) => fail.into(),
        })?;
        let is_word = namespace == ResolveResult::Bound(Namespace("http://schemas.openxmlformats.org/wordprocessingml/2006/main"));
        let is_compatibility = namespace == ResolveResult::Bound(Namespace("http://schemas.openxmlformats.org/markup-compatibility/2006"));
        match event {
            // Passed over, but still counted, to find where it ends.
            Event::Start(_) if reading.skipped.is_some() => reading.depth += 1,
            Event::Empty(_) if reading.skipped.is_some() => {}
            Event::End(_) if reading.skipped.is_some() => {
                reading.depth = reading.depth.saturating_sub(1);
                if reading.skipped == Some(reading.depth) {
                    reading.skipped = None;
                }
            }
            Event::Start(element) => {
                if is_compatibility {
                    reading.open_choice(&element);
                }
                reading.depth += 1;
                reading.open(&element, is_word, false);
            }
            Event::Empty(element) => reading.open(&element, is_word, true),
            Event::End(element) => {
                reading.depth = reading.depth.saturating_sub(1);
                reading.is_in_text = false;
                if is_word && element.local_name().as_ref() == "p" {
                    reading.end_line();
                }
                if is_compatibility && element.local_name().as_ref() == "AlternateContent" {
                    reading.pairs.pop();
                }
            }
            Event::Text(text) if reading.is_in_text => reading.add(&text.xml10_content()),
            Event::CData(text) if reading.is_in_text => reading.add(&text.xml10_content()),
            Event::GeneralRef(reference) => {
                let c = character(&reference).ok_or_else(|| damaged(&"An unknown entity."))?;
                if reading.is_in_text {
                    reading.add(c.encode_utf8(&mut [0; 4]));
                }
            }
            // It could define entities that grow without end.
            Event::DocType(_) => return Err(damaged(&"A document type is not allowed.")),
            Event::Eof if reading.depth > 0 => return Err(damaged(&"The document ends too early.")),
            Event::Eof => return Ok(reading.text),
            _ => {}
        }
        if reading.length > MAX_CHARACTERS {
            return Err(too_long(name).into());
        }
    }
}

/// What is read of a Word document so far.
#[derive(Default)]
struct Word {
    text: String,
    length: usize,
    depth: usize,
    is_in_text: bool,
    /// How long the text was where each open pair began. Word writes some things twice, for example a text box: as a Choice, and as a
    /// Fallback for older programs. The Fallback is read only where the Choice had no text.
    pairs: Vec<usize>,
    /// The depth of the Fallback being passed over.
    skipped: Option<usize>,
}

impl Word {
    fn add(&mut self, text: &str) {
        self.length += length(text);
        self.text.push_str(text);
    }

    fn end_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.add("\n");
        }
    }

    fn open_choice(&mut self, element: &BytesStart) {
        match element.local_name().as_ref() {
            "AlternateContent" => self.pairs.push(self.length),
            "Fallback" if self.pairs.last().is_some_and(|began| self.length > *began) => self.skipped = Some(self.depth),
            _ => {}
        }
    }

    fn open(&mut self, element: &BytesStart, is_word: bool, is_empty: bool) {
        let name = element.local_name();
        self.is_in_text = is_word && !is_empty && name.as_ref() == "t";
        match name.as_ref() {
            // Also at the start: a text box nests paragraphs inside a paragraph.
            "p" if is_word => self.end_line(),
            "tab" if is_word => self.add("\t"),
            "br" if is_word => self.add("\n"),
            _ => {}
        }
    }
}

/// What `&#233;` or `&amp;` stands for.
fn character(reference: &BytesRef) -> Option<char> {
    if let Some(c) = reference.resolve_char_ref().ok()? {
        return Some(c);
    }
    [("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\'')]
        .into_iter()
        .find(|(name, _)| *name == &**reference)
        .map(|(_, c)| c)
}

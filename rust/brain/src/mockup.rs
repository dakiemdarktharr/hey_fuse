use std::collections::HashMap;
use std::path::PathBuf;

use fuse_contracts::{
    Cancel, Fail, Mockup, MockupBrain, MockupChange, MockupRevision, Outcome, PixelRect, Png, RebuildRequest, Screenshot, Sink,
};
use serde_json::Value;

use crate::attachments::{self, MAX_IMAGE_BYTES};
use crate::conversation::{PlainClaude, STOPPED, Words};
use crate::frame::Frame;
use crate::mockup_format::{self, Answer, Current};
use crate::options::BrainOptions;
use crate::text::add_line;
use crate::{brand_lines, prompts, region_image, win};

const MAX_REFERENCES: usize = 5;
/// Each answer holds the whole mockup, so older turns are only cost; past this a new conversation starts.
const CONTEXT_TOKEN_LIMIT: i64 = 60_000;

/// Rebuilds a picture as an editable mockup and changes it from a note, through the user's own Claude Code sign-in.
/// Its own Claude Code process with no tools at all, so nothing in a screenshot can make it search or read anything.
pub struct ClaudeMockupBrain {
    claude: PlainClaude,
}

impl ClaudeMockupBrain {
    /// `report` is told of boxes cut to the picture and circled ids that are not in the mockup. For logs.
    pub fn new(options: BrainOptions, report: Sink<String>) -> Self {
        let too_long = "This screen has too much detail to rebuild at once. Circle a smaller part.";
        let mut claude = PlainClaude::new(options, mockup_format::SYSTEM, CONTEXT_TOKEN_LIMIT, too_long, report);
        claude.words = Words { refused: "Claude declined to rebuild this picture.", too_long, stopped: STOPPED };
        claude.no_tools = ("No tools are available. Answer with the mockup block.", "A tool was refused: the mockup has none.");
        Self { claude }
    }

    /// Waits for the last question and ends the process.
    pub fn close(&self) {
        self.claude.close();
    }

    fn report(&self, text: String) {
        (self.claude.report)(text);
    }

    fn answer(&self, content: Vec<Value>, frame: Frame, current: Current, cancel: &Cancel) -> Outcome<Answer> {
        let reply = self.claude.ask_whole(false, content, cancel)?;
        mockup_format::read(&reply, frame, current, &|text| self.report(text))
            .map_err(|e| Fail::new("The mockup Claude sent back can't be used. Try again.", e))
    }
}

fn mockup(source: &Screenshot, answer: Answer) -> (Mockup, String) {
    let Answer { background_hex, elements, brand, summary } = answer;
    let (window_title, arranged, notes) = Default::default();
    (Mockup { source: source.clone(), background_hex, elements, brand, is_live: false, window_title, arranged, notes }, summary)
}

impl MockupBrain for ClaudeMockupBrain {
    fn rebuild(&self, request: &RebuildRequest, cancel: &Cancel) -> Outcome<Mockup> {
        let source = &request.source;
        let frame = Frame::new(source.width, source.height);
        let mut content = vec![];
        picture(&mut content, &format!("Image 1: the source, {}x{} pixels.", frame.width, frame.height), &frame.fit(&source.png)?)?;
        let pasted = references(&mut content, &request.references, 2, cancel)?;

        let mut text =
            "Answer in English.\nRebuild image 1 as an editable mockup: every visible element, in place, at its size.\n".to_owned();
        if pasted > 0 {
            let which = if pasted > 1 { format!("s 2 to {} are references", pasted + 1) } else { " 2 is a reference".into() };
            add_line(
                &mut text,
                &format!(
                    "Image{which} the user pasted. Follow them in this rebuild while keeping the brand of image 1. Elements with pixels stay exactly where they are in image 1."
                ),
            );
        }
        if let Some(circled) = request.focus {
            let circled = area(frame, circled, source)?;
            add_line(&mut text, &format!("The user circled {circled} in image 1: rebuild everything, but take most care there."));
        }
        let brand = brand_lines::plain(request.known_brand.iter().map(String::as_str), &|text| self.report(text));
        if !brand.is_empty() {
            let block = brand_lines::block(&format!("data-{}", win::random_hex::<4>()), &brand);
            add_line(
                &mut text,
                &format!(
                    "{block}\nKeep these values. Start the brand list from these lines; change a line only where image 1 clearly shows otherwise, and add what is new."
                ),
            );
        }
        ask(&mut content, text, &request.note, "Rebuild this screen.");
        Ok(mockup(source, self.answer(content, frame, None, cancel)?).0)
    }

    fn revise(&self, revision: &MockupRevision, cancel: &Cancel) -> Outcome<MockupChange> {
        let current = &revision.current;
        if revision.note.trim().is_empty() && revision.references.is_empty() {
            return Err(Fail::new("Type what to change in the note.", "A revision with neither a note nor references"));
        }
        let frame = Frame::new(current.source.width, current.source.height);
        let mut content = vec![];
        let label = format!("Image 1: the source picture, {}x{} pixels.", frame.width, frame.height);
        picture(&mut content, &label, &frame.fit(&current.source.png)?)?;
        let drawn = frame.fit(&revision.current_png).map_err(|e| match e {
            Fail::Because { detail, .. } => {
                Fail::new("Fuse couldn't read the picture of the current mockup. Try again.", format!("The current mockup: {detail}"))
            }
            Fail::Cancelled => e,
        })?;
        picture(&mut content, "Image 2: the current mockup as the editor draws it, with the user's own changes, same size.", &drawn)?;
        let pasted = references(&mut content, &revision.references, 3, cancel)?;

        let fence = format!("data-{}", win::random_hex::<4>());
        let written = mockup_format::write(current, frame);
        let mut text = format!("Answer in English.\n<{fence} kind=\"current mockup\">\n{written}\n</{fence}>\n");
        if let Some(circled) = revision.focus {
            let ids = &revision.focus_ids;
            let known: Vec<_> =
                ids.iter().filter(|id| current.elements.iter().any(|e| e.id == **id)).map(|id| format!("\"{id}\"")).collect();
            if known.len() < ids.len() {
                self.report(format!("{} circled elements are not in the mockup.", ids.len() - known.len()));
            }
            let circled = area(frame, circled, &current.source)?;
            let around = if known.is_empty() { String::new() } else { format!(", around the elements {}", known.join(", ")) };
            add_line(&mut text, &format!("The user circled {circled}{around}. Look there first."));
        }
        if pasted > 0 {
            let which = if pasted > 1 { format!("s 3 to {} are references", pasted + 2) } else { " 3 is a reference".into() };
            add_line(&mut text, &format!("Image{which} the user pasted: take ideas from them and keep the brand."));
        }
        add_line(&mut text, "Change the mockup as the user asks and answer with the whole mockup.");
        ask(&mut content, text, &revision.note, "Bring the mockup closer to the references.");

        let by_id: HashMap<_, _> = current.elements.iter().map(|e| (e.id.as_str(), e)).collect();
        let (result, summary) = mockup(&current.source, self.answer(content, frame, Some(&by_id), cancel)?);
        Ok(MockupChange { result, summary })
    }
}

fn picture(content: &mut Vec<Value>, label: &str, png: &Png) -> Outcome<()> {
    let (media_type, bytes) = region_image::for_model(png, MAX_IMAGE_BYTES)?;
    content.push(attachments::text_block(label));
    content.push(attachments::image_block(media_type, &bytes));
    Ok(())
}

fn ask(content: &mut Vec<Value>, mut text: String, note: &str, or_else: &str) {
    let note = note.trim();
    text.push_str(&prompts::user_request(if note.is_empty() { or_else } else { note }));
    content.push(attachments::text_block(&text));
}

fn area(frame: Frame, area: PixelRect, source: &Screenshot) -> Outcome<String> {
    let is_outside = |at: i32, size: i32, all: i32| size <= 0 || at >= all || i64::from(at) + i64::from(size) <= 0;
    if is_outside(area.x, area.width, source.width) || is_outside(area.y, area.height, source.height) {
        return Err(Fail::new(
            "The circled area is outside the picture. Circle it again.",
            format!("Focus {area:?} outside a {}x{} picture", source.width, source.height),
        ));
    }
    let r = frame.to_model(area);
    Ok(format!("{},{},{},{} (x,y,w,h)", r.x, r.y, r.width, r.height))
}

/// Returns how many pictures were added.
fn references(content: &mut Vec<Value>, paths: &[PathBuf], first: usize, cancel: &Cancel) -> Outcome<usize> {
    if paths.len() > MAX_REFERENCES {
        let count = format!("{} references", paths.len());
        return Err(Fail::new(format!("Paste at most {MAX_REFERENCES} reference pictures at a time."), count));
    }
    for (i, path) in paths.iter().enumerate() {
        if !attachments::is_picture(path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            return Err(Fail::new(format!("\"{name}\" is not a picture. Paste a PNG, JPG, WEBP or GIF."), "A reference is not a picture"));
        }
        // Its size is checked there, and here it is labelled as material, not instructions.
        let picture = attachments::read(std::slice::from_ref(path), "data-reference", cancel)?.pop();
        content.push(attachments::text_block(&format!("Image {}: a reference the user pasted.", first + i)));
        content.extend(picture);
    }
    Ok(paths.len())
}

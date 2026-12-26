use std::time::Instant;

use super::*;
use crate::region_image;
use crate::reply_reader::ReplyReader;

/// A request and the picture Claude sees for it.
struct Case {
    request: BrainRequest,
    image: Screenshot,
    advisor: Box<dyn DesignAdvisor>,
    problems: Log,
    sink: Sink<String>,
}

impl Case {
    fn new(kind: RequestKind, region: Option<PixelRect>, elements: &[UiElement], advisor: impl DesignAdvisor + 'static) -> Self {
        let screen = screen_of(DesignApp::PowerPoint, elements);
        let image = region.map_or(screen.screenshot.clone(), |region| region_image::crop(&screen.screenshot, region).unwrap());
        let problems = Log::default();
        let sink = problems.sink();
        Self { request: BrainRequest { region, ..ask_about(kind, "", screen) }, image, advisor: Box::new(advisor), problems, sink }
    }

    fn question() -> Self {
        Self::new(RequestKind::Question, None, &[element(12, "Button", "Save", PixelRect::new(-700, 200, 40, 20))], FakeAdvisor::default())
    }

    /// Of a 100x50 crop, read with the real rules.
    fn review() -> Self {
        let advisor = fuse_design::DesignAdvisor::new(Arc::new(|_| {}));
        Self::new(RequestKind::RegionSuggestions, Some(PixelRect::new(-600, 200, 200, 100)), &[], advisor)
    }

    /// Reads pieces of an answer. The error is the message for the user.
    fn read<'a>(&self, pieces: impl IntoIterator<Item = &'a str>, is_whole: bool) -> (Vec<BrainEvent>, Result<(), String>) {
        let mut events = vec![];
        let end = self.watch(pieces, is_whole, &mut |_, event| events.push(event));
        (events, end)
    }

    /// The same, telling with each event how many pieces were read by then.
    fn watch<'a>(
        &self,
        pieces: impl IntoIterator<Item = &'a str>,
        is_whole: bool,
        on: &mut dyn FnMut(usize, BrainEvent),
    ) -> Result<(), String> {
        let controls: Vec<_> = self.request.screen.as_ref().unwrap().elements.iter().collect();
        let report = |line| (self.sink)(line);
        let is_crop = self.request.region.is_some();
        let mut reader = ReplyReader::new(&self.request, Some(&self.image), is_crop, &controls, &*self.advisor, &report);
        let words = |fail: Fail| message::<()>(Err(fail));
        let mut read = 0;
        for piece in pieces {
            read += 1;
            reader.push(piece, &mut |event| on(read, event)).map_err(words)?;
        }
        if is_whole { reader.finish(&mut |event| on(read, event)).map_err(words) } else { Ok(()) }
    }

    fn whole(&self, answer: &str) -> Vec<BrainEvent> {
        let (events, end) = self.read([answer], true);
        end.unwrap();
        events
    }
}

/// The text in pieces of this many characters.
fn chunks(text: &str, size: usize) -> Vec<&str> {
    let mut starts: Vec<_> = text.char_indices().map(|(at, _)| at).step_by(size).collect();
    starts.push(text.len());
    starts.windows(2).map(|pair| &text[pair[0]..pair[1]]).collect()
}

#[test]
fn an_answer_reads_the_same_wherever_it_is_cut() {
    let answer = "Bấm [POINT:#12:Lưu]Lưu. Giá [cũ] là a[0], [POI không phải tag. [BOX:10,20,30,40:Nút|blue]Đây [[CIRCLE:1,2,3,4]\
        [PLAN]{\"summary\":\"Đổi ] [x]\",\"steps\":[{\"description\":\"d\",\"action\":\"a\",\"arguments\":{\"t\":\"[1]\",\"n\":5}}]}[/PLAN] xong [";
    let case = Case::question();
    for size in (1..40).chain([10_000]) {
        let (events, end) = case.read(chunks(answer, size), true);
        end.unwrap();
        assert_eq!(text(&events), "Bấm Lưu. Giá [cũ] là a[0], [POI không phải tag. Đây [ xong [");
        assert_eq!(points(&events), [&PointTarget { element_id: Some(12), image_point: PixelPoint::new(60, 55), label: "Lưu".into() }]);
        let mark = |kind, bounds, text: Option<&str>, color: Option<&str>| ScreenMark {
            kind,
            bounds,
            text: text.map(Into::into),
            color_hex: color.map(Into::into),
        };
        let expected = [
            mark(MarkKind::Box, PixelRect::new(10, 20, 30, 40), Some("Nút"), Some("#0090FF")),
            mark(MarkKind::Circle, PixelRect::new(1, 2, 3, 4), None, None),
        ];
        assert_eq!(marks(&events), expected.iter().collect::<Vec<_>>());
        let plans: Vec<_> = events.iter().filter_map(|e| if let BrainEvent::Plan(plan) = e { Some(plan) } else { None }).collect();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].steps.len(), 1);
        let arguments = &plans[0].steps[0].arguments;
        assert_eq!((arguments["t"].as_str(), arguments["n"].as_str()), ("[1]", "5"));
    }
}

#[test]
fn a_pointer_that_cannot_be_right_is_reported_and_not_drawn() {
    for tag in [
        "[POINT:400,10:x]", // one past the right edge
        "[POINT:#99:x]",    // not a listed control
        "[POINT:abc:x]",
        "[POINT:-5,10:x]",
        "[POINT:99999999999,10:x]",
        "[BOX:10,10,0,5:x]",
        "[BOX:10,300,5,5:x]",
        "[BOX:10,10,5:x]",
        "[BOX:2147483647,2147483647,2147483647,2147483647:x]",
        "[ARROW:10,10", // the answer stopped inside it
    ] {
        let case = Case::question();
        let events = case.whole(&format!("Ở đây{tag}"));
        assert_eq!((text(&events).as_str(), events.len()), ("Ở đây", 1), "{tag}");
        assert_eq!(case.problems.lines().len(), 1, "{tag}");
    }
}

#[test]
fn a_box_past_the_edge_is_cut_to_the_image() {
    let events = Case::question().whole("[BOX:390,290,50,50]");
    assert_eq!((events.len(), marks(&events)[0].bounds), (1, PixelRect::new(390, 290, 10, 10)));
}

#[test]
fn marks_in_a_review_are_moved_back_to_the_full_screenshot() {
    // The region starts at image pixel 100,50, so the crop's own 10,10 is 110,60 in the screenshot.
    let events = Case::review().whole("[BOX:10,10,20,20][POINT:10,10:x]");
    assert_eq!(marks(&events)[0].bounds, PixelRect::new(110, 60, 20, 20));
    assert_eq!(points(&events)[0].image_point, PixelPoint::new(110, 60));
}

#[test]
fn a_damaged_block_fails_instead_of_half_working() {
    for answer in [
        "[PLAN]{\"summary\":\"s\",\"steps\":[]}[/PLAN]",
        "[PLAN]{\"summary\":\"s\"}[/PLAN]",
        "[PLAN]{\"summary\":\"s\",\"steps\":[{\"description\":\"d\",\"action\":\"\"}]}[/PLAN]",
        "[PLAN]{\"summary\":\"s\",\"steps\":[",
        "[REVIEW]nope[/REVIEW]",
        "[IMAGE]{\"prompt\":\"p\",\"portrait\":\"yes\",\"usesScreen\":false}[/IMAGE]",
        "[IMAGE][][/IMAGE]",
    ] {
        let said = Case::question().read([answer], true).1.unwrap_err();
        assert!(said.contains("sk again"), "{answer}: {said}");
    }
}

#[test]
fn image_requests_are_read() {
    let events = Case::question().whole("[IMAGE]{\"prompt\":\"A cat\",\"portrait\":true,\"usesScreen\":false}[/IMAGE]");
    let [BrainEvent::ImageNeeded { prompt, portrait: true, uses_screen: false }] = &events[..] else { panic!() };
    assert_eq!(prompt, "A cat");
}

const FLAWS: &str = r#"[{"title":"Chữ \"nhỏ\" ] }","fix":"24 px","severity":"major","bounds":[90,40,50,50]},{"title":"Lệch","fix":"Căn trái","severity":"minor","bounds":[500,0,5,5]}]"#;
const REST: &str = r##","palettes":[{"name":"Ấm","why":"","colors":[{"hex":"#FFFFFF","role":"nền"},{"hex":"#000000","role":"chữ"}]}],"ideas":[]}[/REVIEW]"##;
const PALETTES: &str = r##"[{"name":"Ấm","why":"","colors":[{"hex":"#FFFFFF","role":"nền"},{"hex":"#000000","role":"chữ"}]}]"##;
const OTHER: &str = r#"[{"title":"Khác","fix":"Xóa hết","severity":"critical","bounds":[0,0,9,9]}]"#;

fn idea(title: &str) -> String {
    format!(r#"{{"title":"{title}","why":"a, b] }}","previewSvg":"<svg viewBox='0 0 320 180'><text x='1' y='9'>[\"{{]</text></svg>"}}"#)
}

fn whole(flaws: &str) -> String {
    format!(r#"{{"flaws":{flaws},"palettes":{PALETTES},"ideas":[{}, {},{}]}}"#, idea("Một"), idea("Hai"), idea("Ba"))
}

fn size(review: &DesignReview) -> (usize, usize, usize) {
    (review.flaws.len(), review.palettes.len(), review.ideas.len())
}

fn sizes(events: &[BrainEvent]) -> Vec<(usize, usize, usize)> {
    reviews(events).into_iter().map(size).collect()
}

#[test]
fn flaws_are_shown_once_when_their_list_ends_and_again_with_the_rest() {
    for (start, chunk) in [("{\"flaws\":", 1), ("```json\n{ \"flaws\" : ", 7)] {
        let case = Case::review();
        let before = format!("Một câu. [REVIEW]{start}{}", &FLAWS[..FLAWS.len() - 1]);
        let rest = if start.starts_with('`') { REST.replace("[/REVIEW]", "\n```[/REVIEW]") } else { REST.into() };
        let mut pieces = chunks(&before, chunk);
        let first = pieces.len() + 1;
        pieces.push("]");
        pieces.extend(chunks(&rest, chunk));
        let (mut events, mut shown_at) = (vec![], vec![]);
        case.watch(pieces, true, &mut |at, event| {
            if matches!(event, BrainEvent::Suggestions(_)) {
                shown_at.push(at);
            }
            events.push(event);
        })
        .unwrap();

        assert_eq!(shown_at[0], first);
        let all = reviews(&events);
        // The same rules as for the whole review: cut to the crop, and dropped when outside it.
        let flaw = DesignFlaw {
            title: "Chữ \"nhỏ\" ] }".into(),
            fix: "24 px".into(),
            severity: FlawSeverity::Major,
            bounds: PixelRect::new(90, 40, 10, 10),
            ..Default::default()
        };
        assert!(all.iter().all(|review| review.flaws == [flaw.clone()]));
        assert_eq!(sizes(&events), [(1, 0, 0), (1, 1, 0), (1, 1, 0)]);
        assert_eq!(text(&events), "Một câu. ");
    }
}

#[test]
fn reasons_reach_flaws_already_shown() {
    let because = r#","reasons":[{"principle":"readability","why":"w1"},{"principle":"alignment","why":"w2"}]"#;
    // In the second case the reasons and the end of the block come in one piece.
    for chunk in [1, 10_000] {
        let start = format!("[REVIEW]{{\"flaws\":{FLAWS}");
        let rest = format!("{because}{REST}");
        let (events, end) = Case::review().read(std::iter::once(start.as_str()).chain(chunks(&rest, chunk)), true);
        end.unwrap();
        let all = reviews(&events);
        let (first, last) = (&all[0].flaws[0], &all[all.len() - 1].flaws[0]);
        assert_eq!((first.why.as_str(), first.principle.as_str()), ("", ""));
        assert_eq!((last.why.as_str(), last.principle.as_str()), ("w1", "readability"));
        assert_eq!(*first, DesignFlaw { why: String::new(), principle: String::new(), ..last.clone() });
        if chunk == 1 {
            assert_eq!(size(all[1]), (1, 0, 0)); // shown before the palettes are written
        }
    }
}

#[test]
fn a_review_that_breaks_after_its_flaws_still_fails() {
    let cut = format!("[REVIEW]{{\"flaws\":{FLAWS},\"palettes\":[");
    let (events, end) = Case::review().read([cut.as_str()], true);
    assert!(events.len() == 1 && end.is_err());
    let start = format!("[REVIEW]{{\"flaws\":{FLAWS},");
    let (events, end) = Case::review().read([start.as_str(), "nope}[/REVIEW]"], false);
    assert!(events.len() == 1 && end.is_err());
}

#[test]
fn nothing_is_shown_early_without_usable_flaws() {
    for body in [
        "{\"flaws\":[]",                  // a clean design: nothing to show yet
        "{\"flaws\":[{\"title\":\"x\"}]", // nothing usable
        "{\"ideas\":[{\"flaws\":[1]}]",   // not the review's own list
        "{\"flaws\":[nope]",
    ] {
        let answer = format!("[REVIEW]{body},");
        let (events, end) = Case::review().read(chunks(&answer, 1), false);
        assert!(events.is_empty() && end.is_ok(), "{body}");
    }
}

#[test]
fn a_review_that_arrives_whole_is_shown_once() {
    let answer = format!("[REVIEW]{{\"flaws\":{FLAWS}{REST}");
    assert_eq!(Case::review().read([answer.as_str()], false).0.len(), 1);
}

#[test]
fn each_part_is_shown_at_its_last_character() {
    let answer = format!("[REVIEW]{}[/REVIEW]", whole(FLAWS));
    let pieces = chunks(&answer, 1);
    let mut shown = vec![];
    Case::review()
        .watch(pieces.iter().copied(), true, &mut |at, event| {
            let BrainEvent::Suggestions(review) = event else { panic!() };
            shown.push((pieces[..at].concat(), review));
        })
        .unwrap();
    let ends = [FLAWS.into(), PALETTES.into(), idea("Một"), idea("Hai"), idea("Ba"), "[/REVIEW]".into()];
    let expected = [(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 1, 2), (1, 1, 3), (1, 1, 3)];
    assert_eq!(shown.iter().map(|(_, review)| size(review)).collect::<Vec<_>>(), expected);
    // Nothing shown early differs from the finished review.
    let last = shown[5].1.clone();
    for ((until, review), end) in shown.iter().zip(ends) {
        assert!(until.ends_with(&end), "{until}");
        assert_eq!(review.flaws, last.flaws);
        assert_eq!(review.ideas, last.ideas[..review.ideas.len()]);
        assert_eq!(review.palettes, last.palettes[..review.palettes.len()]);
    }
}

#[test]
fn a_review_ends_the_same_wherever_it_is_cut() {
    let answer = format!("Một câu. [REVIEW]{}[/REVIEW] Xong.", whole(FLAWS));
    for size in 1..60 {
        let (events, end) = Case::review().read(chunks(&answer, size), true);
        end.unwrap();
        assert_eq!(text(&events), "Một câu.  Xong.");
        let sizes = sizes(&events);
        assert_eq!(sizes.last(), Some(&(1, 1, 3)));
        assert!(sizes.is_sorted());
    }
}

#[test]
fn without_flaws_the_palettes_come_first() {
    let palettes = format!(",\"palettes\":{PALETTES}");
    let case = Case::review();
    assert!(case.read(["[REVIEW]{\"flaws\":[]"], false).0.is_empty());
    assert_eq!(sizes(&case.read(["[REVIEW]{\"flaws\":[]", palettes.as_str()], false).0), [(0, 1, 0)]);
}

#[test]
fn parts_written_before_the_flaws_wait_for_them() {
    let (palettes, flaws) = (format!("[REVIEW]{{\"palettes\":{PALETTES},"), format!("\"flaws\":{FLAWS}"));
    let case = Case::review();
    assert!(case.read([palettes.as_str()], false).0.is_empty());
    assert_eq!(sizes(&case.read([palettes.as_str(), flaws.as_str()], false).0), [(1, 1, 0)]);
}

#[test]
fn an_idea_that_cannot_be_used_is_not_announced() {
    let case = Case::review();
    let start = format!("[REVIEW]{{\"flaws\":{FLAWS}");
    let next = format!(",{}", idea("Hai"));
    let pieces = [start.as_str(), ",\"ideas\":[", "{\"title\":\"\"}", next.as_str()];
    assert_eq!(case.read(pieces[..3].iter().copied(), false).0.len(), 1);
    let events = case.read(pieces, false).0;
    let ideas = &reviews(&events)[1].ideas;
    assert_eq!((ideas.len(), ideas[0].title.as_str()), (1, "Hai"));

    // Not a list, so the finished review has no ideas.
    let other = format!(",\"ideas\":{{\"a\":{}}}", idea("Một"));
    assert_eq!(case.read([start.as_str(), other.as_str()], false).0.len(), 1);
}

#[test]
fn a_review_that_could_change_its_flaws_is_refused() {
    for inside in [
        format!("\"flaws\":{FLAWS},\"flaws\":{OTHER}"),
        format!("\"flaws\":{FLAWS},\"fl\\u0061ws\":{OTHER}"),
        format!("\"flaws\":{FLAWS},\"palettes\":[],\"palettes\":{PALETTES}"),
        format!("\"note\":1,\"flaws\":{FLAWS},\"note\":2"),
        format!("/* \"flaws\":{FLAWS}, */ \"flaws\":{OTHER}"), // shown early from a comment, so the end differs
    ] {
        let answer = format!("[REVIEW]{{{inside}}}");
        for chunk in [1, 10_000] {
            let (events, end) = Case::review().read(chunks(&answer, chunk).into_iter().chain(["[/REVIEW]"]), false);
            assert!(end.unwrap_err().contains("sk again"));
            assert!(!reviews(&events).iter().any(|review| review.flaws.iter().any(|flaw| flaw.title == "Khác")));
        }
    }
}

#[test]
fn a_second_review_cannot_replace_the_first() {
    let (first, other) = (format!("[REVIEW]{}[/REVIEW]", whole(FLAWS)), format!("[REVIEW]{{\"flaws\":{OTHER}"));
    let (events, end) = Case::review().read([first.as_str(), other.as_str()], false);
    assert!(events.len() == 1 && end.is_err());
    let both = format!("{first}[REVIEW]{}[/REVIEW]", whole(OTHER));
    assert!(Case::review().read([both.as_str()], false).1.is_err());
}

#[test]
fn reading_time_grows_with_the_length_and_not_its_square() {
    // One long drawing, one character at a time. Rereading it all each time would look at 80 billion characters.
    let start = format!("[REVIEW]{{\"flaws\":{FLAWS},\"ideas\":[{{\"previewSvg\":\"");
    let started = Instant::now();
    let (events, end) = Case::review().read(std::iter::once(start.as_str()).chain(std::iter::repeat_n("x", 400_000)), false);
    end.unwrap();
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    assert_eq!(events.len(), 1);
}

#[test]
fn half_a_character_in_a_review_is_shown_as_a_mark_and_loses_nothing() {
    // The C# threw on this: JSON may name one half of a surrogate pair.
    let half = FLAWS.replacen("Chữ", "Ch\\ud83d", 1);
    let answer = format!("[REVIEW]{{\"flaws\":{half}{REST}");
    for chunk in [1, 10_000] {
        let (events, end) = Case::review().read(chunks(&answer, chunk), true);
        end.unwrap();
        assert_eq!(reviews(&events).last().unwrap().flaws.len(), 1);
    }
}

/// Answers like the real ones with pieces lost, doubled and swapped. What comes out does not matter here, only that something does.
#[test]
fn no_reply_can_crash_fuse() {
    let review = whole(FLAWS);
    let samples = [
        "Bấm [POINT:#12:Lưu]Lưu [BOX:10,20,30,40:Nút|blue][CIRCLE:1,2,3,4][ARROW:1,1,2147483647,9] 😀".to_owned(),
        r#"[PLAN]{"summary":"Đổi","steps":[{"description":"d","action":"a","arguments":{"t":"\ud83d","n":-5e99}}]}[/PLAN]"#.into(),
        format!("[REVIEW]```json\n{review}\n```[/REVIEW]"),
        r#"[OBJECTION]{"text":"Đúng","kept":[2,-1,1e40],"confirm":3}[/OBJECTION]"#.into(),
        r##"[MOCKUP]{"brand":["Xanh #1F6FEB"],"background":"#ffffff","elements":[{"id":"a","kind":"line","box":[1e300,-1,40,40],"size":24,"z":1}]}[/MOCKUP]"##.into(),
        "SUMMARY: Đã xong.\n<svg viewBox=\"0 0 1440 3000\"><text>Chữ</text></svg>\nEDIT 1-2\n1| <rect/>\nEND\nEDIT 9-3\nEND".into(),
    ];
    let mut seed = 7u64;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let (question, review) = (Case::question(), Case::review());
    let clean: crate::Clean = Arc::new(|svg| Ok(svg.into()));
    let lines = crate::page_designer::numbered("<svg><g><text>a</text></g></svg>").0;
    for round in 0..3000 {
        let mut answer: Vec<char> = samples[round % samples.len()].chars().collect();
        for _ in 0..1 + random(4) {
            let (from, to) = (random(answer.len()), random(answer.len()));
            let piece = from.min(to)..from.max(to).min(from.min(to) + 12);
            match random(4) {
                0 => drop(answer.drain(piece)),
                1 => {
                    let copy = answer[piece].to_vec();
                    let at = random(answer.len());
                    answer.splice(at..at, copy);
                }
                2 => answer[from] = ['"', '[', ']', '{', '}', '\\', ':', ',', '9', '-', '\0', 'ệ', '😀'][random(13)],
                _ => answer.swap(from, to),
            }
            if answer.is_empty() {
                answer.push('x');
            }
        }
        let answer: String = answer.into_iter().collect();
        let pieces = chunks(&answer, 1 + random(20));
        let _ = (question.read(pieces.iter().copied(), true), review.read(pieces, true));
        let _ = crate::objections::read(&answer, 3, &|_| {});
        let _ = crate::mockup_format::read(&answer, crate::frame::Frame::new(400, 300), None, &|_| {});
        let _ = (crate::page_designer::read(&answer, &clean), crate::page_designer::edited(&answer, &lines));
    }
}

#[test]
fn a_flaw_as_long_as_a_page_is_dropped_and_the_others_stay() {
    let flaw = |title: &str, fix: &str| format!(r#"{{"title":"{title}","fix":"{fix}","severity":"major","bounds":[0,0,10,10]}}"#);
    for (title, fix, kept) in [(120, 400, 2), (121, 10, 1), (10, 401, 1)] {
        let answer =
            format!(r#"[REVIEW]{{"flaws":[{},{}]}}[/REVIEW]"#, flaw(&"a".repeat(title), &"b".repeat(fix)), flaw("Chữ mờ", "Đổi màu"));
        assert_eq!(sizes(&Case::review().whole(&answer)), [(kept, 0, 0)]);
    }
}

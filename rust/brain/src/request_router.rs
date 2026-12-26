//! Picks the request kind from what the user said, without a model call. Anything unclear is a question, where Claude may still answer
//! with a review, a plan or a picture, but a missed edit is planned without the open document.

use std::sync::LazyLock;

use fuse_contracts::RequestKind;
use regex::Regex;

use crate::{english_requests, text, win};

pub fn route(text: &str, has_region: bool) -> RequestKind {
    if text.trim().is_empty() {
        return if has_region { RequestKind::RegionSuggestions } else { RequestKind::Question };
    }
    // Vietnamese can arrive with separate combining marks, which would not match.
    let said = text::lower(&win::composed(text));
    // An English request may quote Vietnamese copy, or use a borrowed word.
    let own = english_requests::without_quotes(&said).replace("café", "cafe").replace("décor", "decor").replace("cliché", "cliche");
    if !own.contains(|c| VIETNAMESE.contains(c)) {
        english_requests::route(&said)
    } else if GUIDANCE.is_match(&said) {
        RequestKind::LiveGuidance
    } else if EDIT.is_match(&said) || said.split('\n').any(changes_a_part) {
        RequestKind::EditPlan
    } else if REVIEW.is_match(&said) {
        RequestKind::RegionSuggestions
    } else {
        RequestKind::Question
    }
}

/// An order to change and, not far after it, a part of the design. Inside a photo it takes a generated picture instead.
fn changes_a_part(line: &str) -> bool {
    // "Chỉnh sửa" is general editing, so it is made one word that is no order.
    let line = line.replace("chỉnh sửa", "chỉnh_sửa");
    let photo = IN_A_PHOTO.find_iter(&line).last().map_or(0, |photo| photo.start());
    PART.find_iter(&line).any(|part| part.end() > photo && ORDER_BEFORE.is_match(&line[..part.start()]))
}

const VIETNAMESE: &str = "àáảãạăằắẳẵặâầấẩẫậđèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵ";

static GUIDANCE: LazyLock<Regex> = LazyLock::new(|| {
    spaced(
        r"từng\ bước | (chỉ|hướng\ dẫn)\ (cho\ )?(tôi|mình|em)\ (cách|làm) | (bấm|nhấn|click|nhấp)\ (vào\ )?(đâu|chỗ\ nào|nút\ nào)
        | step\ by\ step | (walk|guide)\ me | show\ me\ how | where\ (do|should)\ i\ click",
    )
});

static EDIT: LazyLock<Regex> = LazyLock::new(|| {
    spaced(
        r"^(chưa\ đúng|không\ đúng|sai\ rồi|not\ (quite\ )?right)
        | redesign | thiết\ kế\ lại
        | \b(make|move|resize|align|delete|remove|shorten|rewrite|change|extend|stretch|center)\b .{0,40} \b(button|text|title|slide|heading|box|column|line|shape|logo)\b",
    )
});

static ORDER_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    spaced(r"\b(chỉ\ đổi|đổi|kéo\ dài|kéo|di\ chuyển|dời|phóng\ to|thu\ nhỏ|căn\ giữa|căn|xếp\ lại|sửa|xóa|rút\ gọn|tô)\b.{0,60}\z")
});
static PART: LazyLock<Regex> = LazyLock::new(|| spaced(r"\b(nút|chữ|dòng|slide|tiêu\ đề|khung|cột|hộp|khối|logo)\b"));
static IN_A_PHOTO: LazyLock<Regex> = LazyLock::new(|| spaced(r"\b(trong\ ảnh|ảnh\ này)\b"));

static REVIEW: LazyLock<Regex> = LazyLock::new(|| {
    spaced(
        r"usability | accessibility | đánh\ giá | nhận\ xét | poorly\ designed | chưa\ đẹp | \brối\b
        | phương\ án\ bố\ cục | ý\ tưởng\ (design|layout|thiết\ kế|bố\ cục) | phối\ những\ màu | bảng\ màu\ và\ mã\ hex
        | critique | review\ (this|my) | layout\ (ideas|options) | what('s|\ is)\ wrong\ with | color\ palette",
    )
});

fn spaced(pattern: &str) -> Regex {
    Regex::new(&format!("(?x){pattern}")).unwrap()
}

#[cfg(test)]
mod tests {
    use RequestKind::*;

    use super::*;
    use crate::json;

    const REVIEWS: [&str; 9] = ["UI07", "UI08", "UI09", "PO03", "PH09", "CU01", "CU02", "US04", "US06"];
    const EDITS: [&str; 5] = ["PO07", "PR03", "PR04", "US01", "US02"];

    #[test]
    fn every_listed_question_gets_its_kind() {
        let source = include_str!("../../../data/questions.json");
        let questions = json::parse(source.trim_start_matches('\u{feff}')).unwrap();
        let questions = questions.list().unwrap();
        assert_eq!(questions.len(), 76);
        for question in questions {
            let (id, text) = (question.text_of("id").unwrap(), question.text_of("vi").unwrap());
            let expected = if REVIEWS.contains(&id) {
                RegionSuggestions
            } else if EDITS.contains(&id) {
                EditPlan
            } else {
                Question
            };
            assert_eq!(route(text, false), expected, "{id}");
        }
    }

    /// Not in the list the rules were written from.
    #[test]
    fn other_wordings_are_routed_too() {
        for (text, expected) in [
            ("Đổi chữ trong nút này thành Mua ngay", EditPlan),
            ("Di chuyển logo sang trái một chút", EditPlan),
            ("Make this title bigger", EditPlan),
            ("Hướng dẫn tôi cách thêm đổ bóng", LiveGuidance),
            ("Muốn bo góc thì bấm vào đâu?", LiveGuidance),
            ("Show me how to bevel an edge", LiveGuidance),
            ("Nhận xét giúp mình banner này", RegionSuggestions),
            ("What's wrong with this layout?", RegionSuggestions),
            ("Font này tên gì?", Question),
            ("What font is this?", Question),
        ] {
            assert_eq!(route(text, true), expected, "{text}");
            let apart = win::decomposed(text);
            assert!(apart != text || text.is_ascii());
            assert_eq!(route(&apart, true), expected, "{text}, with separate marks");
        }
    }

    #[test]
    fn a_loop_without_words_asks_for_suggestions() {
        assert_eq!(route(" ", true), RegionSuggestions);
        assert_eq!(route("", false), Question);
    }

    /// Written for these rules, not taken from `eval/`.
    #[test]
    fn english_is_read_by_the_shape_of_the_sentence() {
        for (text, expected) in [
            ("Make the headline bigger", EditPlan),
            ("Could you please shrink the photo a little?", EditPlan),
            ("Let's swap these two cards", EditPlan),
            ("The heading is hard to spot, so move it up and make it bold", EditPlan),
            ("Would you mind rotating the arrow?", EditPlan),
            ("Turn this list into a table", EditPlan),
            ("Set the corner radius to 12", EditPlan),
            ("Draw a box around the total", EditPlan),
            ("I want the logo on the left", EditPlan),
            ("The date should be bigger", EditPlan),
            ("Can the badge be smaller?", EditPlan),
            ("Logo a bit smaller please", EditPlan),
            ("Less text please", EditPlan),
            ("How about making the cards wider?", EditPlan),
            ("Replace “Giảm giá” with “Mua ngay”", EditPlan),
            ("Not quite right, try again", EditPlan),
            ("Delete this picture", EditPlan),
            ("Move the photo to the right", EditPlan),
            ("I need the footer to be darker", EditPlan),
            ("Don’t touch the title, just recolor the border", EditPlan),
            ("Bevel the edges of the cube", EditPlan),
            ("Add a caption under the image", EditPlan),
            ("Make the sign of our café larger", EditPlan),
            ("How do I make the headline bigger?", LiveGuidance),
            ("How can I crop a photo in here?", LiveGuidance),
            ("I don’t know how to add a shadow", LiveGuidance),
            ("What’s the shortcut for grouping?", LiveGuidance),
            ("Where do I change the font?", LiveGuidance),
            ("Where is the align button?", LiveGuidance),
            ("Teach me how to extrude a face", LiveGuidance),
            ("How do you export this as a PDF?", LiveGuidance),
            ("Why is the headline bigger here?", Question),
            ("What happens if I delete this slide?", Question),
            ("Did you move the logo?", Question),
            ("Is the title centered?", Question),
            ("What does align do?", Question),
            ("Which font should the title be?", Question),
            ("Can you explain what changed here?", Question),
            ("Do you know if the margin should be wider?", Question),
            ("How do I choose a font for a poster?", Question),
            ("Make a poster for my coffee shop", Question),
            ("Remove the person in the background of this photo", Question),
            ("What color is the button?", Question),
            ("Write a friendlier error message", Question),
            ("How much space should a title have?", Question),
            ("Color theory for beginners", Question),
            ("Turn this sketch into a wireframe", Question),
            ("What size should the poster be to print?", Question),
            ("What do you think of this?", RegionSuggestions),
            ("Why does this slide look so cluttered?", RegionSuggestions),
            ("Give me feedback on the spacing", RegionSuggestions),
            ("Any problems with this screen?", RegionSuggestions),
            ("What should I improve first?", RegionSuggestions),
            ("Suggest some different layouts", RegionSuggestions),
            ("Which colors go with this photo?", RegionSuggestions),
            ("How does my poster look?", RegionSuggestions),
            ("Review my landing page", RegionSuggestions),
            ("How can I improve this design?", RegionSuggestions),
        ] {
            assert_eq!(route(text, false), expected, "{text}");
            assert_eq!(route(&text.to_uppercase(), true), expected, "{text}");
        }
    }

    #[test]
    fn vietnamese_with_english_words_keeps_its_own_rules() {
        for (text, expected) in [
            ("Đổi nút này thành \"Make it bigger\"", EditPlan),
            ("Make it bigger nghĩa là gì?", Question),
            ("Redesign slide này", EditPlan),
            ("Xóa logo", EditPlan),
        ] {
            assert_eq!(route(text, false), expected, "{text}");
        }
    }

    #[test]
    fn general_editing_and_photos_are_no_edit_of_a_part() {
        for (text, expected) in [
            ("Chỉnh sửa chữ", Question),
            ("Sửa chữ này", EditPlan),
            ("Xóa chữ trong ảnh", Question),
            ("Xóa chữ trong ảnh rồi căn giữa tiêu đề", EditPlan),
        ] {
            assert_eq!(route(text, false), expected, "{text}");
        }
    }

    /// More everyday wordings; the rules were widened until these passed.
    #[test]
    fn everyday_english_is_routed() {
        let all: [(RequestKind, &[&str]); 4] = [
            (
                EditPlan,
                &[
                    "Get rid of the shadow",
                    "Bump the font size up",
                    "Can you get the logo out of the way?",
                    "Switch the background to navy",
                    "This title is tiny, enlarge it",
                    "I'd prefer the button in green",
                    "Push everything down a bit",
                    "Please have the text left aligned",
                    "Make all of these the same height",
                    "Could this heading be shorter?",
                    "The text is too small",
                    "Title in bold",
                    "Put more space between the rows",
                    "Make it pop",
                    "Tone down the red",
                    "Fix the typo on this slide",
                    "Let's go with a darker blue",
                    "Clean up this slide",
                    "Move that over here",
                    "Swap the first and last slide",
                    "Take out the second bullet",
                    r#"Write "Sale" on the button"#,
                    "Add a slide after this one",
                    "Insert a chart here",
                    "Bring the logo to the front",
                    "Make this look more modern",
                    "Nudge the subtitle a few pixels down",
                    "Those icons are too close together, spread them out",
                    "Wrap this text onto two lines",
                    "Can you replace the picture with a chart?",
                    "I'd like a thicker border here",
                    "Put a thin line under the heading",
                    "Please make sure the columns are equal",
                    "The button needs more padding",
                    "We need to shorten this paragraph",
                    "Flip it horizontally",
                    "Use our brand blue for the headings",
                    "Would you move the legend below the chart?",
                    "Number these steps",
                    "Make this slide match the previous one",
                    "Turn off the grid",
                    "Change every heading to sentence case",
                    "Pull the image closer to the text",
                    "Reduce the number of bullets to three",
                    "Capitalize the first word",
                    "Let's try the title in white",
                    "Straighten the photo",
                    "The margins should match on both sides",
                    "Could you tidy up the chart labels?",
                    "Make it a bit less saturated",
                    "Drop the shadow on the card",
                    "Split this into two slides",
                    "Change that to Tuesday",
                    "The footer is way too dark, lighten it",
                    "Line everything up with the logo",
                    "Please get the title to fit on one line",
                    "Take the border off",
                    "Scale it by 20 percent",
                ],
            ),
            (
                LiveGuidance,
                &[
                    "How would I go about adding a gradient?",
                    "Can you show me how to mask an image?",
                    "How do you make a gradient in PowerPoint?",
                    "Where can I find the layers panel?",
                    "Help me find the align tool",
                    "What do I press to duplicate this?",
                    "How to round the corners of a shape",
                    "How can I group these shapes?",
                    "I can't find the crop tool",
                    "What's the easiest way to add a drop shadow?",
                    "Walk me through making a chart",
                    "How do I get the ruler to show?",
                    "Where are the animation settings?",
                    "How can we lock a layer?",
                    "Is there a way to add page numbers?",
                    "How do I turn on the grid?",
                ],
            ),
            (
                Question,
                &[
                    "Is it bad to move the logo?",
                    "Should I make the title bigger?",
                    "What makes a good poster?",
                    "Who uses this kind of layout?",
                    "Explain the rule of thirds",
                    "Make me a logo",
                    "Can PowerPoint animate text?",
                    "What is kerning?",
                    "Does changing the font affect the layout?",
                    "Summarize this transcript",
                    "When should I use a serif font?",
                    "Remove the background from my photo",
                    "Compare these two fonts",
                    "Is this font free to use?",
                    "What's the difference between RGB and CMYK?",
                    "What does this button do?",
                    "Why does moving the box change the spacing?",
                    "How many colors should a slide have?",
                    "Can you read what is on this slide?",
                    "Was the title always this big?",
                    "Tell me about the golden ratio",
                    "How long should a title be?",
                    "Who made this poster?",
                    "What would happen if I moved the logo?",
                    "Draw a picture of a cat",
                    r#"Translate "hello" to French"#,
                    "Thanks, that is great",
                    "What is the best way to pair fonts?",
                    "Why did the title change color?",
                    "How big is this box?",
                    "Can I use this photo commercially?",
                    "What does the red line mean?",
                    "Is there a rule about margins?",
                    "How to make a good logo?",
                ],
            ),
            (
                RegionSuggestions,
                &[
                    "Is this too busy?",
                    "Tell me what is wrong here",
                    "Critique this",
                    "Be honest, does this work?",
                    "How can I make this look better?",
                    "Where should I improve?",
                    "What's missing from this poster?",
                    "Is my slide too crowded?",
                    "Rate my design",
                    "Any ideas to improve this layout?",
                    "Does this look professional?",
                    "Can you check this for mistakes?",
                    "What looks off here?",
                    "Give me an honest critique",
                    "Is the hierarchy confusing?",
                    "Which colors would suit a bakery?",
                ],
            ),
        ];
        let wrong: Vec<_> = all
            .iter()
            .flat_map(|(expected, texts)| texts.iter().map(move |text| (text, route(text, false), *expected)))
            .filter(|(_, got, expected)| got != expected)
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}

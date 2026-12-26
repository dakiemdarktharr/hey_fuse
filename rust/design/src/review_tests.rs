//! The C# `ReviewTests`.

use std::sync::{Arc, Mutex};

use fuse_contracts::{DesignAdvisor as _, DesignReview, FlawSeverity, PixelRect, Screenshot};
use serde_json::{Value, json};

use crate::{DesignAdvisor, GUIDE, PRINCIPLES, REVIEW_SCHEMA};

const SVG: &str = "<svg viewBox='0 0 320 240'><rect x='10' y='10' width='300' height='40' fill='#112233'/><text x='20' y='90' font-size='18'>Tiêu đề</text></svg>";

struct Reviewer {
    advisor: DesignAdvisor,
    notes: Arc<Mutex<Vec<String>>>,
}

impl Reviewer {
    fn new() -> Self {
        let notes = Arc::new(Mutex::new(Vec::new()));
        let into = notes.clone();
        Self { advisor: DesignAdvisor::new(Arc::new(move |note| into.lock().unwrap().push(note))), notes }
    }

    fn parse(&self, json: &str) -> Result<DesignReview, String> {
        let region = Screenshot::new([], 400, 300, PixelRect::new(1000, 500, 800, 600));
        self.advisor.parse_review(json, &region)
    }

    fn noted(&self, part: &str) -> bool {
        self.notes.lock().unwrap().iter().any(|n| n.contains(part))
    }
}

fn flaw(bounds: &str, severity: &str, title: &str) -> String {
    format!(r#"{{"title":"{title}","fix":"f","severity":"{severity}","bounds":{bounds}}}"#)
}

fn flaws(flaws: &[String]) -> String {
    format!(r#"{{"flaws":[{}]}}"#, flaws.join(","))
}

fn idea(svg: &str) -> String {
    json!({ "ideas": [{ "title": "A", "why": "b", "previewSvg": svg }] }).to_string()
}

#[test]
fn reads_a_correct_review() {
    let reviewer = Reviewer::new();
    let review = reviewer
        .parse(&format!(
            r##"{{"flaws":[{{"title":"Chữ mờ","fix":"Đổi sang #222222","severity":"critical","bounds":[10,20,100,30]}}],
                "palettes":[{{"name":"Ấm","why":"gần gũi","colors":[{{"hex":"#ff8800","role":"accent"}},{{"hex":"#FFFFFF","role":"background"}}]}}],
                "ideas":[{{"title":"Lưới","why":"rõ","previewSvg":"{SVG}"}}]}}"##
        ))
        .unwrap();
    assert_eq!(review.flaws.len(), 1);
    let flaw = &review.flaws[0];
    assert_eq!((flaw.title.as_str(), flaw.severity, flaw.bounds), ("Chữ mờ", FlawSeverity::Critical, PixelRect::new(10, 20, 100, 30)));
    assert_eq!(review.palettes.len(), 1);
    assert_eq!(review.palettes[0].colors.iter().map(|c| c.hex.as_str()).collect::<Vec<_>>(), ["#FF8800", "#FFFFFF"]);
    assert_eq!(review.ideas.len(), 1);
    assert!(review.ideas[0].preview_svg.contains("Tiêu đề"));
    assert!(reviewer.notes.lock().unwrap().is_empty());
}

#[test]
fn rejects_output_that_cannot_be_used() {
    for json in [
        "",
        "Here is my review",
        "[1,2]",
        "{}",
        r#"{"flaws":[],"palettes":[],"ideas":[]}"#,
        r#"{"flaws":"none"}"#,
        r#"{"flaws":[{"title":"t","fix":"f","bounds":[900,900,5,5]}]}"#,
        r#"{"ideas":[{"title":"t","why":"w","previewSvg":"not svg"}]}"#,
        r#"{"flaws":[{"title":"t","#,
    ] {
        assert!(Reviewer::new().parse(json).is_err(), "{json}");
    }
}

#[test]
fn accepts_a_code_fence_and_trailing_commas() {
    let json = format!("```json\n{{\"flaws\":[{},],}}\n```", flaw("[1,1,5,5]", "major", "t"));
    assert_eq!(Reviewer::new().parse(&json).unwrap().flaws.len(), 1);
}

#[test]
fn accepts_comments_and_keeps_what_looks_like_one_inside_a_string() {
    let json = format!("{{ // one\n \"flaws\":[/* two */{} ] }}", flaw("[1,1,5,5]", "major", "a // b /* c ,]"));
    assert_eq!(Reviewer::new().parse(&json).unwrap().flaws[0].title, "a // b /* c ,]");
}

#[test]
fn refuses_commas_that_follow_nothing_and_comments_that_never_end() {
    for json in ["{,}", "{\"flaws\":[,]}", "{\"flaws\":[1,,]}", "{\"flaws\":[]} /*", "/*/ {}", "{\"a\":01e999}"] {
        assert!(Reviewer::new().parse(json).unwrap_err().contains("not valid JSON"), "{json}");
    }
}

#[test]
fn drops_flaws_that_are_not_in_the_image() {
    for bounds in [
        "[400,0,10,10]",
        "[0,300,10,10]",
        "[-20,0,10,10]",
        "[10,10,0,10]",
        "[10,10,-5,10]",
        "[10,10,10]",
        r#"["1","2","3","4"]"#,
        "null",
        "[1e999,0,10,10]",
    ] {
        let reviewer = Reviewer::new();
        let review = reviewer.parse(&flaws(&[flaw(bounds, "major", "bad"), flaw("[1,1,5,5]", "major", "good")])).unwrap();
        assert_eq!(review.flaws.len(), 1, "{bounds}");
        assert_eq!(review.flaws[0].title, "good");
        assert!(reviewer.noted("Dropped a flaw: its bounds"));
        // What the review says stays out of the log.
        assert!(!reviewer.noted("bad"));
    }
}

#[test]
fn cuts_bounds_to_the_image_and_rounds_fractions() {
    let review = Reviewer::new().parse(&flaws(&[flaw("[-10,290.4,50,40]", "major", "t")])).unwrap();
    assert_eq!(review.flaws[0].bounds, PixelRect::new(0, 290, 40, 10));
}

#[test]
fn puts_the_worst_first_and_keeps_five() {
    let reviewer = Reviewer::new();
    let all = [("minor", "a"), ("huge", "b"), ("Major", "c"), ("minor", "d"), ("minor", "e"), ("critical", "f")]
        .map(|(severity, title)| flaw("[1,1,5,5]", severity, title));
    let review = reviewer.parse(&flaws(&all)).unwrap();
    assert_eq!(review.flaws.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["f", "c", "a", "b", "d"]);
    assert!(reviewer.noted("Kept 5 of 6"));
    assert!(reviewer.noted("A flaw has no usable severity; shown as minor."));
}

#[test]
fn keeps_only_real_hex_colors() {
    let reviewer = Reviewer::new();
    let review = reviewer
        .parse(
            r##"{"palettes":[
              {"name":"ok","colors":[{"hex":"abc","role":"a"},{"hex":"#12345G"},{"hex":"red"},{"hex":"#FFFF"},{"hex":"#010203","role":"b"}]},
              {"name":"thin","colors":[{"hex":"#000000"},{"hex":"rgb(0,0,0)"}]}]}"##,
        )
        .unwrap();
    assert_eq!(review.palettes.len(), 1);
    assert_eq!(review.palettes[0].colors.iter().map(|c| c.hex.as_str()).collect::<Vec<_>>(), ["#AABBCC", "#010203"]);
    assert!(reviewer.noted("Dropped a palette"));
    assert!(!reviewer.noted("thin"));
}

#[test]
fn strips_everything_active_or_external() {
    for hostile in [
        "<script>alert(1)</script>",
        "<image href='https://evil.example/a.png' width='10' height='10'/>",
        "<use href='#x'/>",
        "<foreignObject><body xmlns='http://www.w3.org/1999/xhtml'>x</body></foreignObject>",
        "<style>@import url(https://evil.example/a.css);</style>",
        "<a href='javascript:alert(1)'><rect width='5' height='5'/></a>",
        "<animate attributeName='href' to='https://evil.example'/>",
        "<rect width='5' height='5' onload='alert(1)' onclick='evil()'/>",
        "<rect width='5' height='5' fill='url(https://evil.example/a.svg#p)'/>",
        "<rect width='5' height='5' style='fill:url(https://evil.example/a)'/>",
        "<rect width='5' height='5' xmlns:x='http://www.w3.org/1999/xlink' x:href='https://evil.example'/>",
        "<rect width='5' height='5' class='evil' id='evil' filter='url(#evil)'/>",
        "<text x='1' y='9' font-family='url(evil)'>ok<script>evil()</script></text>",
        "<g xmlns='http://www.w3.org/1999/xhtml'><script>evil()</script></g>",
        // Oddly cased, hidden in groups, in another namespace, or written as references.
        "<SCRIPT>evil()</SCRIPT><Script>evil()</Script><svg><script>evil()</script></svg>",
        "<g><g><g><script>evil()</script><foreignobject>evil</foreignobject></g></g></g>",
        "<s:script xmlns:s='http://www.w3.org/2000/svg'>evil()</s:script>",
        "<x:rect xmlns:x='http://evil.example' width='5' height='5'/>",
        "<rect width='5' height='5' OnLoad='evil()' STYLE='x' Href='evil' style='OnClick:evil();fill:URL(evil)'/>",
        "<rect width='5' height='5' fill='&#117;rl(#evil)' stroke='u\\72l(evil)' style='fill:expression(evil())'/>",
        "<rect width='5' height='5' xml:base='https://evil.example/' xmlns:q='urn:evil' q:onload='evil()'/>",
        "<?xml-stylesheet href='https://evil.example/a.css'?><!-- <script>evil()</script> --><rect onload='evil()'/>",
    ] {
        let reviewer = Reviewer::new();
        let svg = format!("<svg viewBox='0 0 10 10' onload='evil()'><line x1='0' y1='0' x2='5' y2='5' stroke='red'/>{hostile}</svg>");
        let review = reviewer.parse(&idea(&svg)).unwrap();
        let clean = &review.ideas[0].preview_svg;
        let low = clean.to_lowercase();
        for banned in ["evil", "script", "href", "url(", "onload", "onclick", "style", "foreignobject", "alert"] {
            assert!(!low.contains(banned), "{hostile}: {clean}");
        }
        assert!(clean.starts_with("<svg viewBox=\"0 0 10 10\" xmlns=\"http://www.w3.org/2000/svg\">"), "{clean}");
        assert!(!reviewer.notes.lock().unwrap().is_empty());
    }
}

#[test]
fn text_that_looks_like_markup_stays_text() {
    let svg = "<svg viewBox='0 0 9 9'><text><![CDATA[<script>x</script>]]>&lt;a href=&quot;y&quot;&gt;</text></svg>";
    let review = Reviewer::new().parse(&idea(svg)).unwrap();
    assert!(review.ideas[0].preview_svg.contains("<text>&lt;script&gt;x&lt;/script&gt;&lt;a href=\"y\"&gt;</text>"));
}

#[test]
fn rejects_unusable_svg() {
    for svg in [
        "<!DOCTYPE svg [<!ENTITY x SYSTEM 'file:///c:/windows/win.ini'>]><svg viewBox='0 0 1 1'><text>&x;</text></svg>",
        "<!DOCTYPE svg [<!ENTITY a 'aaaa'><!ENTITY b '&a;&a;&a;'>]><svg viewBox='0 0 1 1'><text>&b;</text></svg>",
        "<!DOCTYPE svg><svg viewBox='0 0 1 1'><rect/></svg>",
        "<!doctype svg><svg viewBox='0 0 1 1'><rect/></svg>",
        "<html><body/></html>",
        "<svg viewBox='0 0 10 10'></svg>",
        "<svg viewBox='0 0 0 10'><rect width='1' height='1'/></svg>",
        "<svg><rect width='1' height='1'/></svg>",
        "<svg viewBox='0 0 10 10'><rect width='1' height='1'></svg>",
        "<svg viewBox='0 0 10 10' xmlns='http://www.w3.org/1999/xhtml'><rect/></svg>",
        "<svg viewBox='0 0 10 NaN'><rect/></svg>",
        "<svg viewBox='0 0 10 1e999'><rect/></svg>",
    ] {
        assert!(Reviewer::new().parse(&idea(svg)).is_err(), "{svg}");
    }
}

#[test]
fn rejects_oversized_and_deeply_nested_svg() {
    let deep = format!("<svg viewBox='0 0 1 1'>{}{}</svg>", "<g>".repeat(500), "</g>".repeat(500));
    let many = format!("<svg viewBox='0 0 1 1'>{}</svg>", "<rect/>".repeat(200));
    let long = format!("<svg viewBox='0 0 1 1'><text>{}</text></svg>", "a".repeat(30_000));
    for svg in [deep, many, long] {
        assert!(Reviewer::new().parse(&idea(&svg)).is_err());
    }
}

#[test]
fn untrusted_json_ends_in_an_error_or_a_repaired_value() {
    let deep = format!("{{\"flaws\":{}{}}}", "[".repeat(100_000), "]".repeat(100_000));
    for json in [
        deep.as_str(),
        &"{\"a\":".repeat(30_000),
        &"x".repeat(300_000),
        r#"{"flaws":[null,1,"a",[],{}],"reasons":[1,2,3,4,5],"palettes":{},"ideas":[{"title":7,"previewSvg":9}]}"#,
        r#"{"flaws":[{"title":1,"fix":true,"bounds":{}}],"palettes":[{"colors":"red"},{"colors":[1,null,{"hex":5}]}]}"#,
        "\"\\",
        "{\"a\":\"\\",
        "{\"a\":\"\\u",
        "{\"a\":\"\\uD8",
        "é",
        "```",
        "``````",
    ] {
        assert!(Reviewer::new().parse(json).is_err());
    }
    // Numbers beyond any image are cut to it, and half a surrogate pair does not spoil the rest.
    let review = Reviewer::new()
        .parse(r#"{"flaws":[{"title":"\ud800 t","fix":"\ud83d\ude00","bounds":[-1e308,-1e308,1.7e308,1.7e308]}],"x":1e99999}"#)
        .unwrap();
    assert_eq!(review.flaws[0].bounds, PixelRect::new(0, 0, 400, 300));
    assert_eq!((review.flaws[0].title.as_str(), review.flaws[0].fix.as_str()), ("\u{FFFD} t", "😀"));
}

#[test]
fn a_hostile_attribute_cannot_stall_the_check() {
    let transform = "scale(1)      ".repeat(250) + "x";
    let svg = format!("<svg viewBox='0 0 1 1'><rect width='1' height='1' transform='{transform}'/></svg>");
    let review = Reviewer::new().parse(&idea(&svg)).unwrap();
    assert!(!review.ideas[0].preview_svg.contains("transform"));
}

#[test]
fn repairs_common_svg_mistakes() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='320' height='200'><text x='4' y='20' style='fill: #123456; font-weight:bold'>Q&A &amp; more</text></svg>";
    let review = Reviewer::new().parse(&idea(svg)).unwrap();
    assert_eq!(
        review.ideas[0].preview_svg,
        "<svg viewBox=\"0 0 320 200\" xmlns=\"http://www.w3.org/2000/svg\"><text x=\"4\" y=\"20\" fill=\"#123456\" font-weight=\"bold\">Q&amp;A &amp; more</text></svg>"
    );
}

#[test]
fn one_bad_idea_does_not_lose_the_others() {
    let reviewer = Reviewer::new();
    let json = json!({ "ideas": [{ "title": "broken", "previewSvg": "<svg" }, { "title": "fine", "previewSvg": SVG }] });
    let review = reviewer.parse(&json.to_string()).unwrap();
    assert_eq!(review.ideas.len(), 1);
    assert_eq!(review.ideas[0].title, "fine");
    assert!(reviewer.noted("Dropped a layout idea"));
    assert!(!reviewer.noted("broken"));
}

#[test]
fn the_guide_lets_a_finished_design_have_no_flaws() {
    assert!(GUIDE.contains("Many finished designs have no flaws"));
    assert!(GUIDE.contains("what a still picture cannot show"));
    // Asking for these made reviews criticise every clean screen.
    assert!(!GUIDE.contains("touch targets"));
    assert!(!GUIDE.contains("visible states for hover"));
    // An empty flaw list next to other content is a usable review.
    let json = r##"{"flaws":[],"palettes":[{"name":"a","colors":[{"hex":"#000000"},{"hex":"#FFFFFF"}]}],"ideas":[]}"##;
    assert!(Reviewer::new().parse(json).unwrap().flaws.is_empty());
}

#[test]
fn the_guide_and_the_schema_describe_what_the_parser_reads() {
    let schema: Value = serde_json::from_str(REVIEW_SCHEMA).unwrap();
    let properties = schema["properties"].as_object().unwrap();
    assert_eq!(properties.keys().collect::<Vec<_>>(), ["flaws", "reasons", "palettes", "ideas"]);
    for list in properties.values() {
        for field in list["items"]["properties"].as_object().unwrap().keys() {
            assert!(GUIDE.contains(&format!("\"{field}\"")), "{field}");
        }
    }
    let principles = &properties["reasons"]["items"]["properties"]["principle"]["enum"];
    assert_eq!(principles, &json!(PRINCIPLES));
    assert!(GUIDE.contains(&PRINCIPLES.join(", ")));
}

#[test]
fn each_reason_stays_with_its_own_flaw() {
    // The second flaw is dropped and the third sorts first; neither may shift a reason onto another flaw.
    let reviewer = Reviewer::new();
    let json = format!(
        r#"{{"flaws":[{},{},{}],
             "reasons":[{{"principle":"Color","why":"a  why\nhere"}},{{"principle":"spacing","why":"gone"}},{{"principle":"vibes","why":"c why"}}]}}"#,
        flaw("[1,1,5,5]", "minor", "a"),
        flaw("[900,900,5,5]", "major", "gone"),
        flaw("[1,1,5,5]", "critical", "c")
    );
    let review = reviewer.parse(&json).unwrap();
    let got: Vec<_> = review.flaws.iter().map(|f| (f.title.as_str(), f.principle.as_str(), f.why.as_str())).collect();
    assert_eq!(got, [("c", "", "c why"), ("a", "colour", "a why here")]);
    assert!(reviewer.noted("Unknown principle of 5 characters"));
    assert!(!reviewer.noted("vibes"));
}

#[test]
fn flaws_without_matching_reasons_are_kept_bare() {
    for reasons in ["", r#","reasons":[{"principle":"contrast","why":"only one"}]"#, r#","reasons":"none" "#] {
        let one = flaw("[1,1,5,5]", "major", "t");
        let review = Reviewer::new().parse(&format!(r#"{{"flaws":[{one},{one}]{reasons}}}"#)).unwrap();
        assert_eq!(review.flaws.len(), 2);
        assert!(review.flaws.iter().all(|f| f.why.is_empty() && f.principle.is_empty()));
    }
}

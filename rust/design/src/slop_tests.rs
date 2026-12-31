//! The C# `SlopCheckTests`.

use std::time::{Duration, Instant};

use super::find;
use crate::page_svg;

fn page_on(body: &str, ground: &str) -> String {
    let svg = format!("<svg viewBox=\"0 0 1440 2000\"><rect width=\"1440\" height=\"2000\" fill=\"{ground}\"/>{body}</svg>");
    page_svg::clean(&svg, &mut |_| {}).unwrap()
}

fn page(body: &str) -> String {
    page_on(body, "#EAF1EE")
}

fn text_with(words: &str, x: i32, y: i32, size: i32, more: &str, font: &str) -> String {
    format!("<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" font-family=\"{font}\" {more}>{words}</text>")
}

fn text(words: &str, x: i32, y: i32, size: i32) -> String {
    text_with(words, x, y, size, "fill=\"#101814\"", "Archivo")
}

fn clean() -> String {
    text("Bring the toaster. Leave with it working", 80, 300, 88)
        + &text("Volunteers mend it with you at the bench on the first Saturday.", 80, 370, 20)
        + "<rect x=\"80\" y=\"410\" width=\"220\" height=\"52\" rx=\"4\" fill=\"#0B4A3A\"/>"
        + &text_with("Book a bench", 108, 443, 18, "fill=\"#FFFFFF\"", "Archivo")
        + &text("What to bring", 80, 900, 40)
}

fn signs(page: &str, asked: &str) -> Vec<String> {
    find(page, asked).unwrap()
}

#[track_caller]
fn only(found: Vec<String>, part: &str) {
    assert!(found.len() == 1 && found[0].contains(part), "{part}: {found:?}");
}

#[test]
fn a_page_that_made_its_own_choices_is_left_alone() {
    assert_eq!(signs(&page(&clean()), ""), Vec::<String>::new());
}

#[test]
fn each_sign_is_found_alone() {
    let cards: String = [80, 520, 960]
        .map(|x| {
            format!("<rect x=\"{x}\" y=\"1200\" width=\"400\" height=\"260\" rx=\"12\" fill=\"#FFFFFF\"/>")
                + &text("Title here", x + 24, 1300, 22)
                + &text("Some words", x + 24, 1340, 16)
        })
        .concat();
    let cases: [(String, &str); 19] = [
        (text("HOW IT WORKS", 80, 850, 13), "labels above"),
        (text("01", 80, 1100, 14) + &text("02", 400, 1100, 14), "Numbered"),
        (
            "<rect x=\"80\" y=\"160\" width=\"180\" height=\"32\" rx=\"16\" fill=\"#FFFFFF\"/>".to_string()
                + &text("Now in beta", 100, 181, 14),
            "badge above",
        ),
        (
            text("Tools", 80, 1200, 40)
                + &text("Open hours", 80, 1300, 40)
                + &text("We have everything you need.", 80, 1330, 18)
                + &text("Find us here", 80, 1500, 40)
                + &text("We are easy to find.", 80, 1530, 18)
                + &text("Every item gets a second life.", 80, 935, 18),
            "one more small line",
        ),
        (text("Volunteers mend it with you at the bench on the first Saturday.", 80, 1900, 16), "Said 2 times"),
        (text("Free · Local · Open", 80, 1900, 16), "dots"),
        (text("Elevate your repairs", 80, 1900, 20), "Worn words"),
        (text("Not a shop. A bench.", 80, 1900, 20), "Forced contrast"),
        (text("Fix it. Keep it. Love it.", 80, 1900, 20), "Forced contrast"),
        (text("Trusted by 10,000 teams", 80, 1900, 20), "Proof"),
        (text("Book now →", 80, 1900, 18), "Arrows"),
        (text("Fix ✨ it", 80, 1900, 18), "Emoji"),
        (text("Mend <tspan fill=\"#FF5C00\">everything</tspan>", 80, 1900, 40), "One word"),
        (text("tiny", 80, 1900, 9), "under 11"),
        (text_with("Hard to read", 80, 1900, 16, "fill=\"#B9C4BF\"", "Archivo"), "Too faint"),
        (text("98%", 80, 1900, 48) + &text("12k", 480, 1900, 48) + &text("4.9", 880, 1900, 48), "big figures"),
        (cards, "3 equal cards"),
        (
            "<rect x=\"80\" y=\"1200\" width=\"400\" height=\"260\" fill=\"#FFFFFF\"/><rect x=\"80\" y=\"1200\" width=\"4\" height=\"260\" fill=\"#0F9D58\"/>"
                .into(),
            "stripe",
        ),
        ("<rect x=\"80\" y=\"1200\" width=\"400\" height=\"60\" fill=\"#6366F1\"/>".into(), "Purple"),
    ];
    for (added, sign) in cases {
        only(signs(&page(&(clean() + &added)), ""), sign);
    }
}

#[test]
fn the_two_defaults_of_type_and_ground_are_found() {
    let heading = |font| text_with("A bench for everyone", 80, 300, 88, "fill=\"#101814\"", font);
    only(signs(&page(&heading("Space Grotesk")), ""), "Space Grotesk");
    only(signs(&page_on(&heading("Lora"), "#F4F0E6"), ""), "Cream");
    assert!(signs(&page_on(&heading("Open Sans, sans-serif"), "#F4F0E6"), "").is_empty());
    only(signs(&page_on(&heading("Source Serif, serif"), "#F4F0E6"), ""), "Cream");
}

#[test]
fn what_the_user_asked_for_is_theirs() {
    let added = "<rect x=\"80\" y=\"1200\" width=\"400\" height=\"60\" fill=\"#6366F1\"/>".to_string() + &text("HOW IT WORKS", 80, 850, 13);
    let page = page(&(clean() + &added));
    assert_eq!(signs(&page, "").len(), 2);
    assert!(signs(&page, "Màu TÍM nhé, with an eyebrow").is_empty());
}

#[test]
fn words_in_two_styles_are_read_with_the_space_between_them() {
    let added = text("<tspan>Trusted</tspan> <tspan>by our neighbours</tspan>", 80, 1900, 20);
    only(signs(&page(&(clean() + &added)), ""), "Proof");
}

#[test]
fn sizes_in_percent_are_parts_of_the_page() {
    let hours = |colour: &str| text_with("Open every day until nine", 80, 1100, 20, &format!("fill=\"{colour}\""), "Archivo");
    let band = "<rect y=\"50%\" width=\"100%\" height=\"300\" fill=\"#111111\"/>";
    assert_eq!(signs(&page(&(clean() + band + &hours("#FFFFFF"))), ""), Vec::<String>::new());
    // The page's only ground.
    let ground = "<rect width=\"100%\" height=\"100%\" fill=\"#FFFFFF\"/>";
    let page = page_svg::clean(&format!("<svg viewBox=\"0 0 1440 2000\">{ground}{}</svg>", hours("#B9C4BF")), &mut |_| {}).unwrap();
    only(signs(&page, ""), "Too faint");
}

#[test]
fn a_line_made_to_stall_the_check_does_not() {
    let line = format!("1{}!!!x", "ms".repeat(1500));
    let page = page(&text(&line, 80, 300, 88));
    let started = Instant::now();
    signs(&page, "");
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn places_inside_moved_groups_are_where_they_show() {
    let added = format!("<g transform=\"translate(80 1000)\">{}</g>", text("Opening hours here", 0, 100, 40)) + &text("WHEN", 80, 1050, 13);
    only(signs(&page(&(clean() + &added)), ""), "\"WHEN\"");
}

#[test]
fn a_page_that_cannot_be_read_is_an_error_and_not_a_panic() {
    for svg in ["", "<svg", "<svg/>"] {
        assert!(find(svg, "").is_err(), "{svg}");
    }
}

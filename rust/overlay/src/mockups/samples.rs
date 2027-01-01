//! Made-up pages, so the editor can be tried without a browser or an AI. The words are Vietnamese where a font could trip over them.

use fuse_contracts::*;
use fuse_ui::*;

use super::editor::Editor;
use super::live_page;

pub const PAPER: Color = Color::rgb(0xFA, 0xFA, 0xF7);
pub const CARD: Color = Color::rgb(0xE3, 0xEB, 0xDD);
pub const GREEN: Color = Color::rgb(0x0B, 0x4A, 0x3A);
pub const DARK: Color = Color::rgb(0x10, 0x18, 0x14);
pub const ORANGE_RED: Color = Color::rgb(0xFF, 0x45, 0x00);
/// The browser's own part above the page.
const BAR: f64 = 60.0;
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 700;

pub fn photo(width: i32, height: i32) -> Vec<u8> {
    let (w, h) = (width as f64, height as f64);
    let drawn = picture(width, height, 1.0, |canvas| {
        // Bands, so that every place of it is known by its colour.
        for i in 0..20 {
            let band = rect(0.0, h * i as f64 / 20.0, w, h / 20.0 + 1.0);
            canvas.fill_rect(band, Color::rgb(70 + i * 8, 130 + i * 5, 180 - i * 2));
        }
        canvas.fill_ellipse(pt(w * 0.6, h * 0.5), h * 0.25, h * 0.25, ORANGE_RED);
    });
    drawn.unwrap().to_image().encode_png().unwrap()
}

fn element(id: &str, kind: MockupKind, (x, y, w, h): (i32, i32, i32, i32), text: Option<&str>) -> MockupElement {
    MockupElement { id: id.into(), kind, bounds: PixelRect::new(x, y, w, h), text: text.map(Into::into), ..Default::default() }
}

/// A pricing page rebuilt from an 800 x 500 capture: a card with words and a button, and a photo kept from the capture.
pub fn pricing() -> Mockup {
    use MockupKind::*;
    let hex = |c: &str| Some(c.to_owned());
    Mockup {
        source: Screenshot::new(photo(800, 500), 800, 500, PixelRect::new(100, 100, 800, 500)),
        background_hex: "#F4F0E6".into(),
        elements: vec![
            MockupElement { fill_hex: hex("#F4F0E6"), ..element("bg", Box, (0, 0, 800, 500), None) },
            MockupElement { fill_hex: hex("#252421"), ..element("line", Line, (40, 90, 720, 2), None) },
            MockupElement {
                text_hex: hex("#252421"),
                font_size: 36.0,
                bold: true,
                ..element("title", Title, (40, 30, 400, 48), Some("Bảng giá"))
            },
            MockupElement { fill_hex: hex("#FFFFFF"), corner_radius: 16.0, ..element("card", Box, (40, 110, 340, 300), None) },
            MockupElement {
                text_hex: hex("#252421"),
                font_size: 18.0,
                ..element("text", Text, (64, 140, 300, 60), Some("Gói cơ bản cho nhóm nhỏ, đủ cho năm người."))
            },
            MockupElement {
                fill_hex: hex("#FF5C00"),
                text_hex: hex("#FFFFFF"),
                font_size: 18.0,
                corner_radius: 10.0,
                ..element("button", Button, (64, 330, 160, 48), Some("Mua ngay"))
            },
            MockupElement {
                corner_radius: 16.0,
                uses_source_pixels: true,
                ..element("photo", Image, (420, 110, 340, 300), Some("Ảnh đội ngũ"))
            },
        ],
        brand: ["#FF5C00", "#252421", "#F4F0E6"].map(Into::into).to_vec(),
        is_live: false,
        window_title: None,
        arranged: vec![],
        notes: vec![],
    }
}

/// What a review found on [`pricing`], in its image pixels.
pub fn pricing_flaws() -> Vec<DesignFlaw> {
    let flaw = |title: &str, fix: &str, severity, (x, y, w, h), why: &str| DesignFlaw {
        title: title.into(),
        fix: fix.into(),
        severity,
        bounds: PixelRect::new(x, y, w, h),
        why: why.into(),
        ..Default::default()
    };
    vec![
        flaw(
            "Nút mua quá nhỏ",
            "Tăng nút lên cao 56 px và rộng hơn chữ",
            FlawSeverity::Critical,
            (64, 330, 160, 48),
            "Khó bấm trên màn cảm ứng.",
        ),
        flaw("Tiêu đề sát đường kẻ", "Chừa 24 px dưới tiêu đề", FlawSeverity::Major, (40, 30, 400, 48), ""),
        flaw("Chữ mô tả hơi nhạt", "Dùng màu than đậm hơn", FlawSeverity::Minor, (64, 140, 300, 60), "Độ tương phản 3.9:1."),
    ]
}

/// A part of the live page. `kind`: as Windows names it; "" for a panel it does not list, "Picture" for one the browser tells of but
/// nobody named.
#[derive(Clone, Debug)]
pub struct Part {
    pub kind: &'static str,
    pub name: String,
    pub place: Rect,
    pub fill: Option<Color>,
    pub ink: Option<Color>,
    pub size: f64,
}

pub fn part(kind: &'static str, name: &str, place: Rect, fill: Option<Color>, ink: Option<(Color, f64)>) -> Part {
    Part { kind, name: name.into(), place, fill, ink: ink.map(|i| i.0), size: ink.map_or(0.0, |i| i.1) }
}

pub fn page() -> Vec<Part> {
    let mut all = vec![part("Text", "Fix things together", rect(60.0, 60.0, 460.0, 56.0), None, Some((DARK, 44.0)))];
    for (name, x) in [("Kettles", 60.0), ("Lamps", 360.0), ("Bikes", 660.0)] {
        all.extend([
            part("", name, rect(x, 180.0, 280.0, 220.0), Some(CARD), None),
            part("Image", &format!("{name} photo"), rect(x + 20.0, 200.0, 240.0, 90.0), Some(ORANGE_RED), None),
            part("Text", name, rect(x + 20.0, 305.0, 120.0, 30.0), None, Some((DARK, 22.0))),
            part("Text", "Bring it on Saturday", rect(x + 20.0, 345.0, 200.0, 22.0), None, Some((DARK, 16.0))),
        ]);
    }
    all.push(part("Button", "Book a seat", rect(60.0, 460.0, 180.0, 48.0), Some(GREEN), Some((Color::WHITE, 18.0))));
    all.push(part("Link", "See the dates", rect(280.0, 472.0, 120.0, 24.0), None, Some((GREEN, 17.0))));
    all
}

/// The page in a browser window at 100, 50 on the screen: the window's picture, and what Windows would say is on it.
pub fn window(page: &[Part]) -> (Screenshot, ForegroundApp, Vec<UiElement>) {
    let high = HEIGHT + BAR as i32;
    let drawn = picture(WIDTH, high, 1.0, |canvas| {
        canvas.fill_rect(rect(0.0, 0.0, WIDTH as f64, BAR), Color::rgb(128, 128, 128));
        canvas.fill_rect(rect(0.0, BAR, WIDTH as f64, HEIGHT as f64), PAPER);
        canvas.with_transform(Matrix::shift(0.0, BAR), |canvas| {
            for p in page {
                if let Some(fill) = p.fill {
                    canvas.fill_rounded(p.place, if p.kind == "Image" { 0.0 } else { 10.0 }, fill);
                }
                let Some(ink) = p.ink else { continue };
                let words = crate::panels::controls::line(&p.name, crate::drawing::ink::body(p.size));
                let middle = pt(p.place.x + (p.place.w - words.size().w) / 2.0, p.place.y + (p.place.h - words.size().h) / 2.0);
                canvas.text(if p.fill.is_none() { p.place.origin() } else { middle }, &words, ink);
            }
        });
    });
    let on_screen = |r: Rect| PixelRect::new(100 + r.x as i32, 50 + BAR as i32 + r.y as i32, r.w as i32, r.h as i32);
    let mut elements = vec![UiElement { id: 1, kind: "Button".into(), name: "Reload".into(), bounds: PixelRect::new(110, 60, 30, 30) }];
    for (i, p) in page.iter().filter(|p| !["", "Picture"].contains(&p.kind)).enumerate() {
        elements.push(UiElement { id: i as i32 + 2, kind: p.kind.into(), name: p.name.clone(), bounds: on_screen(p.place) });
    }
    let pictures = page.iter().filter(|p| p.kind == "Picture").map(|p| on_screen(p.place)).collect();
    let app = ForegroundApp {
        page: Some(WebPage { bounds: PixelRect::new(100, 50 + BAR as i32, WIDTH, HEIGHT), pictures, unnamed_controls: vec![] }),
        ..Default::default()
    };
    let png = drawn.unwrap().to_image().encode_png().unwrap();
    (Screenshot::new(png, WIDTH, high, PixelRect::new(100, 50, WIDTH, high)), app, elements)
}

pub fn build(page: &[Part]) -> Mockup {
    let (shot, app, elements) = window(page);
    live_page::build(&shot, &app, &elements).unwrap().unwrap()
}
pub fn live() -> Mockup {
    build(&page())
}

pub fn named<'a>(page: &'a Mockup, text: &str) -> &'a MockupElement {
    page.elements.iter().find(|e| e.text.as_deref() == Some(text) && e.kind != MockupKind::Box).unwrap()
}
pub fn panel<'a>(page: &'a Mockup, word: &str) -> &'a MockupElement {
    page.elements.iter().find(|e| e.kind == MockupKind::Box && e.text.as_ref().unwrap().starts_with(word)).unwrap()
}
pub fn bounds(editor: &Editor, id: &str) -> PixelRect {
    editor.find(id).unwrap().bounds
}

//! Turns a model's answer into an exact place.

use std::sync::LazyLock;

use fuse_contracts::{PixelPoint, PixelRect, PointResolver, PointTarget, ScreenContext, UiElement};
use regex::Regex;

use crate::{distance, win};

// Pixels on a 1200 px high monitor. Larger monitors scale them up.
const SAME_NAME_REACH: f64 = 40.0;
const EDGE_REACH: f64 = 6.0;
const SMALL_SIDE: f64 = 64.0;
/// A bigger control holds other things, so a point inside it does not mean the control itself.
const MAX_WIDTH_SHARE: f64 = 0.35;
const MAX_HEIGHT_SHARE: f64 = 0.15;

/// Returns the control's screen rectangle, or a 1x1 rectangle at the model's own point when no control clearly is what it meant.
/// Canvas content always ends up as the plain point.
#[derive(Clone, Copy, Debug, Default)]
pub struct ControlResolver;

impl PointResolver for ControlResolver {
    fn resolve(&self, context: &ScreenContext, target: &PointTarget) -> PixelRect {
        let screen = context.screenshot.screen_bounds;
        let named = target.element_id.and_then(|id| context.elements.iter().find(|e| e.id == id));
        if let Some(exact) = named.and_then(|e| e.bounds.intersect(screen)) {
            return exact;
        }
        let point = context.screenshot.to_screen(target.image_point);
        meant(&context.elements, screen, point, &target.label).unwrap_or(PixelRect::new(point.x, point.y, 1, 1))
    }
}

struct Candidate<'a> {
    element: &'a UiElement,
    /// The part of it on this monitor.
    shown: PixelRect,
    distance: f64,
}

/// The control the point and label clearly mean, if there is one.
fn meant(elements: &[UiElement], screen: PixelRect, point: PixelPoint, label: &str) -> Option<PixelRect> {
    let scale = (f64::from(screen.height) / 1200.0).max(1.0);
    let near = near(elements, screen, point, SAME_NAME_REACH * scale);
    let label = normalize(label);
    let has_the_name = || near.iter().find(|c| is_same_name(&normalize(&c.element.name), &label));
    let under = || {
        let is_meant = |r| is_small(r, scale) || is_near_middle(r, point);
        near.iter().find(|c| c.distance == 0.0 && is_meant(c.element.bounds))
    };
    // Just beside a small control: only when the point is not inside anything else.
    let beside = || near.first().filter(|c| c.distance > 0.0 && c.distance <= EDGE_REACH * scale && is_small(c.element.bounds, scale));
    has_the_name().or_else(under).or_else(beside).map(|c| c.shown)
}

/// The controls within reach that are no containers, nearest first and small ones before large ones.
fn near(elements: &[UiElement], screen: PixelRect, point: PixelPoint, reach: f64) -> Vec<Candidate<'_>> {
    let is_container = |r: PixelRect| {
        f64::from(r.width) > f64::from(screen.width) * MAX_WIDTH_SHARE || f64::from(r.height) > f64::from(screen.height) * MAX_HEIGHT_SHARE
    };
    let mut near: Vec<_> = elements
        .iter()
        .filter(|e| !is_container(e.bounds))
        .filter_map(|element| {
            let shown = element.bounds.intersect(screen)?;
            Some(Candidate { element, shown, distance: distance(element.bounds, point) })
        })
        .filter(|c| c.distance <= reach)
        .collect();
    near.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.element.bounds.area().cmp(&b.element.bounds.area())));
    near
}

fn is_small(r: PixelRect, scale: f64) -> bool {
    f64::from(r.width) <= SMALL_SIDE * scale && f64::from(r.height) <= SMALL_SIDE * scale
}

/// The model aims at the middle of what it means. Off-center in a long row usually means something inside the row.
fn is_near_middle(r: PixelRect, p: PixelPoint) -> bool {
    let middle = r.center();
    (p.x - middle.x).abs() * 4 <= r.width && (p.y - middle.y).abs() * 4 <= r.height
}

/// "Save" matches "Save (Ctrl+S)" and "Save file", but not "Autosave".
fn is_same_name(a: &str, b: &str) -> bool {
    let holds = |long: &str, short: &str| format!(" {long} ").contains(&format!(" {short} "));
    !a.is_empty() && !b.is_empty() && (holds(a, b) || holds(b, a))
}

/// Lowercase words without Vietnamese marks, shortcuts in brackets or punctuation. Empty, which matches nothing, for a text Windows
/// cannot take apart.
fn normalize(text: &str) -> String {
    static SHORTCUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)").expect("a fixed pattern"));
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Mn}+").expect("a fixed pattern"));
    static BETWEEN_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{Nd}]+").expect("a fixed pattern"));

    let text = SHORTCUT.replace_all(text, " ").replace(['đ', 'Đ'], "d");
    let apart = win::decomposed(&text).unwrap_or_default();
    let plain = MARKS.replace_all(&apart, "").to_lowercase();
    BETWEEN_WORDS.replace_all(&plain, " ").trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fuse_contracts::{ForegroundApp, Screenshot};

    const MONITOR: PixelRect = PixelRect::new(0, 0, 1920, 1200);
    const SAVE: PixelRect = PixelRect::new(100, 100, 24, 24);
    const UNDO: PixelRect = PixelRect::new(128, 100, 24, 24);
    const LAYER: PixelRect = PixelRect::new(20, 300, 400, 30);
    const PANEL: PixelRect = PixelRect::new(500, 150, 1400, 1000);

    fn element(id: i32, kind: &str, name: &str, bounds: PixelRect) -> UiElement {
        UiElement { id, kind: kind.into(), name: name.into(), bounds }
    }

    fn resolve_in(screenshot: Screenshot, elements: Vec<UiElement>, at: PixelPoint, label: &str, id: Option<i32>) -> PixelRect {
        let context = ScreenContext { screenshot, app: ForegroundApp::default(), elements };
        ControlResolver.resolve(&context, &PointTarget { element_id: id, image_point: at, label: label.into() })
    }

    fn resolve(x: i32, y: i32, label: &str, id: Option<i32>) -> PixelRect {
        let elements = vec![
            element(1, "Button", "Save (Ctrl+S)", SAVE),
            element(2, "Button", "Undo", UNDO),
            element(3, "ListItem", "Layer 1", LAYER),
            element(4, "Custom", "Canvas", PANEL),
        ];
        resolve_in(Screenshot::new([], 1920, 1200, MONITOR), elements, PixelPoint::new(x, y), label, id)
    }

    fn bare(x: i32, y: i32) -> PixelRect {
        PixelRect::new(x, y, 1, 1)
    }

    #[test]
    fn the_control_the_model_named_wins_over_its_point() {
        assert_eq!(resolve(900, 900, "Save", Some(2)), UNDO);
    }

    #[test]
    fn a_named_control_may_be_large() {
        assert_eq!(resolve(0, 0, "", Some(4)), PANEL);
    }

    #[test]
    fn an_id_that_is_not_in_the_list_falls_back_to_the_point() {
        assert_eq!(resolve(900, 900, "Headline", Some(99)), bare(900, 900));
    }

    #[test]
    fn a_matching_name_nearby_beats_the_control_under_the_point() {
        assert_eq!(resolve(135, 110, "Save", None), SAVE);
    }

    #[test]
    fn a_matching_name_far_away_is_something_else() {
        assert_eq!(resolve(900, 900, "Save", None), bare(900, 900));
    }

    #[test]
    fn an_unknown_label_takes_the_small_control_under_the_point() {
        assert_eq!(resolve(150, 102, "Hoàn tác", None), UNDO);
    }

    #[test]
    fn a_point_just_beside_a_small_control_takes_it() {
        assert_eq!(resolve(156, 110, "Hoàn tác", None), UNDO);
    }

    #[test]
    fn a_point_a_little_further_away_stays() {
        assert_eq!(resolve(165, 110, "Hoàn tác", None), bare(165, 110));
    }

    #[test]
    fn a_point_inside_a_large_container_stays() {
        assert_eq!(resolve(1200, 650, "Canvas", None), bare(1200, 650));
    }

    #[test]
    fn the_middle_of_a_row_is_the_row_but_its_end_is_something_in_it() {
        assert_eq!(resolve(230, 315, "hàng này", None), LAYER);
        assert_eq!(resolve(410, 315, "eye icon", None), bare(410, 315));
    }

    #[test]
    fn works_on_a_shrunken_capture_of_a_monitor_left_of_the_primary() {
        let shot = Screenshot::new([], 2576, 1449, PixelRect::new(-3840, 0, 3840, 2160));
        let button = PixelRect::new(-1940, 1060, 48, 48);
        let at = shot.to_image(button.center());
        assert_eq!(resolve_in(shot, vec![element(1, "Button", "Export", button)], at, "Xuất", None), button);
    }

    #[test]
    fn a_control_reaching_past_the_monitor_is_cut_at_its_edge() {
        let pin = element(1, "Button", "Pin", PixelRect::new(-10, 500, 30, 24));
        let shot = Screenshot::new([], 1920, 1200, MONITOR);
        assert_eq!(resolve_in(shot, vec![pin], PixelPoint::new(0, 0), "", Some(1)), PixelRect::new(0, 500, 20, 24));
    }

    #[test]
    fn compares_names_by_whole_words() {
        for (a, b, same) in [
            ("Save", "Save (Ctrl+S)", true),
            ("Save", "Save As...", true),
            ("Save", "Autosave", false),
            ("chèn ảnh", "Chèn Ảnh", true),
            ("Đổi màu", "doi mau nen", true),
            ("", "Save", false),
            ("...", "Save", false),
        ] {
            assert_eq!(is_same_name(&normalize(a), &normalize(b)), same, "{a} / {b}");
        }
    }
}

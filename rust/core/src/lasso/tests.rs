use super::*;

const MONITOR: PixelRect = PixelRect::new(0, 0, 1920, 1200);

const fn p(x: i32, y: i32) -> PixelPoint {
    PixelPoint::new(x, y)
}

pub fn circle() -> Vec<PixelPoint> {
    arc(360.0)
}
pub fn arc(degrees: f64) -> Vec<PixelPoint> {
    wobbly(p(500, 500), (120.0, 120.0), degrees, 0.0, 40.0)
}
pub fn ellipse(center: PixelPoint, rx: f64, ry: f64) -> Vec<PixelPoint> {
    wobbly(center, (rx, ry), 360.0, 0.0, 40.0)
}

fn wobbly(center: PixelPoint, (rx, ry): (f64, f64), degrees: f64, wobble: f64, start: f64) -> Vec<PixelPoint> {
    (0..=120)
        .map(|i| {
            let angle = (start + degrees * f64::from(i) / 120.0).to_radians();
            let r = 1.0 + wobble * (angle * 5.0).sin() + wobble * (angle * 3.0).cos();
            let along = |radius: f64, part: f64| (radius * r * part).round_ties_even() as i32;
            p(center.x + along(rx, angle.cos()), center.y + along(ry, angle.sin()))
        })
        .collect()
}

/// Straight lines through the corners, with a point about every 5 pixels.
fn path(corners: &[PixelPoint]) -> Vec<PixelPoint> {
    let mut points = vec![corners[0]];
    for pair in corners.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((distance(a, b) / 5.0) as i32).max(1);
        points.extend((1..=steps).map(|i| p(a.x + (b.x - a.x) * i / steps, a.y + (b.y - a.y) * i / steps)));
    }
    points
}

fn found(stroke: &[PixelPoint]) -> Option<LassoGesture> {
    detect(stroke, MONITOR)
}

#[test]
fn closed_loops_of_every_size() {
    for (rx, ry) in [(15.0, 15.0), (40.0, 25.0), (120.0, 120.0), (600.0, 35.0), (30.0, 400.0), (900.0, 560.0)] {
        let bounds = found(&ellipse(p(960, 600), rx, ry)).unwrap_or_else(|| panic!("{rx} x {ry}")).bounds;
        let is_near = |side: i32, radius: f64| (radius * 2.0 - 2.0..=radius * 2.0 + 3.0).contains(&f64::from(side));
        assert!(is_near(bounds.width, rx) && is_near(bounds.height, ry), "{rx} x {ry} gave {bounds:?}");
    }
}

#[test]
fn wobbly_loops_from_any_start_in_either_direction() {
    for start in [0.0, 90.0, 200.0] {
        for degrees in [350.0, -350.0] {
            assert!(found(&wobbly(p(500, 500), (150.0, 100.0), degrees, 0.12, start)).is_some(), "{start} {degrees}");
        }
    }
}

#[test]
fn how_much_of_a_circle_counts_as_closed() {
    for (degrees, is_closed) in [(180.0, false), (270.0, false), (300.0, false), (340.0, true), (400.0, true), (440.0, true), (720.0, true)]
    {
        assert_eq!(found(&arc(degrees)).is_some(), is_closed, "{degrees}");
    }
}

#[test]
fn straight_sided_and_bent_loops() {
    assert!(found(&path(&[p(100, 100), p(700, 100), p(700, 400), p(100, 400), p(100, 100)])).is_some());
    // An L whose middle lies outside the shape.
    let bent = [p(100, 100), p(160, 100), p(160, 640), p(700, 640), p(700, 700), p(100, 700), p(100, 100)];
    assert!(found(&path(&bent)).is_some());
}

#[test]
fn tails_past_the_closing_point_are_cut_off() {
    // A square of 200 with both ends running on 150 past the corner where they cross.
    let bounds = found(&path(&[p(150, 300), p(500, 300), p(500, 500), p(300, 500), p(300, 150)])).unwrap().bounds;
    assert!((295..=300).contains(&bounds.x) && (295..=300).contains(&bounds.y), "{bounds:?}");
    assert!((200..=207).contains(&bounds.width) && (200..=207).contains(&bounds.height), "{bounds:?}");
}

#[test]
fn strokes_that_are_not_loops() {
    let none: [(&str, Vec<PixelPoint>); 8] = [
        ("a click", vec![p(5, 5)]),
        ("a tiny move", vec![p(5, 5), p(6, 6), p(5, 5)]),
        ("a straight line", path(&[p(100, 100), p(800, 130)])),
        ("a retraced line", path(&[p(100, 100), p(800, 400), p(104, 106)])),
        ("a U", path(&[p(100, 100), p(100, 500), p(400, 500), p(400, 100)])),
        ("a C", path(&[p(600, 100), p(100, 100), p(100, 500), p(600, 500)])),
        ("a zigzag", path(&[p(100, 100), p(400, 150), p(100, 200), p(400, 250), p(100, 300)])),
        ("a circle too small to be meant", ellipse(p(500, 500), 6.0, 6.0)),
    ];
    for (what, stroke) in none {
        assert_eq!(found(&stroke), None, "{what}");
    }
}

#[test]
fn size_decides_between_suggestions_and_the_board() {
    assert!(!found(&circle()).unwrap().is_large());
    assert!(found(&ellipse(p(960, 600), 900.0, 560.0)).unwrap().is_large());
}

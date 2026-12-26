use super::*;

pub(crate) fn screen(width: i32, height: i32, scale: f64, x: i32, y: i32) -> MonitorArea {
    let taskbar = (48.0 * scale) as i32;
    MonitorArea { bounds: PixelRect::new(x, y, width, height), work: PixelRect::new(x, y, width, height - taskbar), scale }
}

fn monitors() -> [MonitorArea; 6] {
    [
        screen(1920, 1200, 1.0, 0, 0),
        screen(1920, 1200, 1.25, 0, 0),
        screen(2560, 1440, 1.5, 1920, -200),
        screen(1920, 1080, 1.0, -1920, 120),
        screen(1366, 768, 1.0, 0, -768),
        screen(3840, 2160, 2.0, -3840, 0),
    ]
}

fn inside(inner: PixelRect, outer: PixelRect) -> bool {
    inner.x >= outer.x && inner.y >= outer.y && inner.right() <= outer.right() && inner.bottom() <= outer.bottom()
}

#[test]
fn labels_in_the_corners_stay_on_screen_and_off_their_target() {
    for m in monitors() {
        let PixelRect { x, y, width: w, height: h } = m.bounds;
        for (tx, ty) in [(x, y), (x + w - 40, y), (x, y + h - 20), (x + w - 40, y + h - 20)] {
            let target = PixelRect::new(tx, ty, 40, 20);
            let first = label(target, (220, 30), &m, &[], &[]);
            assert!(inside(first, m.bounds));
            assert!(!overlap(first, target));
            assert!(!overlap(first, label(target, (220, 30), &m, &[first], &[])));
        }
    }
}

#[test]
fn a_label_keeps_off_what_another_mark_is_about_while_there_is_room() {
    let m = screen(1920, 1200, 1.0, 0, 0);
    let target = PixelRect::new(600, 600, 100, 40);
    let above = label(target, (100, 30), &m, &[], &[]);
    let moved = label(target, (100, 30), &m, &[], &[above]);
    assert!(!overlap(above, moved));
    // With everything around it spoken for, it takes the first place again rather than none.
    assert_eq!(label(target, (100, 30), &m, &[], &[PixelRect::new(0, 0, 1920, 1200)]), above);
}

#[test]
fn image_pixels_map_to_the_screen_they_were_captured_from() {
    // A 4K monitor left of and above the primary one, captured at two thirds size.
    let shot = Screenshot::new([], 2576, 1449, PixelRect::new(-3840, -300, 3840, 2160));
    assert_eq!(to_screen(&shot, PixelRect::new(0, 0, 2576, 1449)), shot.screen_bounds);
    let half = to_screen(&shot, PixelRect::new(1288, 0, 1288, 1449));
    assert_eq!((half.x, half.right()), (-1920, 0));
}

#[test]
fn a_point_between_monitors_belongs_to_the_nearest_one() {
    let (left, right) = (screen(1920, 1080, 1.0, -1920, 0), screen(1920, 1200, 1.5, 0, 0));
    assert_eq!(monitor_at(&[left, right], PixelPoint::new(-500, 1150)), left);
    assert_eq!(primary(&[left, right]), right);
}

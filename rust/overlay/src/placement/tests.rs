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
fn a_panel_stays_on_screen_and_off_tia_wherever_she_is() {
    for m in monitors() {
        let b = m.bounds;
        for size in [Size::new(200.0, 60.0), Size::new(300.0, 230.0), Size::new(300.0, 420.0)] {
            for (i, j) in (0..=8).flat_map(|i| (0..=8).map(move |j| (i, j))) {
                let at = keep_tia(PixelPoint::new(b.x + b.width * i / 8, b.y + b.height * j / 8), &m);
                let tia = tia_body(at, &m);
                assert!(inside(tia, m.work));
                let place = panel(tia, size, &m, None, false);
                assert!(inside(place.bounds, m.work), "{place:?} on {m:?}");
                assert!(!overlap(place.bounds, tia), "{place:?} covers Tia at {tia:?}");
            }
        }
    }
}

#[test]
fn a_panel_taller_than_the_screen_keeps_to_the_roomier_side_and_scrolls() {
    let m = screen(1366, 768, 1.0, 0, 0);
    let place = panel(tia_body(PixelPoint::new(600, 600), &m), Size::new(300.0, 5000.0), &m, None, false);
    assert_eq!(place.side, PanelSide::Above);
    assert_eq!(place.room, place.bounds.height);
    assert!(inside(place.bounds, m.work));
}

#[test]
fn a_panel_hung_from_the_island_is_centred_under_it() {
    let m = screen(1920, 1200, 1.0, 0, 0);
    let place = panel(PixelRect::new(900, 0, 120, 34), Size::new(400.0, 300.0), &m, None, true);
    assert_eq!((place.side, place.bounds.center().x), (PanelSide::Below, 960));
}

#[test]
fn the_pointing_tip_touches_the_target_and_tia_stays_off_it() {
    for m in monitors() {
        let PixelRect { x, y, width: w, height: h } = m.bounds;
        let (bw, bh) = ((90.0 * m.scale) as i32, (32.0 * m.scale) as i32);
        for target in [
            PixelRect::new(x + 4, y + 4, bw, bh),
            PixelRect::new(x + w - bw - 4, y + 4, bw, bh),
            PixelRect::new(x + 4, y + h - bh - 60, bw, bh),
            PixelRect::new(x + w - bw - 4, y + h - bh - 60, bw, bh),
            PixelRect::new(x + w / 2, y + h / 2, bw, bh),
            PixelRect::new(x + w / 2, y, bw, h),
        ] {
            let (at, direction) = pointing(target, &m);
            assert!(inside(tia_body(at, &m), m.work));
            let offset = tip_offset(direction);
            let (tip_x, tip_y) = (at.x as f64 + offset.x * m.scale, at.y as f64 + offset.y * m.scale);
            let dx = (target.x as f64 - tip_x).max(tip_x - target.right() as f64).max(0.0);
            let dy = (target.y as f64 - tip_y).max(tip_y - target.bottom() as f64).max(0.0);
            assert!(dx.hypot(dy) <= 12.0 * m.scale, "The tip is {dx:.0},{dy:.0} away from {target:?} ({direction:?}).");
            assert!(dx > 0.0 || dy > 0.0, "The tip covers the target.");
        }
    }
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
fn the_review_opens_beside_the_circled_region() {
    let size = Size::new(300.0, 300.0);
    for m in monitors() {
        let PixelRect { x, y, width: w, height: h } = m.bounds;
        for region in [
            PixelRect::new(x + w / 4, y + h / 4, w / 3, h / 3),
            PixelRect::new(x + w / 2, y + h / 2, w / 2, h / 3),
            PixelRect::new(x, y, w / 2, h / 2),
        ] {
            let tia = tia_body(beside_region(region, size, region.center(), &m), &m);
            let place = panel(tia, size, &m, Some(region), false).bounds;
            assert!(!overlap(tia, region) && !overlap(place, region) && !overlap(place, tia), "{region:?} on {m:?}");
        }
    }
}

#[test]
fn tia_keeps_off_the_cursor_in_every_corner() {
    let m = screen(1920, 1080, 1.25, -1920, 0);
    for (x, y) in [(-1920, 0), (-1, 0), (-1920, 1079), (-1, 1079), (-900, 500)] {
        let cursor = PixelPoint::new(x, y);
        let body = tia_body(beside_cursor(cursor, &m), &m);
        assert!(inside(body, m.work) && !body.contains(cursor));
    }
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

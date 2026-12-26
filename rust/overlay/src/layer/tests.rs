use fuse_contracts::MarkKind;
use fuse_ui::{Button, Color, Mods, advance, stop_the_clock};

use super::*;
use crate::drawing::marks::{HINT_FADE, HINT_STAYS, STROKE_PAD};
use crate::island::view::MENU_HEIGHT;
use crate::placement::label;
use crate::stage::offscreen::{Desktop, color_at, plain, screen};

const TOP: ScreenEdge = ScreenEdge::Top;

const fn at(x: i32, y: i32) -> PixelPoint {
    PixelPoint::new(x, y)
}
const fn area(x: i32, y: i32, w: i32, h: i32) -> PixelRect {
    PixelRect::new(x, y, w, h)
}
const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn on(desk: &Rc<Desktop>) -> Rc<ScreenLayer> {
    stop_the_clock();
    ScreenLayer::new(desk.clone()).unwrap()
}
fn idle_on(desk: &Rc<Desktop>) -> Rc<ScreenLayer> {
    let layer = on(desk);
    layer.set_mood(MascotMood::Idle);
    layer
}
fn hear(layer: &ScreenLayer) -> Rc<RefCell<Vec<LayerEvent>>> {
    let heard: Rc<RefCell<Vec<LayerEvent>>> = Rc::default();
    let to = heard.clone();
    layer.listen(move |e| to.borrow_mut().push(e));
    heard
}
fn flag() -> (Rc<Cell<bool>>, impl FnOnce() + 'static) {
    let is_done = Rc::new(Cell::new(false));
    let to = is_done.clone();
    (is_done, move || to.set(true))
}
fn corner(r: PixelRect) -> PixelPoint {
    at(r.x, r.y)
}
fn mark(kind: MarkKind, target: PixelRect, text: Option<&str>) -> CanvasMark {
    CanvasMark { kind, target, text: text.map(str::to_owned), color: None }
}

#[test]
fn pointing_sends_the_brush_out_on_the_cord_and_paints_the_target_left_to_right() {
    let monitor = screen(1920, 1080, 1.25, -1920, 0);
    let desk = Desktop::new(&[monitor, screen(1920, 1200, 1.0, 0, 0)]);
    desk.motion.set(true);
    let layer = on(&desk);
    layer.set_mood(MascotMood::Talking);
    let home = layer.tia_body();
    assert_eq!(island_spot(&desk.monitors()[1], TOP, 0.5), corner(home));
    let (is_done, done) = flag();
    layer.point_at(area(-600, 300, 110, 36), done);
    let shown: Vec<_> = layer.canvases().into_iter().filter(|c| !c.is_empty()).collect();
    let [canvas] = &shown[..] else { panic!("{} canvases", shown.len()) };
    assert_eq!(*canvas.monitor(), monitor);
    // Tia stays in the island; only the brush travels.
    assert_eq!(home, layer.tia_body());
    let pad = (STROKE_PAD * 1.25_f64).round() as i32;
    assert_eq!(canvas.brush_state().stroke, Some(area(-600 - pad, 300 - pad, 110 + pad * 2, 36 + pad * 2)));
    layer.step_paint(0.25);
    assert!(canvas.brush_state().painted == 0.0 && canvas.brush_state().tip.unwrap().x > -600 - pad);
    layer.step_paint(0.75);
    assert!((canvas.brush_state().painted - 0.5).abs() < 0.001);
    assert!((-600..=-490).contains(&canvas.brush_state().tip.unwrap().x));
    assert!(!is_done.get());
    layer.step_paint(1.0);
    assert!(is_done.get() && layer.is_pointing());
    assert_eq!((canvas.brush_state().painted, layer.tia_body()), (1.0, home));
    // She holds the cord as she is, talking on.
    assert_eq!(layer.tia().mood(), MascotMood::Talking);

    // The pointer going to the other screen does not take the island away from a stroke it holds.
    desk.cursor.set(Some(at(-900, 500)));
    layer.follow_pointer();
    assert_eq!((layer.tia_body(), canvas.brush_state().painted), (home, 1.0));
    // Put to rest, she stays in sight while the brush is out.
    layer.set_mood(MascotMood::Idle);
    assert!(layer.is_pointing() && layer.tia().mood() == MascotMood::Idle);
    layer.end_pointing();
    // At rest she stays home, idle, and the island goes where the pointer is.
    layer.follow_pointer();
    assert_eq!(corner(layer.tia_body()), island_spot(&monitor, TOP, 0.5));
    assert!(desk.visible(Layer::Canvas).is_none());
}

#[test]
fn the_stroke_is_down_after_its_time_and_paint_is_on_the_screen() {
    let desk = Desktop::plain();
    desk.motion.set(true);
    let layer = idle_on(&desk);
    let (is_done, done) = flag();
    let target = area(500, 600, 200, 60);
    layer.point_at(target, done);
    advance(PAINT_TIME - ms(60));
    assert!(!is_done.get());
    advance(ms(120));
    assert!(is_done.get());
    let picture = desk.picture(target, plain);
    let [r, _, b] = color_at(&picture, 60, 10);
    assert!(r > 220 && b < 150, "No orange over the target: {r} {b}");
}

#[test]
fn cancelling_or_replacing_a_flight_never_leaves_anyone_waiting() {
    let desk = Desktop::plain();
    desk.motion.set(true);
    let layer = on(&desk);
    layer.set_mood(MascotMood::Talking);
    let (first, done) = flag();
    let id = layer.point_at(area(100, 100, 50, 20), done);
    layer.cancel_pointing(id);
    assert!(first.get() && !layer.is_pointing());

    let (second, done) = flag();
    layer.point_at(area(100, 100, 50, 20), done);
    let (third, done) = flag();
    layer.point_at(area(1500, 900, 50, 20), done);
    assert!(second.get() && !third.get());
    // A late cancel of an older one leaves the newer alone.
    layer.cancel_pointing(id);
    assert!(!third.get());
    layer.step_paint(1.0);
    assert!(third.get() && layer.is_pointing());
}

const KINDS: [MarkKind; 6] = [MarkKind::Circle, MarkKind::Box, MarkKind::Arrow, MarkKind::Underline, MarkKind::Highlight, MarkKind::Note];

#[test]
fn marks_go_to_the_monitor_they_are_on_and_labels_never_overlap() {
    let (left, right) = (screen(1920, 1080, 1.5, -1920, 0), screen(1920, 1200, 1.0, 0, 0));
    let desk = Desktop::new(&[left, right]);
    let layer = on(&desk);
    let mut marks: Vec<_> =
        KINDS.iter().enumerate().map(|(i, k)| mark(*k, area(300 + i as i32 * 30, 300, 120, 40), Some(&format!("Nhãn {k:?}")))).collect();
    marks.push(CanvasMark { color: Some(Color::rgb(0, 0, 255)), ..mark(MarkKind::Box, area(-800, 400, 100, 40), Some("2")) });
    layer.show_marks(marks);
    let labels = |m| layer.canvases().iter().find(|c| *c.monitor() == m).unwrap().labels();
    assert_eq!((labels(left).len(), labels(right).len()), (1, KINDS.len()));
    let all = labels(right);
    for (i, a) in all.iter().enumerate() {
        assert!(all[i + 1..].iter().all(|b| !overlap(*a, *b)), "{:?} is covered", KINDS[i]);
    }
    layer.show_marks(vec![]);
    assert!(desk.visible(Layer::Canvas).is_none());
}

#[test]
fn a_mark_is_drawn_exactly_around_its_target_at_every_scale() {
    for scale in [1.0, 1.25, 1.5] {
        let monitor = screen(1200, 800, scale, -1200, -100);
        let desk = Desktop::new(&[monitor]);
        let layer = on(&desk);
        layer.show_marks(vec![mark(MarkKind::Highlight, area(-900, 200, 200, 100), None)]);
        let picture = desk.picture(monitor.bounds, plain);
        let is_marked = |x, y| color_at(&picture, x, y) != color_at(&picture, 10, 10);
        assert_eq!([(296, 350), (304, 350), (496, 396), (504, 396)].map(|(x, y)| is_marked(x, y)), [false, true, true, false], "{scale}");
    }
}

#[test]
fn every_kind_of_mark_leaves_ink_by_its_target() {
    for kind in KINDS {
        let desk = Desktop::plain();
        let layer = on(&desk);
        layer.show_marks(vec![mark(kind, area(800, 500, 160, 50), Some("Tight"))]);
        let picture = desk.picture(area(680, 380, 400, 290), plain);
        let paper = color_at(&picture, 0, 0);
        let inked = (0..290).flat_map(|y| (0..400).map(move |x| (x, y))).filter(|(x, y)| color_at(&picture, *x, *y) != paper).count();
        assert!(inked > 500, "{kind:?}: {inked}");
    }
}

#[test]
fn a_long_trail_is_continuous_and_clears() {
    let monitor = screen(1000, 700, 1.25, -1000, 0);
    let desk = Desktop::new(&[monitor]);
    let layer = on(&desk);
    let points: Vec<_> = (0..900).map(|i| at(-900 + i * 800 / 900, 350)).collect();
    points.chunks(7).for_each(|c| layer.add_trail(c));
    let picture = desk.picture(monitor.bounds, plain);
    assert!((105..890).step_by(5).all(|x| color_at(&picture, x, 350) == [0xFF, 0x5C, 0]));
    layer.clear_trail();
    assert!(desk.visible(Layer::Canvas).is_none());
    assert_eq!(layer.last_loop(), Some(area(-900, 350, 800, 1)));
}

#[test]
fn a_missed_loop_fades_with_a_hint_clear_of_tia_and_the_next_one_starts_fresh() {
    let desk = Desktop::plain();
    let layer = idle_on(&desk);
    layer.add_trail(&[at(900, 60), at(960, 60), at(1000, 90)]);
    layer.miss_trail("Close the loop");
    let canvas = layer.canvases()[0].clone();
    assert_eq!((canvas.missed(), layer.last_loop()), (1, None));
    assert!(desk.visible(Layer::Canvas).is_some());
    // Another drawn while that one still fades is its own.
    advance(ms(500));
    layer.add_trail(&[at(200, 700), at(260, 720)]);
    assert_eq!(canvas.missed(), 1);
    layer.clear_trail();
    advance(HINT_STAYS + HINT_FADE);
    assert_eq!(canvas.missed(), 0);
    assert!(desk.visible(Layer::Canvas).is_none());
    // The hint goes where a label goes: off what it is told to keep off.
    let hint = label(area(900, 60, 101, 31), (140, 24), &desk.monitors()[0], &[layer.tia_body()], &[]);
    assert!(!overlap(hint, layer.tia_body()));
}

#[test]
fn the_glow_follows_the_cursor_and_tia_stays_with_an_open_panel() {
    let desk = Desktop::plain();
    let layer = on(&desk);
    let heard = hear(&layer);
    layer.set_mood(MascotMood::Listening);
    layer.set_glow(true);
    assert!(heard.borrow().contains(&LayerEvent::Moment(UiMoment::KeysHeld)));
    assert_eq!(layer.island().state(), IslandState::Menu);
    assert_eq!(desk.visible(Layer::Glow).unwrap().bounds().center(), desk.cursor.get().unwrap());
    desk.cursor.set(Some(at(700, 800)));
    advance(ms(40));
    assert_eq!(desk.visible(Layer::Glow).unwrap().bounds().center(), at(700, 800));
    layer.set_glow(false);

    layer.set_has_panel(true);
    let before = layer.tia_body();
    desk.cursor.set(Some(at(200, 200)));
    layer.set_glow(true);
    assert_eq!(before, layer.tia_body());
    layer.set_glow(false);
    assert!(desk.visible(Layer::Glow).is_none());
}

#[test]
fn a_fullscreen_game_or_video_hides_the_resting_island_and_calling_fuse_brings_it_back() {
    let (left, right) = (screen(1920, 1080, 1.0, -1920, 0), screen(1920, 1200, 1.0, 0, 0));
    let desk = Desktop::new(&[left, right]);
    desk.cursor.set(Some(at(600, 500)));
    let layer = idle_on(&desk);
    let is_seen = || desk.visible(Layer::Tia).is_some();
    // A game on the other screen leaves this one alone.
    desk.fullscreen.set(Some(left));
    layer.follow_pointer();
    assert!(!layer.is_away() && is_seen());
    desk.fullscreen.set(Some(right));
    layer.follow_pointer();
    assert!(layer.is_away() && !is_seen());
    layer.set_mood(MascotMood::Thinking);
    assert!(!is_seen());

    layer.set_glow(true);
    assert!(!layer.is_away() && is_seen());
    layer.follow_pointer();
    assert!(is_seen());
    layer.set_glow(false);
    layer.follow_pointer();
    assert!(!is_seen());

    // A panel brings it back too, and it stays while the panel is open.
    layer.set_has_panel(true);
    layer.follow_pointer();
    assert!(is_seen());
    layer.set_has_panel(false);
    desk.fullscreen.set(None);
    layer.follow_pointer();
    assert!(!layer.is_away() && is_seen());
}

#[test]
fn coming_back_after_a_fullscreen_app_the_island_drops_out_of_the_edge_again() {
    let desk = Desktop::plain();
    let layer = idle_on(&desk);
    layer.island().set_motion_on(true);
    layer.island().set_driven(false);
    desk.fullscreen.set(Some(desk.monitors()[0]));
    layer.follow_pointer();
    assert!(layer.is_away());
    desk.fullscreen.set(None);
    layer.follow_pointer();
    assert!(layer.island().plan().is_some_and(|p| p.is_appearing));
    assert!(layer.island().drawn().h < 1.0);
}

#[test]
fn the_island_sits_centred_at_the_top_of_the_screen_the_pointer_is_on() {
    let (left, right) = (screen(1920, 1080, 1.25, -1920, 0), screen(2560, 1440, 1.38, 0, 0));
    let desk = Desktop::new(&[left, right]);
    desk.cursor.set(Some(at(-500, 600)));
    let layer = idle_on(&desk);
    let island = desk.visible(Layer::Tia).unwrap();
    assert!((island.bounds().center().x - left.bounds.center().x).abs() <= 1);
    // Flush with the top edge: no gap.
    assert_eq!((island.bounds().y, layer.tia_body()), (0, area(-1030, 0, 140, 42)));
    let heard = hear(&layer);
    layer.island().click();
    assert_eq!(*heard.borrow(), [LayerEvent::TiaClicked]);

    let moves = || heard.borrow().iter().filter(|e| **e == LayerEvent::TiaMoved).count();
    desk.cursor.set(Some(at(1200, 700)));
    layer.follow_pointer();
    assert_eq!((moves(), corner(layer.tia_body())), (1, island_spot(&right, TOP, 0.5)));
    assert!((1279..=1281).contains(&island.bounds().center().x));
    // Something open on it keeps it where it is.
    layer.set_has_panel(true);
    desk.cursor.set(Some(at(-500, 600)));
    layer.follow_pointer();
    assert_eq!(moves(), 1);
}

#[test]
fn unplugging_a_monitor_brings_tia_back_and_redraws_marks() {
    let (left, right) = (screen(1920, 1080, 1.0, -1920, 0), screen(1920, 1200, 1.0, 0, 0));
    let desk = Desktop::new(&[left, right]);
    desk.cursor.set(Some(at(-900, 500)));
    let layer = idle_on(&desk);
    layer.show_marks(vec![mark(MarkKind::Box, area(100, 100, 50, 50), None)]);
    desk.change_display(&[right]);
    assert!(layer.tia_body().x >= 0);
    let canvases = layer.canvases();
    assert!(canvases.len() == 1 && *canvases[0].monitor() == right);
    assert!(desk.visible(Layer::Canvas).is_some());
}

#[test]
fn the_island_is_flush_with_the_top_edge_with_no_gap_at_any_scale() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        // A second screen above and to the left, so the edge is not at zero.
        let other = screen(1600, 900, scale, -1600, -300);
        let desk = Desktop::new(&[screen(1920, 1080, 1.0, 0, 0), other]);
        desk.cursor.set(Some(at(-800, 200)));
        let layer = idle_on(&desk);
        let body = layer.tia_body();
        assert_eq!((body.y, desk.visible(Layer::Tia).unwrap().bounds().y), (-300, -300));
        // The screen's top row of pixels is black across the island: nothing shows between it and the edge.
        let white = |canvas: &mut fuse_ui::Canvas, whole| canvas.fill_rect(whole, Color::WHITE);
        let picture = desk.picture(area(body.x, -300, body.width, 3), white);
        for x in 2..body.width - 2 {
            assert_eq!(color_at(&picture, x, 0), [0, 0, 0], "pixel {x} at {scale}");
        }
        // The very top row, at the body's left end and over its middle, opens the peek.
        for x in [body.x + 1, body.center().x] {
            layer.island().hover(false);
            desk.cursor.set(Some(at(x, -300)));
            layer.island().sense();
            assert!(layer.island().is_hovered(), "no peek with the pointer at {x} at {scale}");
        }
    }
}

#[test]
fn a_taskbar_along_the_top_keeps_its_edge_and_the_island_hangs_below_it() {
    let desk = Desktop::new(&[MonitorArea { bounds: area(0, 0, 1920, 1080), work: area(0, 48, 1920, 1032), scale: 1.0 }]);
    assert_eq!(idle_on(&desk).tia_body().y, 48);
}

#[test]
fn the_island_goes_to_the_screen_of_the_window_being_worked_in_but_a_menu_stays_where_it_was_called() {
    let (left, right) = (screen(1920, 1080, 1.25, -1920, 0), screen(2560, 1440, 1.5, 0, 0));
    let desk = Desktop::new(&[left, right]);
    desk.cursor.set(Some(at(-500, 600)));
    desk.working.set(Some(at(1200, 700)));
    let layer = idle_on(&desk);
    layer.follow_pointer();
    let is_on = |m: MonitorArea| (layer.tia_body().center().x - m.bounds.center().x).abs() <= 1;
    assert!(is_on(right));
    // The pointer is on the left screen as the keys go down; the window in front stays on the right one.
    layer.set_glow(true);
    layer.set_mood(MascotMood::Listening);
    assert!(is_on(left));
    layer.follow_pointer();
    assert!(is_on(left));
    layer.set_glow(false);
    layer.follow_pointer();
    assert!(is_on(left));
    // Let go: back to the window being worked in, or to the pointer when there is none.
    layer.set_mood(MascotMood::Idle);
    layer.follow_pointer();
    assert!(is_on(right));
    desk.working.set(None);
    layer.follow_pointer();
    assert!(is_on(left));
}

#[test]
fn turning_animations_off_or_on_in_windows_counts_at_once() {
    let desk = Desktop::plain();
    desk.motion.set(true);
    let layer = on(&desk);
    layer.set_mood(MascotMood::Thinking);
    assert!(layer.tia().is_moving());
    desk.motion.set(false);
    desk.tell(&StageEvent::SettingsChanged);
    assert!(!layer.tia().is_moving());
    advance(ms(2000));
    layer.island().show(IslandState::Menu, false);
    assert!(layer.island().plan().is_none());
    desk.motion.set(true);
    desk.tell(&StageEvent::SettingsChanged);
    assert!(layer.tia().is_moving() && layer.island().is_motion_on());
}

#[test]
fn the_island_slides_all_the_way_home_after_a_step_and_jumps_whole_to_another_screen() {
    let (left, right) = (screen(1920, 1080, 1.0, -1920, 200), screen(1920, 1200, 1.0, 0, 0));
    let desk = Desktop::new(&[left, right]);
    desk.working.set(Some(at(900, 600)));
    let layer = idle_on(&desk);
    let home = layer.tia_body();
    let slide_home = || {
        desk.motion.set(false);
        layer.point_at(area(home.x, home.y + 10, 60, 40), || ());
        assert_ne!(home.x, layer.tia_body().x);
        desk.motion.set(true);
        layer.end_pointing();
    };
    slide_home();
    let aside = layer.tia_body();
    // The look around each second comes in the middle of the slide: it goes on from where it is.
    layer.follow_pointer();
    assert_eq!(aside, layer.tia_body());
    advance(ms(800));
    assert_eq!(home, layer.tia_body());
    // Work moved to the other screen in the middle of one: the island is there whole, and stays.
    slide_home();
    advance(ms(100));
    desk.working.set(Some(at(-900, 700)));
    layer.follow_pointer();
    let there = island_spot(&left, TOP, 0.5);
    assert_eq!(corner(layer.tia_body()), there);
    advance(ms(800));
    assert_eq!(corner(layer.tia_body()), there);
}

#[test]
fn the_island_steps_to_the_nearer_side_that_keeps_it_on_screen() {
    let m = MonitorArea { bounds: area(0, 0, 1000, 600), work: area(0, 0, 1000, 560), scale: 1.0 };
    let island = area(330, 10, 340, 52);
    let by = |island, target| aside(island, target, &m, TOP);
    assert_eq!(by(island, area(500, 200, 40, 40)), 0);
    // Right of the middle: left is nearer. Left of it: right is.
    assert_eq!(by(island, area(520, 40, 40, 30)), 520 - 12 - 670);
    assert_eq!(by(island, area(420, 40, 40, 30)), 460 + 12 - 330);
    // The nearer side would leave the screen, so the other one.
    assert_eq!(by(area(100, 10, 340, 52), area(300, 40, 40, 30)), 352 - 100);
    // Neither fits: it stays.
    assert_eq!(by(island, area(20, 40, 960, 30)), 0);
    // On a side edge it steps up or down.
    assert_eq!(aside(area(0, 200, 46, 78), area(10, 260, 60, 30), &m, ScreenEdge::Left), 260 - 12 - 278);
}

#[test]
fn a_slide_pulls_back_goes_past_the_end_and_settles() {
    for (time, expected) in [(0.0, 0.0), (0.2, -0.04), (0.62, 1.035), (1.0, 1.0)] {
        assert!((along(time) - expected).abs() < 1e-6, "{time}");
    }
    assert!((-0.04..=0.0).contains(&along(0.1)) && (1.0..=1.035).contains(&along(0.8)));
}

// ---- Dragging the island

fn wide() -> MonitorArea {
    screen(1920, 1200, 1.25, 0, 0)
}

/// Presses on the island's middle, moves there in a few steps and lets go, as the mouse does.
fn drag(desk: &Desktop, layer: &ScreenLayer, through: &[PixelPoint]) {
    let mouse = |act: &dyn Fn(&fuse_ui::Host, fuse_ui::Point)| {
        let sheet = desk.visible(Layer::Tia).unwrap();
        let (cursor, bounds, scale) = (desk.cursor.get().unwrap(), sheet.bounds(), sheet.host().scale());
        act(sheet.host(), pt((cursor.x - bounds.x) as f64 / scale, (cursor.y - bounds.y) as f64 / scale));
    };
    desk.cursor.set(Some(layer.tia_body().center()));
    mouse(&|h, p| h.pointer_down(p, Button::Left, 1, Mods::default()));
    for point in through {
        desk.cursor.set(Some(*point));
        mouse(&|h, p| h.pointer_moved(p, Mods::default()));
    }
    mouse(&|h, p| h.pointer_up(p, Button::Left, Mods::default()));
}

#[test]
fn dragged_to_an_edge_the_island_stands_on_it_and_is_there_the_next_time() {
    for (x, y, edge) in
        [(1900, 600, ScreenEdge::Right), (10, 600, ScreenEdge::Left), (960, 1130, ScreenEdge::Bottom), (300, 5, ScreenEdge::Top)]
    {
        let desk = Desktop::new(&[wide()]);
        let layer = idle_on(&desk);
        let heard = hear(&layer);
        drag(&desk, &layer, &[at(900, 200), at(x, y)]);
        let (body, work) = (layer.tia_body(), wide().work);
        assert_eq!(layer.island().edge(), edge);
        let is_flush = match edge {
            ScreenEdge::Right => body.right() == work.right(),
            ScreenEdge::Left => body.x == work.x,
            ScreenEdge::Bottom => body.bottom() == work.bottom(),
            ScreenEdge::Top => body.y == work.y,
        };
        let off = if is_side(edge) { body.center().y - y } else { body.center().x - x };
        assert!(is_flush && off.abs() <= 14, "{edge:?}: {body:?}");
        // Told once, and a Fuse started with these settings puts it in the same place. A drag is not a click: no menu.
        let dropped: Vec<_> =
            heard.borrow().iter().filter(|e| !matches!(e, LayerEvent::TiaMoved | LayerEvent::Moment(_))).cloned().collect();
        let [LayerEvent::IslandDropped(told, along)] = dropped[..] else { panic!("{dropped:?}") };
        let next = idle_on(&Desktop::new(&[wide()]));
        next.settle(told, along);
        assert_eq!(next.tia_body(), body);
    }
}

#[test]
fn a_press_that_hardly_moves_is_still_a_click() {
    let desk = Desktop::new(&[wide()]);
    let layer = idle_on(&desk);
    let heard = hear(&layer);
    let home = layer.tia_body();
    drag(&desk, &layer, &[at(home.center().x + 3, home.center().y + 2)]);
    assert_eq!(home, layer.tia_body());
    assert!(heard.borrow().contains(&LayerEvent::TiaClicked));
}

#[test]
fn in_a_corner_the_island_keeps_its_edge_until_the_other_is_clearly_nearer() {
    let near = |x, y, edge| nearest(at(x, y), &wide(), edge);
    assert_eq!(near(20, 25, TOP).0, TOP);
    assert_eq!(near(20, 25, ScreenEdge::Left).0, ScreenEdge::Left);
    assert_eq!(near(5, 80, TOP).0, ScreenEdge::Left);
    // Let go near the middle, it is in the middle.
    assert_eq!(near(968, 3, TOP), (TOP, 0.5));
}

#[test]
fn on_every_edge_each_shape_is_whole_on_the_screen_and_a_panel_lies_right_over_it() {
    let places = [(TOP, 0.5), (TOP, 0.0), (TOP, 1.0), (ScreenEdge::Bottom, 0.5), (ScreenEdge::Bottom, 1.0)];
    let sides =
        [(ScreenEdge::Left, 0.5), (ScreenEdge::Left, 0.0), (ScreenEdge::Left, 1.0), (ScreenEdge::Right, 0.5), (ScreenEdge::Right, 1.0)];
    for (edge, along) in places.into_iter().chain(sides) {
        let desk = Desktop::new(&[wide()]);
        let layer = on(&desk);
        layer.settle(edge, along);
        layer.set_mood(MascotMood::Idle);
        let shape = |what: &str| {
            let sheet = desk.visible(Layer::Tia).unwrap();
            sheet.host().lay_out();
            let pill = layer.island().pill();
            let r = pill.to_window().bounds(fuse_ui::Rect::at(pt(0.0, 0.0), pill.size()));
            let (b, k) = (sheet.bounds(), 1.25);
            let r = fuse_ui::rect(b.x as f64 + r.x * k, b.y as f64 + r.y * k, r.w * k, r.h * k);
            let (w, h) = (wide().work.width as f64, wide().work.height as f64);
            assert!(r.x >= -0.7 && r.y >= -0.7 && r.right() <= w + 0.7 && r.bottom() <= h + 0.7, "{edge:?} {along} {what}: {r:?}");
            let gap = match edge {
                ScreenEdge::Top => r.y,
                ScreenEdge::Left => r.x,
                ScreenEdge::Right => w - r.right(),
                ScreenEdge::Bottom => h - r.bottom(),
            };
            assert!(gap.abs() <= 1.0, "{edge:?} {along} {what} is {gap} off its edge");
            r
        };
        shape("idle");
        desk.cursor.set(Some(layer.tia_body().center()));
        layer.island().sense();
        assert!(layer.island().is_hovered());
        shape("peek");
        layer.island().show(IslandState::Menu, false);
        assert!(is_side(edge) || (shape("menu").h - MENU_HEIGHT * 1.25).abs() < 1.0);
        shape("menu");
        for size in [Size::new(330.0, 60.0), Size::new(420.0, 380.0)] {
            layer.island().hold(size, None, 0.0);
            let (island, panel) = (shape("panel"), layer.rect_for(size, 0.0));
            let off = [island.x - panel.x as f64, island.y - panel.y as f64, island.w - panel.width as f64, island.h - panel.height as f64];
            assert!(off.iter().all(|v| v.abs() <= 1.5), "{edge:?} {along}: island {island:?}, panel {panel:?}");
        }
    }
}

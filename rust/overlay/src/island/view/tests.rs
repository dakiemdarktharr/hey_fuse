use fuse_ui::{Host, Mods, Visibility, advance, stop_the_clock};

use super::*;

/// An island on a surface of its own, with time standing still.
struct Desk {
    island: Rc<IslandView>,
    host: Rc<Host>,
    heard: Rc<RefCell<Vec<IslandEvent>>>,
}

fn desk() -> Desk {
    stop_the_clock();
    let island = IslandView::new(tia::tia());
    let host = Host::off_screen(island.root().clone(), SURFACE, 1.0);
    let heard: Rc<RefCell<Vec<IslandEvent>>> = Rc::default();
    let to = heard.clone();
    island.listen(move |e| to.borrow_mut().push(e));
    Desk { island, host, heard }
}

/// With its frames posed by hand.
fn posed() -> Desk {
    let desk = desk();
    desk.island.set_driven(false);
    desk
}

impl Desk {
    fn point_at(&self, p: Option<Point>) {
        self.island.set_pointer(move || p);
    }
    fn moments(&self) -> Vec<UiMoment> {
        self.heard.borrow().iter().filter_map(|e| if let IslandEvent::Moved(m) = e { Some(*m) } else { None }).collect()
    }
}

fn shown(el: &El) -> f64 {
    if el.get_visibility() == Visibility::Visible { el.get_opacity() } else { 0.0 }
}

/// A time into the move, counted from its end when negative.
fn moment(island: &IslandView, at: i64) -> Duration {
    if at < 0 { island.plan().unwrap().end() - ms(-at as u64) } else { ms(at as u64) }
}

const MIDDLE: Point = pt(SURFACE.w / 2.0, 10.0);

#[test]
fn the_menu_comes_in_only_after_the_shape_has_stopped() {
    let Desk { island, .. } = posed();
    let idle = island.content().clone();
    island.show(IslandState::Menu, false);
    let menu = island.content().clone();
    assert!(idle != menu);
    let plan = island.plan().unwrap();
    let (start, end) = (plan.shape_at(Duration::ZERO), plan.to);
    let mut saw_move = false;
    for t in (0..=plan.end().as_millis() as u64).step_by(2) {
        island.pose(ms(t));
        let shape = island.drawn();
        if shape != start && shape != end {
            saw_move = true;
            assert_eq!((shown(&idle), shown(&menu)), (0.0, 0.0), "at {t} ms");
        }
    }
    island.pose(plan.end());
    assert!(saw_move && island.plan().is_none());
    assert_eq!((shown(&menu), shown(&idle)), (1.0, 0.0));
    assert_eq!(island.drawn(), island.menu_shape());
}

#[test]
fn a_quick_tap_of_the_keys_never_flashes_the_keycaps() {
    // Cut short before the resting line was gone, while the shape moved, and as the keycaps were coming.
    for (at, mostly) in [(20, 0.0), (200, 0.0), (-90, 0.75)] {
        let Desk { island, .. } = posed();
        let idle = island.content().clone();
        island.show(IslandState::Menu, false);
        let menu = island.content().clone();
        island.pose(moment(&island, at));
        let seen = shown(&menu);
        assert!(seen <= mostly);
        island.show(IslandState::Idle, false);
        for t in (0..=island.plan().unwrap().end().as_millis() as u64 + 5).step_by(5) {
            island.pose(ms(t));
            assert!(shown(&menu) <= seen + 0.001, "The keycaps showed more on their way out than they ever had.");
        }
        assert_eq!((shown(&menu), shown(&idle)), (0.0, 1.0));
    }
}

#[test]
fn a_line_under_the_menu_while_it_opens_leaves_the_keycaps_coming() {
    for at in [0, 200, -60] {
        let Desk { island, .. } = posed();
        island.show(IslandState::Menu, false);
        let menu = island.content().clone();
        island.pose(moment(&island, at));
        let seen = shown(&menu);
        island.set_note(Some("Ctrl+Win+Alt+2"));
        // What already showed does not go away and come again.
        island.pose(Duration::ZERO);
        assert!((menu.get_opacity() - seen).abs() < 0.001);
        island.pose(island.plan().unwrap().end());
        assert_eq!(shown(&menu), 1.0);
        assert_eq!(island.shape().h, MENU_HEIGHT + NOTE_ROOM);
        island.set_note(None);
        assert_eq!(island.shape().h, MENU_HEIGHT);
    }
}

#[test]
fn a_panel_that_grows_while_it_opens_keeps_tia() {
    let Desk { island, .. } = posed();
    island.hold(Size::new(330.0, 60.0), None, 0.0);
    island.pose(ms(100));
    island.hold(Size::new(330.0, 120.0), None, 0.0);
    island.pose(island.plan().unwrap().end());
    assert_eq!(shown(island.content()), 1.0);
    assert!(island.tia().parent().as_ref() == Some(island.content()));
}

#[test]
fn the_clock_writes_the_time_as_windows_does_and_turns_with_the_minute() {
    let Desk { island, .. } = desk();
    let time =
        Rc::new(Cell::new(SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 18, wHour: 15, wMinute: 4, wSecond: 48, ..Default::default() }));
    island.set_locale(Some("en-GB"));
    let read = time.clone();
    island.set_time(move || read.get());
    assert_eq!(island.clock(), "15:04");
    // Twelve seconds are left of the minute, not a fixed wait that shows the old minute into the next.
    assert_eq!(island.next_tick(), ms(12_030));
    time.set(SYSTEMTIME { wMinute: 5, wSecond: 0, ..time.get() });
    advance(ms(12_050));
    assert_eq!(island.clock(), "15:05");
    time.set(SYSTEMTIME { wHour: 6, ..time.get() });
    island.set_locale(Some("en-US"));
    island.tick();
    assert_eq!(island.clock().replace('\u{202f}', " "), "6:05 AM");
}

#[test]
fn a_pointer_resting_at_the_pills_edge_opens_the_peek_once_and_it_stays() {
    let desk = desk();
    let island = &desk.island;
    let changes = |time: u64| {
        let before = island.is_hovered();
        (0..time / 10).fold((0, before), |(n, was), _| {
            island.sense();
            advance(ms(10));
            (n + (island.is_hovered() != was) as u32, island.is_hovered())
        })
    };
    // Just inside the resting pill's right end: the wind-up shrinks the pill past this point before it grows.
    let right = (SURFACE.w + IDLE.w) / 2.0;
    let inside = pt(right - 2.0, IDLE.h / 2.0);
    desk.point_at(Some(inside));
    assert_eq!(changes(1500), (1, true));
    assert!(island.shows_ask_label());
    // Off the peek's end but inside the margin: it stays open.
    let margin = pt((SURFACE.w + HOVER.w) / 2.0 + LEAVE_MARGIN - 2.0, inside.y);
    desk.point_at(Some(margin));
    assert_eq!(changes(400), (0, true));
    // A moment outside, shorter than the wait, and back: still open.
    desk.point_at(Some(pt(margin.x + 60.0, inside.y)));
    island.sense();
    advance(ms(40));
    desk.point_at(Some(inside));
    assert_eq!(changes(300), (0, true));
    // Gone for good: it closes once, and does not open again while the pointer stays away.
    desk.point_at(Some(pt(right + 200.0, inside.y)));
    assert_eq!(changes(1200), (1, false));
    assert!(!island.shows_ask_label());
}

#[test]
fn the_pointer_resting_on_the_island_is_looked_for_once_a_second_and_closely_as_it_leaves() {
    let desk = desk();
    let island = &desk.island;
    island.set_motion_on(false);
    desk.point_at(Some(MIDDLE));
    assert_eq!(island.watching(), None);
    island.sense();
    assert!(island.is_hovered());
    island.sense();
    assert_eq!(island.watching(), Some(RESTING));
    // At its edge it may be leaving.
    desk.point_at(Some(pt(MIDDLE.x, HOVER.h + 4.0)));
    island.sense();
    assert_eq!((island.watching(), island.is_hovered()), (Some(CLOSELY), true));
    // Gone: closed within moments, and then nothing runs.
    desk.point_at(None);
    advance(LEAVE_AFTER + ms(90));
    assert!(!island.is_hovered());
    assert_eq!(island.watching(), None);
}

#[test]
fn over_the_peek_but_beside_the_resting_pill_the_pointer_does_not_open_it() {
    let desk = desk();
    desk.point_at(Some(pt((SURFACE.w + IDLE.w) / 2.0 + 20.0, 10.0)));
    desk.island.sense();
    assert!(!desk.island.is_hovered());
}

#[test]
fn sliding_along_the_top_edge_of_the_screen_onto_the_island_opens_the_peek() {
    let desk = desk();
    let left = (SURFACE.w - IDLE.w) / 2.0;
    let at = Rc::new(Cell::new(Point::default()));
    let read = at.clone();
    desk.island.set_pointer(move || Some(read.get()));
    // Pinned against the top of the screen, the pointer comes in sideways: over the shoulder first, then the body.
    for step in 0..60 {
        at.set(pt(left - 60.0 + step as f64 * 2.0, 0.0));
        desk.host.pointer_moved(at.get(), Mods::default());
        if desk.island.is_hovered() {
            break;
        }
    }
    // It opened on the shoulder, before the body: the shoulders are the island too.
    assert!(desk.island.is_hovered() && at.get().x >= left - SHOULDER && at.get().x < left, "{:?}", at.get());
}

#[test]
fn the_resting_island_is_under_the_pointer_from_the_top_row_down_shoulders_included() {
    let place = Rect::at(Point::default(), IDLE);
    for p in [pt(0.0, 0.0), pt(-6.0, 0.0), pt(-2.0, 1.5), pt(56.0, 0.0), pt(117.0, 0.0), pt(56.0, 33.0)] {
        assert!(is_over(place, p, ScreenEdge::Top), "{p:?}");
    }
    for p in [pt(-12.0, 0.0), pt(-6.0, 1.5), pt(-3.0, 20.0), pt(1.0, 33.5), pt(56.0, 36.0)] {
        assert!(!is_over(place, p, ScreenEdge::Top), "{p:?}");
    }
}

#[test]
fn an_island_sound_comes_as_the_wind_up_ends_not_when_the_move_starts() {
    let desk = desk();
    desk.island.hover(true);
    assert!(desk.moments().is_empty());
    let strike = desk.island.plan().unwrap().strike();
    assert!((ms(80)..ms(120)).contains(&strike));
    advance(strike + ms(16));
    assert_eq!(desk.moments(), [UiMoment::IslandHovered]);
    advance(ms(2000));
    assert_eq!(desk.moments().len(), 1);
    // Held keys open the menu quietly.
    desk.island.show(IslandState::Menu, true);
    advance(ms(2000));
    assert_eq!(desk.moments().len(), 1);
}

#[test]
fn a_press_is_a_click_when_let_go_and_a_key_says_what_it_chose() {
    let desk = desk();
    desk.island.set_motion_on(false);
    let click = |p| {
        desk.host.pointer_down(p, Button::Left, 1, Mods::default());
        desk.host.pointer_up(p, Button::Left, Mods::default());
    };
    click(MIDDLE);
    assert_eq!(desk.heard.take(), [IslandEvent::Grabbed, IslandEvent::Dropped, IslandEvent::Clicked]);
    // Dragged, it is no click.
    desk.host.pointer_down(MIDDLE, Button::Left, 1, Mods::default());
    desk.host.pointer_moved(pt(300.0, 20.0), Mods::default());
    desk.island.set_dragged(true);
    desk.host.pointer_up(pt(300.0, 20.0), Button::Left, Mods::default());
    desk.island.set_dragged(false);
    assert_eq!(desk.heard.take(), [IslandEvent::Grabbed, IslandEvent::DragMoved, IslandEvent::Dropped]);
    desk.island.show(IslandState::Menu, true);
    desk.host.lay_out();
    let key = desk.island.root().find("IslandAsk").unwrap();
    click(key.to_window().apply(pt(key.size().w / 2.0, key.size().h / 2.0)));
    assert!(desk.heard.borrow().contains(&IslandEvent::Chosen(MenuChoice::Ask)));
}

#[test]
fn on_every_edge_all_of_the_content_is_inside_the_shape() {
    for edge in [ScreenEdge::Top, ScreenEdge::Bottom, ScreenEdge::Left, ScreenEdge::Right] {
        let Desk { island, .. } = desk();
        island.set_motion_on(false);
        island.set_locale(Some("en-US"));
        island.set_time(|| SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 22, wHour: 12, wMinute: 59, ..Default::default() });
        island.set_edge(edge);
        let check = |what: &str, inside: &[&El]| {
            // The surface follows the shape, as the window does.
            let host = Host::off_screen(island.root().clone(), island.surface(), 1.0);
            host.lay_out();
            let pill = Rect::at(Point::default(), island.pill().size());
            assert_eq!(island.pill().size(), island.shape());
            for e in inside {
                let r = e.to(island.pill()).unwrap().bounds(Rect::at(Point::default(), e.size()));
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= pill.w && r.bottom() <= pill.h, "{edge:?} {what}: {r:?} in {pill:?}");
            }
        };
        check("idle", &[&island.clock, &island.idle_tia]);
        island.hover(true);
        check("peek", &[&island.clock, &island.idle_tia, &island.ask]);
        island.show(IslandState::Menu, false);
        island.set_note(Some("Key 2 is taken by another app; click the island instead."));
        let mut all: Vec<_> = island.keys().map(|k| &k.el).collect();
        all.extend([&island.menu_tia, &island.note]);
        check("menu", &all);
    }
}

/// No wider than what it shows, at the shortest and the longest time.
#[test]
fn the_resting_island_hugs_its_clock() {
    for (hour, minute) in [(1, 5), (12, 59)] {
        let Desk { island, host, .. } = desk();
        island.set_motion_on(false);
        island.set_locale(Some("en-US"));
        island.set_time(move || SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 22, wHour: hour, wMinute: minute, ..Default::default() });
        for is_hovered in [false, true] {
            island.hover(is_hovered);
            host.lay_out();
            let end = island.clock.to(island.pill()).unwrap().apply(pt(island.clock.size().w, 0.0)).x;
            assert!((7.0..18.0).contains(&(island.pill().size().w - end)), "{hour}:{minute} ends at {end}");
        }
    }
}

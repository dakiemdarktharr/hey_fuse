use std::collections::BTreeMap;

use super::*;
use crate::panels::commands::tests::some;

fn on(fan: AskFan) -> (AskFan, Rc<Host>) {
    stop_the_clock();
    let host = Host::off_screen(layers([fan.el.clone().place(Place::Start, Place::Start)]), Size::new(400.0, 300.0), 1.0);
    host.lay_out();
    fan.fan().is_driven.set(false);
    (fan, host)
}
fn shown(has_motion: bool) -> (AskFan, Rc<Host>) {
    let shown = on(AskFan::new(some(), 3.0, false, |_| {}));
    shown.0.set_motion(has_motion);
    shown
}
fn current(fan: &AskFan) -> String {
    fan.current().unwrap().id
}
fn turn_to(fan: &AskFan, host: &Host, turn: f64) {
    fan.set_turn(turn);
    fan.fan().mark(turn);
    host.lay_out();
}
/// Steps the wheel's follow frame by frame and says where the fan is after each.
fn frames(fan: &AskFan, count: usize) -> Vec<f64> {
    let step = |_| {
        fan.follow(Duration::from_millis(8));
        fan.fan().turn.get()
    };
    (0..count).map(step).collect()
}
fn most_moved(turns: &[f64]) -> f64 {
    turns.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f64::max)
}

#[test]
fn a_fast_flick_queues_up_and_glides_no_faster_than_one_command_per_120_ms_then_settles_past_and_back() {
    let (fan, _host) = shown(true);
    let id = |i: usize| some()[i].id.clone();
    // Five notches as fast as a hand can flick.
    (0..5).for_each(|_| fan.wheel(-1.0));
    // Enter during the glide runs where the fan is going.
    assert_eq!(current(&fan), id(5));
    let turns = frames(&fan, 300);
    assert!(turns.windows(16).all(|w| w[15] - w[0] <= 1.001));
    // It glides, never jumps: no frame moves it more than a small part of a command.
    assert!(most_moved(&turns) < 0.1);
    let most = turns.iter().copied().fold(0.0, f64::max);
    assert!((5.001..=5.2).contains(&most), "{most}");
    assert_eq!((turns[299], current(&fan)), (5.0, id(5)));
}

#[test]
fn a_precision_wheel_turns_the_fan_a_little_at_a_time_and_finishes_on_a_command() {
    let (fan, _host) = shown(true);
    // A trackpad: 30 small steps, one every 16 ms, two commands' worth in all.
    let turns: Vec<_> = (0..30)
        .flat_map(|_| {
            fan.wheel(-8.0 / 120.0);
            frames(&fan, 2)
        })
        .collect();
    assert!((1.5..=2.05).contains(&turns[59]), "{}", turns[59]);
    assert!(most_moved(&turns) < 0.08);
    // Once the wheel is quiet the part-way turn finishes to the nearest command.
    assert_eq!(frames(&fan, 200)[199], 2.0);
    assert_eq!(current(&fan), "lastReview");
}

#[test]
fn without_motion_the_wheel_shows_only_whole_commands() {
    let (fan, _host) = shown(false);
    fan.wheel(-50.0 / 120.0);
    assert_eq!(fan.fan().turn.get(), 0.0);
    fan.wheel(-50.0 / 120.0);
    assert_eq!((fan.fan().turn.get(), &*current(&fan)), (1.0, "undo"));
}

#[test]
fn an_arrow_takes_over_from_the_wheel_and_steps_back_past_and_there() {
    let (fan, _host) = shown(true);
    fan.wheel(-1.0);
    frames(&fan, 20);
    fan.rotate(1);
    assert_eq!(current(&fan), "lastReview");
    let from = fan.fan().turn.get();
    let turns: Vec<_> = (0..50)
        .map(|_| {
            advance(Duration::from_millis(8));
            fan.fan().turn.get()
        })
        .collect();
    assert!(turns.iter().any(|t| *t < from) && turns.iter().any(|t| *t > 2.0));
    assert_eq!(turns[49], 2.0);
}

#[test]
fn opening_it_comes_out_past_open_and_back() {
    let (fan, host) = shown(true);
    fan.open();
    host.lay_out();
    assert!(fan.fan().buttons.iter().all(|b| !b.el.is_shown()));
    let spreads: Vec<_> = (0..80)
        .map(|_| {
            advance(Duration::from_millis(8));
            fan.fan().spread.get()
        })
        .collect();
    assert!(spreads.iter().any(|s| *s > 1.03) && spreads.iter().all(|s| (0.0..=1.1).contains(s)));
    assert_eq!(spreads[79], 1.0);
}

fn check_straight_paths(is_up: bool) {
    let (fan, host) = on(AskFan::new(some(), 3.0, is_up, |_| {}));
    let count = some().len();
    let mut paths: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    for step in 0..count * 20 {
        let turn = step as f64 * 0.05;
        turn_to(&fan, &host, turn);
        let laid = fan.fan().laid();
        for l in &laid {
            // Each on its own straight vertical path, a little off the middle.
            let x = l.place.center().x;
            assert!((x - fan.fan().wide.get() / 2.0).abs() <= WOBBLE + 0.01);
            paths.entry(l.index).or_default().push(x);
            let meets = |o: &Laid| o.index != l.index && o.place.intersect(l.place).h > 0.0 && o.place.intersect(l.place).w > 0.0;
            assert!(!laid.iter().any(meets), "{} at {turn}", l.index);
        }
        // The one on the pick row always shows, and it is the orange one.
        let nearest = turn.round_ties_even() as usize % count;
        assert!(laid.iter().any(|l| l.index == nearest && l.seen == 1.0));
        assert!(fan.fan().buttons[nearest].is_selected());
        if step % 20 != 0 {
            continue;
        }
        // At a whole turn five show, the chosen one in the middle of them. It and its neighbours are whole on the slab; the outer two
        // may be cut by its edge, as a list is by the edge of its window, but most of each shows.
        let mut seen: Vec<_> = laid.iter().filter(|l| l.seen > 0.5).collect();
        seen.sort_by(|a, b| a.place.y.total_cmp(&b.place.y));
        assert!(seen.len() >= 5 && seen[seen.len() / 2].index == nearest);
        let window = fan.fan().window();
        for (i, l) in seen.iter().enumerate() {
            let is_near = i.abs_diff(seen.len() / 2) <= 1;
            assert!(if is_near { is_inside(&window, l.place) } else { window.contains(l.place.center()) }, "{} at {turn}", l.index);
        }
    }
    assert!(paths.values().all(|xs| xs.iter().all(|x| (x - xs[0]).abs() < 0.001)));
}

#[test]
fn the_commands_move_straight_up_and_down_a_row_apart_never_over_each_other() {
    check_straight_paths(false);
}
#[test]
fn standing_on_the_island_they_do_the_same() {
    check_straight_paths(true);
}

#[test]
fn down_the_wheel_moves_the_list_up_and_brings_the_next_command_onto_the_pick_row() {
    let (fan, host) = shown(false);
    let y = |index: usize| fan.fan().laid().iter().find(|l| l.index == index).unwrap().place.y;
    let (review, undo) = (y(0), y(1));
    assert!(undo > review);
    fan.wheel(-1.0);
    host.lay_out();
    assert_eq!(current(&fan), "undo");
    assert!((y(1) - review).abs() <= 2.0 && y(0) < review);
}

#[test]
fn the_list_is_a_small_slab_with_the_islands_corners() {
    let (fan, _host) = shown(false);
    let fan = fan.fan();
    let (outline, window, wide) = (fan.outline(), fan.window(), fan.wide.get());
    // Square to the island: flat top on its edge, straight sides, a flat bottom, as tall as about five rows.
    let bounds = outline.bounds();
    let is_near = |a: f64, b: f64| (a - b).abs() < 0.1;
    assert!(is_near(bounds.x, -notch::SHOULDER) && is_near(bounds.right(), wide + notch::SHOULDER) && is_near(bounds.bottom(), TALL));
    let r = notch::CARD_RADIUS;
    for (x, y, is_in) in [
        (1.0, TALL / 2.0, true),
        (wide - 1.0, TALL / 2.0, true),
        (wide / 2.0, TALL - 1.0, true),
        // The bottom corners are round like the opened island's, and the shoulders are concave where it meets the island.
        (1.0, TALL - 1.0, false),
        (wide - 1.0, TALL - 1.0, false),
        (r, TALL - 1.0, true),
        (-1.0, fan.seam + 1.0, true),
        (1.0 - notch::SHOULDER, fan.seam + notch::SHOULDER - 1.0, false),
    ] {
        assert_eq!(outline.contains(pt(x, y)), is_in, "{x}, {y}");
    }
    // What shows of the list is the slab, straight down its sides.
    assert!(window.contains(pt(3.0, TALL / 2.0)) && window.contains(pt(wide - 3.0, fan.seam + 3.0)));
    assert!(!window.contains(pt(wide / 2.0, fan.seam)));
}

#[test]
fn only_a_command_whose_middle_shows_can_be_clicked() {
    let (fan, host) = shown(true);
    let window = fan.fan().window();
    for step in 0..some().len() * 10 {
        turn_to(&fan, &host, step as f64 * 0.1);
        for l in fan.fan().laid() {
            let el = &fan.fan().buttons[l.index].el;
            assert_eq!(l.seen > 0.5 && window.contains(l.place.center()), el.get_hit() == HitTest::All);
            // Cut where it reaches past the slab's edge, whole where it does not.
            assert_eq!(is_inside(&window, l.place), el.get_cut().is_none());
        }
    }
}

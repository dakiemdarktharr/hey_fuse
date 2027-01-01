//! The same overlay, called from other threads.

use std::sync::atomic::AtomicUsize;
use std::thread;

use super::*;
use crate::fuse_overlay::FuseOverlay;

fn overlay(desk: &Desk) -> FuseOverlay {
    let settings: Arc<dyn SettingsStore> = desk.store.clone();
    let open_page = Arc::new(|_: &str| Ok(()));
    FuseOverlay::around(desk.front.clone(), &settings, desk.stage.clone(), desk.folder.join("browser"), open_page, Arc::new(|_| ()))
}
/// Runs `work` on another thread while this one stays the UI thread.
fn meanwhile<T: Send>(desk: &Desk, work: impl FnOnce() -> T + Send, mut turn: impl FnMut()) -> T {
    thread::scope(|scope| {
        let working = scope.spawn(work);
        for _ in 0..2000 {
            desk.settle();
            turn();
            if working.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        working.join().unwrap()
    })
}

#[test]
fn an_answer_queued_behind_a_new_page_stays_with_the_old_editor() {
    use crate::mockups::samples::pricing;
    let desk = Desk::new("queued-revision");
    let door = overlay(&desk);
    desk.front.show_mockup(pricing(), &[], Some("First"));
    let told = || desk.front.mockup().unwrap().view.told().unwrap();
    for failed in [false, true] {
        // The old editor is still open when the answer is posted, but it closes before delivery.
        door.show_mockup(pricing(), vec![], Some("New page"));
        if failed {
            door.show_mockup_problem("Old problem");
        } else {
            let result = Mockup { background_hex: "#101010".into(), ..pricing() };
            door.update_mockup(MockupChange { result, summary: "Old answer".into() });
        }
        assert_ne!(told(), "New page");
        desk.settle();
        assert_eq!(told(), "New page");
        assert_eq!(desk.front.mockup().unwrap().view.see(|e| e.state().background_hex.clone()), pricing().background_hex);
        door.update_mockup(MockupChange { result: pricing(), summary: "New answer".into() });
        desk.settle();
        assert_eq!(told(), "New answer");
    }
}

#[test]
fn calls_from_another_thread_arrive_in_the_order_made() {
    let desk = Desk::new("order");
    let door = overlay(&desk);
    let words: Vec<String> = (0..200).map(|i| format!("{i} ")).collect();
    let work = || {
        door.begin_reply();
        words.iter().for_each(|word| door.append_reply(word));
        (0..500).for_each(|i| door.add_trail_point(PixelPoint::new(200 + i, 300)));
        door.clear_trail();
        (0..20).for_each(|i| door.add_trail_point(PixelPoint::new(900 + i * 4, 700)));
    };
    meanwhile(&desk, work, || ());
    desk.settle();
    desk.says(words.concat().trim());
    // The cleared stroke is gone; the one after it is there.
    assert!(desk.panel().unwrap().cord.is_none() && !desk.is_blank());
    door.clear_trail();
}

#[test]
fn a_question_blocks_who_asks_until_the_user_answers_or_it_is_called_off() {
    let desk = Desk::new("blocks");
    let door = overlay(&desk);
    let answer = |id: &'static str| {
        let desk = &desk;
        move || {
            if desk.shows(id) {
                desk.press(id);
            }
        }
    };
    assert!(meanwhile(&desk, || door.confirm_plan(&a_plan(), &Cancel::new()), answer("RunPlan")).unwrap());

    let cancel = Cancel::new();
    let stopped = meanwhile(
        &desk,
        || door.confirm_plan(&a_plan(), &cancel),
        || {
            if desk.shows("RunPlan") {
                cancel.cancel();
            }
        },
    );
    assert!(stopped.unwrap_err().is_cancelled() && desk.is_clear());

    // Called off before it was asked, it never opens.
    let opened = AtomicUsize::new(0);
    let never = meanwhile(
        &desk,
        || door.confirm_search("q", &cancel),
        || {
            opened.fetch_add(usize::from(!desk.is_clear()), Ordering::Relaxed);
        },
    );
    assert!(never.unwrap_err().is_cancelled() && opened.into_inner() == 0);
}

#[test]
fn pointing_waits_for_the_brush_and_stops_when_called_off() {
    let desk = Desk::new("pointing-door");
    desk.stage.motion.set(true);
    let door = overlay(&desk);
    let target = PixelRect::new(700, 500, 90, 30);
    let turn = || desk.wait(0.1);
    meanwhile(&desk, || door.point_at(target, "", &Cancel::new()), turn).unwrap();
    assert!(desk.front.layer.is_pointing());
    let cancel = Cancel::new();
    let stopped = meanwhile(&desk, || door.point_at(target, "", &cancel), || cancel.cancel());
    assert!(stopped.unwrap_err().is_cancelled());
}

#[test]
fn quitting_answers_whoever_still_waits_and_closes_everything() {
    let desk = Desk::new("quitting");
    let mut door = Some(overlay(&desk));
    let (asked, done) = Asked::new();
    desk.front.confirm_plan(&a_plan(), done);
    desk.front.show_mockup(crate::mockups::samples::pricing(), &[], None);
    assert!(door.as_ref().unwrap().is_editing());
    std::fs::create_dir_all(desk.folder.join("export")).unwrap();
    door.take();
    assert!(!asked.answer() && desk.is_clear() && desk.front.mockup().is_none());
    assert!(!desk.folder.join("export").exists());
}

#[test]
fn a_change_of_the_settings_reaches_the_island_by_itself() {
    let desk = Desk::new("settings");
    let _door = overlay(&desk);
    desk.change(|now| (now.island_edge, now.island_at) = (ScreenEdge::Right, 0.75));
    desk.settle();
    assert_eq!((desk.island().edge(), desk.front.layer.island_at()), (ScreenEdge::Right, 0.75));
}

#[test]
#[should_panic(expected = "a share is from 0 to 1")]
fn a_share_outside_zero_to_one_is_a_mistake_of_the_caller() {
    let desk = Desk::new("bad-share");
    overlay(&desk).show_progress(Some("Đang tải"), Some(1.4));
}

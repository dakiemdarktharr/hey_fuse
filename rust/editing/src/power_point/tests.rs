//! The rules of the PowerPoint editor, played against a stand-in. The same ones run in the real app in `live_tests`.

use super::fake::FakePowerPoint;
use super::*;
use crate::testing::{PNG, TempFolder, apply, apply_one_then_cancel, message, own_process_name, step};

fn editor() -> (PowerPointEditor, FakePowerPoint) {
    let app = FakePowerPoint::new();
    let mut editor = PowerPointEditor::new(Arc::default()).with_step_pause(Duration::ZERO);
    editor.host = app.host();
    (editor, app)
}

fn describe(editor: &PowerPointEditor) -> String {
    editor.describe(&Cancel::new()).unwrap()
}

fn undo(editor: &PowerPointEditor) -> Outcome<()> {
    editor.undo_last_plan(&Cancel::new())
}

fn title(app: &FakePowerPoint) -> String {
    app.model(|m| m.slides[0].shapes[0].text.as_ref().unwrap()[0].text.clone())
}

fn title_steps() -> [EditStep; 2] {
    ["One", "Two"].map(|text| step("set_text", &[("shape", "#3"), ("text", text)]))
}

#[test]
fn is_running_only_when_its_process_is() {
    assert!(!win::processes_named(&own_process_name()).is_empty());
    assert!(!win::processes_named(&own_process_name().to_uppercase()).is_empty());
    assert!(win::processes_named("no-such-app-7d1c").is_empty());
    assert_eq!(session::PROCESS_NAME, "POWERPNT");
}

#[test]
fn counts_the_undo_entries_a_plan_added() {
    let cases = [
        ("", "", 0),
        ("", "Fill", 1),
        ("Typing", "Fill,Typing", 1),
        ("Typing", "Typing,Expand,Fill,Typing", 3),
        ("C,B,A", "E,D,C", 2),
        ("C,B,A", "F,E,D", 3),
    ];
    for (before, after, added) in cases {
        let list = |s: &str| s.split(',').filter(|e| !e.is_empty()).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(added_entries(&list(before), &list(after)), added, "{before} to {after}");
    }
}

#[test]
fn two_identical_slides_do_not_share_approval() {
    let (editor, app) = editor();
    let first = editor.describe_target(&Cancel::new()).unwrap();
    app.model(|m| m.slides[0].id = 789);
    let second = editor.describe_target(&Cancel::new()).unwrap();
    assert_eq!(first.text, second.text);
    assert!(first != second);
}

#[test]
fn describes_the_open_slide_and_holds_on_to_nothing() {
    let (editor, app) = editor();
    app.model(|m| m.selected = vec![4]);
    assert!(editor.is_available(&Cancel::new()));
    let text = describe(&editor);
    let expected = "\
Slide 1 of 2, 960 x 540 points, layout \"Title and Content\", background #FFFFFF
Layouts: \"Title and Content\", \"Title Only\", \"Two Content\"
Pictures: none
Shapes from back to front (#id name x,y,width,height):
#3 \"Title 1\" 40,30,880,80 text \"Doanh thu quý 3\" font Aptos 18 #000000
#4 \"Content 2\" 40,130,500.5,200 selected text \"Tổng quan\\nTăng 12% so với quý trước\" font Aptos in mixed sizes #000000
#5 \"Table 3\" 600,300,300,80 table of 2 rows and 2 columns
  row 1: \"Tháng\" | \"\"
  row 2: \"\" | \"\"
#6 \"Group 4\" 50,400,160,60 group of the shapes that follow
#7 \"Left\" 50,400,60,60
#8 \"Right\" 150,400,60,60 text \"B\" font Aptos 18 #000000";
    assert_eq!(text, expected);
    assert_eq!(app.objects_held(), 0);
}

#[test]
fn every_action_shows_up_and_one_undo_restores_the_slides() {
    let folder = TempFolder::new();
    let (editor, app) = editor();
    editor.pictures.add(folder.write("dot.png", PNG)).unwrap();
    let before = app.model(|m| m.slides.clone());
    assert!(describe(&editor).contains("Pictures: \"dot.png\""));
    let steps = live_tests::every_action("#3", "#4", "#5", "#8");
    assert_eq!(apply(&editor, &steps).unwrap(), steps);

    let changed = describe(&editor);
    assert!(changed.contains("Slide 3 of 3") && changed.contains("layout \"Two Content\"") && !changed.contains("Slide hai"));
    app.model(|m| {
        assert_eq!(m.undo.len(), 1);
        let first = &m.slides[0];
        assert_eq!((first.background, first.follows_master), (0x8DE5F6, 0));
        assert_eq!(first.shapes[0].name, "card");
        let title = &first.shapes[1].text.as_ref().unwrap()[0];
        assert_eq!((title.text.as_str(), title.font.as_str(), title.size), ("Doanh thu tăng 12%", "Arial", 48.0));
        assert_eq!((title.bold, title.italic, title.underline, title.color, title.align), (-1, -1, -1, 0x623D0A, 2));
        // The bold first line stays bold, and the second does not become so.
        let body = first.shapes[2].text.as_ref().unwrap();
        assert_eq!(body.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Tóm tắt", "Mạnh nhất ở miền Nam"]);
        assert_eq!((body[0].bold, body[1].bold, body[0].size), (-1, 0, 40.0));
        assert_eq!(first.shapes[2].place, [60.0, 130.0, 420.0, 160.0]);
        assert_eq!(first.shapes[3].cells[1][1][0].text, "Vùng");
        let right = &first.shapes[4].members[1];
        assert_eq!((right.fill.visible, right.fill.color, right.line.color, right.line.weight), (-1, 0x268EE5, 0x623D0A, 3.0));
        let dot = first.shapes.last().unwrap();
        assert_eq!((dot.name.as_str(), dot.place), ("dot", [520.0, 200.0, 40.0, 40.0]));
        assert_eq!((m.slides[1].layout, m.slides[2].layout), (1, 2));
        assert!(m.slides[2].shapes.is_empty());
    });

    undo(&editor).unwrap();
    assert_eq!(app.model(|m| m.slides.clone()), before);
    assert_eq!(message(undo(&editor)), "There is nothing to undo.");
    assert_eq!(app.objects_held(), 0);
}

#[test]
fn undo_leaves_the_users_later_changes_alone() {
    let (editor, app) = editor();
    apply(&editor, &title_steps()[..1]).unwrap();
    app.model(|m| m.user(|m| m.slides[1].shapes[0].name = "User".into()));
    assert!(message(undo(&editor)).contains("Ctrl+Z"));
    assert_eq!(title(&app), "One");
    assert_eq!(app.model(|m| m.slides[1].shapes[0].name.clone()), "User");
}

#[test]
fn cancelling_keeps_finished_steps_undoable() {
    let (editor, app) = editor();
    assert_eq!(apply_one_then_cancel(&editor, &title_steps()), 1);
    assert_eq!(title(&app), "One");
    undo(&editor).unwrap();
    assert_eq!(title(&app), "Doanh thu quý 3");
    assert_eq!(app.objects_held(), 0);
}

#[test]
fn plans_that_cannot_work_change_nothing() {
    let (editor, app) = editor();
    let first = step("set_text", &[("shape", "doanh thu  quý 3"), ("text", "Changed")]);
    let bad = [
        (step("delete", &[("shape", "#999")]), "isn't on this slide"),
        (step("set_font", &[("shape", "#3"), ("font", "Fuse No Such Font")]), "isn't installed"),
        (step("add_image", &[("picture", r"C:\Windows\win.ini"), ("x", "0"), ("y", "0")]), "no picture"),
        (step("set_layout", &[("layout", "No such layout")]), "no layout"),
        (step("set_fill", &[("shape", "#6"), ("color", "none")]), "a table or a group"),
        (step("set_text", &[("shape", "#6"), ("text", "x")]), "has no text to change"),
    ];
    for (step, says) in bad {
        let said = message(apply(&editor, &[first.clone(), step]));
        assert!(said.contains(says), "{said}");
    }
    assert_eq!(title(&app), "Doanh thu quý 3");
    assert!(app.model(|m| m.undo.is_empty()));
}

#[test]
fn changing_text_does_not_lose_or_redirect_a_later_target() {
    let original = "Doanh thu quý 3";
    for (target, words) in [(original, "Changed"), ("#3", "Changed"), ("#4", original)] {
        let (editor, app) = editor();
        let steps = [
            step("set_text", &[("shape", target), ("text", words)]),
            step("place", &[("shape", "doanh thu  quý 3"), ("x", "80")]),
        ];
        apply(&editor, &steps).unwrap();
        assert_eq!(title(&app), words);
        assert_eq!(app.model(|m| m.slides[0].shapes[0].place[0]), 80.0);
        assert_eq!(app.model(|m| m.slides[0].shapes[1].place[0]), 40.0);
        undo(&editor).unwrap();
        assert_eq!(title(&app), original);
    }
}

#[test]
fn a_cell_address_cannot_replace_a_whole_title() {
    for fields in [vec![("row", "2"), ("column", "2")], vec![("row", "2")], vec![("column", "2")]] {
        let (editor, app) = editor();
        let cell = |name| {
            let mut args = vec![("shape", name), ("text", "Oops")];
            args.extend_from_slice(&fields);
            step("set_text", &args)
        };
        let add = step("add_text", &[("name", "card"), ("text", "Hi"), ("x", "1"), ("y", "1"), ("width", "20")]);
        for steps in [[title_steps()[0].clone(), cell("#3")], [add, cell("card")]] {
            assert!(message(apply(&editor, &steps)).contains("table cell"));
            assert_eq!(title(&app), "Doanh thu quý 3");
            assert!(app.model(|m| m.undo.is_empty()));
        }
    }
}

#[test]
fn applying_a_cell_edit_checks_the_actual_shape_too() {
    let (editor, app) = editor();
    let slide = step("go_to_slide", &[("number", "1")]);
    let cell = step("set_text", &[("shape", "#3"), ("text", "Oops"), ("row", "2"), ("column", "2")]);
    assert!(message(apply(&editor, &[slide, cell])).contains("table cell"));
    assert_eq!(title(&app), "Doanh thu quý 3");
}

#[test]
fn a_bad_cell_is_caught_before_the_title_changes() {
    let (editor, app) = editor();
    for (row, column) in [("3", "1"), ("1", "3")] {
        let bad = step("set_text", &[("shape", "#5"), ("text", "Oops"), ("row", row), ("column", column)]);
        assert!(message(apply(&editor, &[title_steps()[0].clone(), bad])).contains("table cell"));
        assert_eq!(title(&app), "Doanh thu quý 3");
        assert!(app.model(|m| m.undo.is_empty()));
    }
}

#[test]
fn a_deleted_shape_cannot_be_targeted_again() {
    for target in ["#3", "title 1"] {
        let (editor, app) = editor();
        let before = app.model(|m| m.slides.clone());
        let delete = |name| step("delete", &[("shape", name)]);
        assert!(apply(&editor, &[delete("#3"), delete(target)]).is_err());
        assert_eq!(app.model(|m| m.slides.clone()), before);
        assert!(app.model(|m| m.undo.is_empty()));
    }
}

#[test]
fn a_deleted_group_takes_its_members_with_it() {
    let (editor, app) = editor();
    let before = app.model(|m| m.slides.clone());
    let steps = [step("delete", &[("shape", "#6")]), step("place", &[("shape", "Left"), ("x", "80")])];
    assert!(apply(&editor, &steps).is_err());
    assert_eq!(app.model(|m| m.slides.clone()), before);
    assert!(app.model(|m| m.undo.is_empty()));
}

#[test]
fn deleting_a_new_shape_retires_its_name_until_reused() {
    let (editor, app) = editor();
    let add = || step("add_text", &[("name", "card"), ("text", "Hi"), ("x", "1"), ("y", "1"), ("width", "20")]);
    let remove = || step("delete", &[("shape", "CARD")]);
    assert!(apply(&editor, &[add(), remove(), remove()]).is_err());
    assert!(app.model(|m| m.undo.is_empty()));
    apply(&editor, &[add(), remove(), add(), remove()]).unwrap();
}

#[test]
fn a_shape_two_share_a_name_with_is_not_guessed() {
    let (editor, app) = editor();
    app.model(|m| m.slides[0].shapes[1].name = "TITLE 1".into());
    assert!(message(apply(&editor, &[step("delete", &[("shape", "Title 1")])])).starts_with("2 shapes on this slide match"));
}

#[test]
fn a_plan_means_its_own_shape_when_the_slide_already_has_one_of_that_name() {
    let (editor, app) = editor();
    let card = |x: &str| {
        let place = [("kind", "rectangle"), ("x", x), ("y", "20"), ("width", "30"), ("height", "40"), ("name", "card")];
        [step("add_shape", &place), step("set_order", &[("shape", "Card"), ("to", "back")])]
    };
    apply(&editor, &card("10")).unwrap();
    apply(&editor, &card("50")).unwrap();
    app.model(|m| {
        let shapes = &m.slides[0].shapes;
        assert_eq!((shapes[0].place[0], shapes[1].place[0]), (50.0, 10.0));
        // The first one can still be asked for by its name.
        assert_eq!(shapes.iter().filter(|s| s.name.eq_ignore_ascii_case("card")).count(), 1);
    });
}

#[test]
fn a_plan_runs_on_the_described_slide_after_the_user_moves_on() {
    let (editor, app) = editor();
    describe(&editor);
    app.model(|m| m.shown = 1);
    apply(&editor, &title_steps()[..1]).unwrap();
    assert_eq!(title(&app), "One");
    assert_eq!(app.model(|m| m.shown), 0);
}

/// Runs the two title steps, with something happening after the first.
fn interrupted(editor: &PowerPointEditor, steps: &[EditStep], happens: impl Fn()) -> String {
    let plan = crate::testing::plan(DesignApp::PowerPoint, steps);
    message(editor.apply(&plan, &Cancel::new(), &mut |_| happens()))
}

#[test]
fn closing_the_presentation_partway_is_said_plainly() {
    let (editor, app) = editor();
    assert!(interrupted(&editor, &title_steps(), || app.model(|m| m.is_open = false)).contains("closed partway"));
    assert!(message(editor.describe(&Cancel::new())).contains("No presentation is open"));
    assert!(!editor.is_available(&Cancel::new()));
    app.model(|m| m.is_open = true);
    assert!(interrupted(&editor, &title_steps(), || app.model(|m| (m.is_busy, m.is_running) = (true, false))).contains("closed partway"));
}

#[test]
fn a_presentation_that_refuses_is_not_called_closed() {
    let (editor, app) = editor();
    let said = interrupted(&editor, &title_steps(), || app.model(|m| m.is_busy = true));
    assert!(said.contains("did not accept the change"), "{said}");
    app.model(|m| m.is_busy = false);
    undo(&editor).unwrap();
    assert_eq!(title(&app), "Doanh thu quý 3");
}

#[test]
fn a_failed_step_keeps_its_own_message_and_the_finished_steps_can_be_undone() {
    let (editor, app) = editor();
    let steps = ["10", "20"].map(|x| step("place", &[("shape", "#5"), ("x", x)]));
    // Taken away inside Fuse's own undo entry, as far as anybody can tell.
    let said = interrupted(&editor, &steps, || app.model(|m| _ = m.slides[0].shapes.remove(2)));
    assert!(said.contains("isn't on this slide"), "{said}");
    undo(&editor).unwrap();
    assert_eq!(app.model(|m| m.slides[0].shapes[2].place[0]), 600.0);
}

#[test]
fn a_step_to_a_slide_that_is_not_there_stops_the_plan() {
    let (editor, _app) = editor();
    assert!(message(apply(&editor, &[step("go_to_slide", &[("number", "9")])])).contains("no slide 9"));
    let cell = step("set_text", &[("shape", "#5"), ("text", "x"), ("row", "3"), ("column", "1")]);
    assert!(message(apply(&editor, &[cell])).contains("existing table cell"));
}

#[test]
fn a_final_or_empty_presentation_is_not_touched() {
    let (editor, app) = editor();
    app.model(|m| m.is_final = true);
    assert!(message(editor.describe(&Cancel::new())).contains("marked as final"));
    app.model(|m| (m.is_final, m.slides) = (false, vec![]));
    assert!(message(editor.describe(&Cancel::new())).contains("no slides"));
}

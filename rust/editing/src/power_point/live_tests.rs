//! Runs in the real Microsoft PowerPoint, on a presentation made here. Refuses to start while PowerPoint is already open.
//! One at a time: `cargo test -p fuse-editing power_point::live -- --ignored --test-threads=1`

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::testing::{PNG, TempFolder, apply, apply_one_then_cancel, message, step};
use crate::win::com::{Com, ComError};

/// Every action once, on the first slide and a slide it adds.
pub fn every_action(title: &str, body: &str, table: &str, right: &str) -> Vec<EditStep> {
    let title_look = [("bold", "true"), ("italic", "true"), ("underline", "true"), ("color", "#0A3D62"), ("align", "center")];
    vec![
        step("set_text", &[("shape", title), ("text", "Doanh thu tăng 12%")]),
        step("set_font", &[&[("shape", title), ("font", "Arial"), ("size", "48")][..], &title_look].concat()),
        step("set_text", &[("shape", body), ("text", "Tóm tắt\nMạnh nhất ở miền Nam")]),
        step("set_text", &[("shape", table), ("text", "Vùng"), ("row", "2"), ("column", "2")]),
        step("place", &[("shape", body), ("x", "60"), ("y", "130"), ("width", "420"), ("height", "160")]),
        step("set_fill", &[("shape", right), ("color", "#E58E26")]),
        step("set_line", &[("shape", right), ("color", "#0A3D62"), ("width", "3")]),
        step("set_background", &[("color", "#F6E58D")]),
        step(
            "add_shape",
            &[
                ("kind", "rounded_rectangle"),
                ("x", "500"),
                ("y", "120"),
                ("width", "400"),
                ("height", "150"),
                ("name", "card"),
                ("color", "#FFFFFF"),
            ],
        ),
        step(
            "add_text",
            &[("text", "Ghi chú"), ("x", "520"), ("y", "140"), ("width", "300"), ("name", "note"), ("size", "28"), ("color", "#333333")],
        ),
        step("set_order", &[("shape", "card"), ("to", "back")]),
        step("add_image", &[("picture", "dot.png"), ("x", "520"), ("y", "200"), ("width", "40"), ("height", "40"), ("name", "dot")]),
        step("add_slide", &[("layout", "Title Only")]),
        step("go_to_slide", &[("number", "3")]),
        step("set_text", &[("shape", "Slide hai"), ("text", "Slide ba")]),
        step("set_layout", &[("layout", "Two Content")]),
        step("delete", &[("shape", "Slide ba")]),
    ]
}

struct RealPowerPoint {
    folder: TempFolder,
    file: PathBuf,
    editor: PowerPointEditor,
}

fn application() -> Result<Com, ComError> {
    Com::create(&com::class_of("PowerPoint.Application").expect("PowerPoint is not installed"))
}

/// Calls PowerPoint as the test's own hand, apart from the editor.
fn office<T: Send>(work: impl FnOnce(&Com) -> Result<T, ComError> + Send) -> T {
    on_office_thread(|| Ok(work(&application()?)?)).unwrap()
}

impl RealPowerPoint {
    fn start() -> Self {
        assert!(
            win::processes_named(session::PROCESS_NAME).is_empty(),
            "PowerPoint is open. Close it yourself before running these tests."
        );
        let folder = TempFolder::new();
        let file = folder.file("deck.pptx");
        let path = file.to_str().unwrap().to_owned();
        office(|app| {
            let deck = app.call("Presentations.Add", [(-1).into()])?.object()?;
            let slide = add_slide(&deck, 1, 2)?;
            slide.item("Shapes", 1)?.set("TextFrame.TextRange.Text", "Doanh thu quý 3")?;
            let body = slide.item("Shapes", 2)?.object("TextFrame.TextRange")?;
            body.set("Text", "Tổng quan\rTăng 12% so với quý trước")?;
            let line = |i: i32| body.call("Paragraphs", [i.into(), 1.into()])?.object();
            line(1)?.set("Font.Bold", -1)?;
            line(1)?.set("Font.Size", 40)?;
            line(2)?.call("Characters", [1.into(), 8.into()])?.object()?.set("Font.Color.RGB", 255)?;
            let size = [2.into(), 2.into(), 600.into(), 300.into(), 300.into(), 80.into()];
            let table = slide.call("Shapes.AddTable", size)?.object()?;
            let cell = table.call("Table.Cell", [1.into(), 1.into()])?.object()?;
            cell.set("Shape.TextFrame.TextRange.Text", "Tháng")?;
            let add =
                |kind: i32, x: i32| slide.call("Shapes.AddShape", [kind.into(), x.into(), 400.into(), 60.into(), 60.into()])?.object();
            let (left, right) = (add(1, 50)?, add(9, 150)?);
            right.set("TextFrame.TextRange.Text", "B")?;
            left.set("Name", "Left")?;
            right.set("Name", "Right")?;
            // Selected one after the other, because a list of names would need an array.
            left.call("Select", [(-1).into()])?;
            right.call("Select", [0.into()])?;
            app.call("ActiveWindow.Selection.ShapeRange.Group", [])?;
            app.call("ActiveWindow.Selection.Unselect", [])?;
            add_slide(&deck, 2, 6)?.item("Shapes", 1)?.set("TextFrame.TextRange.Text", "Slide hai")?;
            deck.item("Windows", 1)?.call("View.GotoSlide", [1.into()])?;
            deck.call("SaveAs", [(&*path).into()]).map(drop)
        });
        let editor = PowerPointEditor::new(Arc::default()).with_step_pause(Duration::from_millis(50));
        Self { folder, file, editor }
    }

    fn with_deck<T: Send>(&self, work: impl FnOnce(&Com, &Com) -> Result<T, ComError> + Send) -> T {
        let file = self.file.to_str().unwrap();
        office(|app| {
            for i in 1..=app.int("Presentations.Count")? {
                let deck = app.item("Presentations", i)?;
                if deck.text("FullName")? == file {
                    return work(app, &deck);
                }
            }
            panic!("The test presentation is gone.")
        })
    }

    /// What PowerPoint draws, which does not depend on Fuse's own comparison.
    fn pictures(&self, name: &str) -> Vec<Vec<u8>> {
        let path = |i: i32| self.folder.file(&format!("{name}{i}.png"));
        let count = self.with_deck(|_, deck| {
            let count = deck.int("Slides.Count")?;
            for i in 1..=count {
                let arguments = [path(i).to_str().unwrap().into(), "PNG".into(), 960.into(), 540.into()];
                deck.item("Slides", i)?.call("Export", arguments)?;
            }
            Ok(count)
        });
        (1..=count).map(|i| fs::read(path(i)).unwrap()).collect()
    }

    fn describe(&self) -> String {
        self.editor.describe(&Cancel::new()).unwrap()
    }
    fn undo(&self) -> Outcome<()> {
        self.editor.undo_last_plan(&Cancel::new())
    }
    fn title(&self) -> String {
        self.with_deck(|_, deck| title_of(deck, 1)?.text("Text"))
    }

    fn interrupted(&self, steps: &[EditStep], happens: impl Fn()) -> String {
        let plan = crate::testing::plan(DesignApp::PowerPoint, steps);
        message(self.editor.apply(&plan, &Cancel::new(), &mut |_| happens()))
    }
}

impl Drop for RealPowerPoint {
    fn drop(&mut self) {
        if win::processes_named(session::PROCESS_NAME).is_empty() {
            return;
        }
        self.with_deck(|app, deck| {
            deck.set("Saved", -1)?;
            deck.call("Close", [])?;
            if app.int("Presentations.Count")? == 0 {
                app.call("Quit", [])?;
            }
            Ok(())
        });
        let is_gone = (0..200).any(|_| {
            thread::sleep(Duration::from_millis(100));
            win::processes_named(session::PROCESS_NAME).is_empty()
        });
        assert!(is_gone || thread::panicking(), "PowerPoint stayed open, so something still holds on to it.");
    }
}

fn add_slide(deck: &Com, at: i32, layout: i32) -> Result<Com, ComError> {
    let layout = deck.item("SlideMaster.CustomLayouts", layout)?;
    deck.call("Slides.AddSlide", [at.into(), (&layout).into()])?.object()
}

fn title_of(deck: &Com, slide: i32) -> Result<Com, ComError> {
    deck.item("Slides", slide)?.item("Shapes", 1)?.object("TextFrame.TextRange")
}

fn id(description: &str, contains: &str) -> String {
    let line = description.lines().find(|l| l.starts_with('#') && l.contains(contains)).unwrap();
    line.split(' ').next().unwrap().into()
}

fn title_steps(id: &str) -> [EditStep; 2] {
    ["One", "Two"].map(|text| step("set_text", &[("shape", id), ("text", text)]))
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn every_action_shows_up_and_one_undo_restores_the_slides() {
    let real = RealPowerPoint::start();
    assert!(real.editor.is_available(&Cancel::new()));
    real.editor.pictures.add(real.folder.write("dot.png", PNG)).unwrap();
    let before = real.pictures("before");
    let text = real.describe();
    assert!(text.contains("Slide 1 of 2, 960 x 540 points"), "{text}");
    let steps = every_action(&id(&text, "Doanh thu"), &id(&text, "Tổng quan"), &id(&text, "table of"), &id(&text, "\"Right\""));
    assert_eq!(apply(&real.editor, &steps).unwrap(), steps);

    let changed = real.describe();
    assert!(changed.contains("Slide 3 of 3") && !changed.contains("Slide hai"), "{changed}");
    let bold = real.with_deck(|_, deck| {
        let lines = deck.item("Slides", 1)?.item("Shapes", 3)?.object("TextFrame.TextRange")?;
        let font = |i: i32, name: &str| lines.call("Paragraphs", [i.into(), 1.into()])?.object()?.int(name);
        Ok((lines.text("Text")?, font(1, "Font.Bold")?, font(2, "Font.Bold")?, font(1, "Font.Size")?))
    });
    assert_eq!(bold, ("Tóm tắt\rMạnh nhất ở miền Nam".into(), -1, 0, 40));
    let after = real.pictures("after");
    assert_eq!(after.len(), 3);
    assert_ne!(before[0], after[0]);

    real.undo().unwrap();
    assert!(real.pictures("restored") == before, "The slides look different after the undo.");
    assert!(real.undo().is_err());
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn undo_leaves_the_users_later_changes_alone() {
    let real = RealPowerPoint::start();
    apply(&real.editor, &title_steps("Doanh thu quý 3")[..1]).unwrap();
    real.with_deck(|app, deck| {
        title_of(deck, 2)?.set("Text", "User")?;
        app.call("StartNewUndoEntry", []).map(drop)
    });
    assert!(message(real.undo()).contains("Ctrl+Z"));
    assert_eq!(real.title(), "One");
    assert_eq!(real.with_deck(|_, deck| title_of(deck, 2)?.text("Text")), "User");
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn cancelling_keeps_finished_steps_undoable() {
    let real = RealPowerPoint::start();
    let title = id(&real.describe(), "Doanh thu");
    assert_eq!(apply_one_then_cancel(&real.editor, &title_steps(&title)), 1);
    assert_eq!(real.title(), "One");
    real.undo().unwrap();
    assert_eq!(real.title(), "Doanh thu quý 3");
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn plans_that_cannot_work_change_nothing() {
    let real = RealPowerPoint::start();
    let first = step("set_text", &[("shape", "Doanh thu quý 3"), ("text", "Changed")]);
    let bad = [
        (step("delete", &[("shape", "#999")]), "isn't on this slide"),
        (step("set_font", &[("shape", "Doanh thu quý 3"), ("font", "Fuse No Such Font")]), "isn't installed"),
        (step("add_image", &[("picture", r"C:\Windows\win.ini"), ("x", "0"), ("y", "0")]), "no picture"),
        (step("set_layout", &[("layout", "No such layout")]), "no layout"),
    ];
    for (step, says) in bad {
        assert!(message(apply(&real.editor, &[first.clone(), step])).contains(says));
    }
    assert_eq!(real.title(), "Doanh thu quý 3");
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn a_plan_runs_on_the_described_slide_after_the_user_moves_on() {
    let real = RealPowerPoint::start();
    let title = id(&real.describe(), "Doanh thu");
    real.with_deck(|_, deck| deck.item("Windows", 1)?.call("View.GotoSlide", [2.into()]).map(drop));
    apply(&real.editor, &title_steps(&title)[..1]).unwrap();
    assert_eq!(real.title(), "One");
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn closing_the_presentation_partway_is_said_plainly() {
    let real = RealPowerPoint::start();
    let title = id(&real.describe(), "Doanh thu");
    let said = real.interrupted(&title_steps(&title), || {
        real.with_deck(|_, deck| {
            deck.set("Saved", -1)?;
            deck.call("Close", []).map(drop)
        });
    });
    assert!(said.contains("closed partway"), "{said}");
    let file = real.file.to_str().unwrap();
    office(|app| app.call("Presentations.Open", [file.into()]).map(drop));
    assert_eq!(real.title(), "Doanh thu quý 3");
}

#[test]
#[ignore = "opens the real PowerPoint"]
fn a_failed_step_keeps_its_own_message_and_the_finished_steps_can_be_undone() {
    let real = RealPowerPoint::start();
    let table = id(&real.describe(), "table of");
    let steps = ["10", "20"].map(|x| step("place", &[("shape", &table), ("x", x)]));
    let said = real.interrupted(&steps, || {
        real.with_deck(|app, deck| {
            deck.item("Slides", 1)?.item("Shapes", 3)?.call("Delete", [])?;
            app.call("StartNewUndoEntry", []).map(drop)
        });
    });
    assert!(said.contains("isn't on this slide"), "{said}");
    real.undo().unwrap();
    let left = real.with_deck(|_, deck| deck.item("Slides", 1)?.item("Shapes", 3)?.float("Left"));
    assert!((left - 600.0).abs() < 0.1, "{left}");
}

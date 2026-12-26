use super::*;
use crate::panels::commands::tests::some;
use crate::panels::controls::said;
use crate::panels::pasting::Pasted;

const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

struct Desk {
    panel: PanelView,
    host: Rc<Host>,
    draft: Rc<Draft>,
    log: Rc<RefCell<Vec<String>>>,
    clip: Rc<RefCell<Option<Image>>>,
    folder: PathBuf,
}

fn open(name: &str, edge: ScreenEdge, draft: Rc<Draft>) -> Desk {
    stop_the_clock();
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let clip: Rc<RefCell<Option<Image>>> = Rc::default();
    let folder = std::env::temp_dir().join(format!("fuse-ask-{name}-{}", std::process::id()));
    let write = |log: &Rc<RefCell<Vec<String>>>| log.clone();
    let (sent, ran, closed, struck, held) = (write(&log), write(&log), write(&log), write(&log), clip.clone());
    let panel = ask(Asks {
        draft: draft.clone(),
        send: Box::new(move |r| sent.borrow_mut().push(format!("send {} +{}", r.text, r.files.len()))),
        close: Rc::new(move || closed.borrow_mut().push("close".into())),
        commands: Box::new(some),
        run: Box::new(move |id| ran.borrow_mut().push(format!("run {id}"))),
        hint: "Ask".into(),
        pasting: Pasting::new(move || held.borrow().clone().map(|i| Pasted { image: Some(i), files: vec![] }), folder.clone()),
        notice: None,
        struck: Rc::new(move || struck.borrow_mut().push("struck".into())),
        edge,
    });
    let host = Host::off_screen(layers([panel.el.clone().place(Place::Start, Place::Start)]), Size::new(560.0, 700.0), 1.0);
    host.lay_out();
    host.set_focus(panel.first_focus.as_ref());
    Desk { panel, host, draft, log, clip, folder }
}
impl Desk {
    fn key(&self, key: Key, mods: Mods) {
        self.host.key_down(key, mods, false);
        self.host.lay_out();
    }
    fn say(&self, text: &str) {
        self.host.text(text);
        self.host.lay_out();
    }
    fn log(&self) -> Vec<String> {
        self.log.take()
    }
    fn find(&self, id: &str) -> Option<El> {
        self.panel.el.find(id).filter(El::is_shown)
    }
    fn words(&self) -> Vec<String> {
        self.panel.el.descendants().iter().filter(|e| e.is_shown()).filter_map(said).collect()
    }
}

#[test]
fn an_empty_box_hangs_its_commands_and_words_fold_them_away() {
    let desk = open("fan", ScreenEdge::Top, Rc::default());
    assert!(desk.find("AskFan").is_some() && desk.find("Send").is_none());
    let whole = desk.panel.el.size();
    let held = desk.panel.held.as_ref().unwrap()(whole);
    // The island is only the box; the fan is below it.
    assert!(held.h < whole.h - 140.0 && held.h >= IDLE.h, "{held:?} of {whole:?}");
    desk.key(Key::DOWN, NONE);
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.log(), ["struck", "run undo"]);

    desk.say("why is this grey");
    assert!(desk.find("AskFan").is_none() && desk.find("Send").is_some());
    assert_eq!(desk.panel.held.as_ref().unwrap()(whole), whole);
    desk.key(Key::ENTER, Mods { shift: true, ..NONE });
    desk.say("really");
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.log(), ["send why is this grey\nreally +0"]);
    assert!(desk.draft.is_empty());
}

#[test]
fn a_commands_whole_name_runs_it_and_a_slash_is_never_a_question() {
    let label = some()[0].label.clone();
    let desk = open("named", ScreenEdge::Top, Rc::default());
    desk.say(&label);
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.log(), ["struck".to_owned(), format!("run {}", some()[0].id)]);

    let desk = open("slash", ScreenEdge::Top, Rc::default());
    desk.say("/qqqq");
    desk.key(Key::ENTER, NONE);
    assert!(desk.log().is_empty() && desk.words().iter().any(|w| w.contains("/qqqq")));
    // Another text, and what was said of the old one goes.
    desk.say("x");
    assert!(!desk.words().iter().any(|w| w.contains("/qqqq")));

    // With a file it is a question about the file.
    let draft = Rc::new(Draft::default());
    draft.files.borrow_mut().push("C:/notes.txt".into());
    let desk = open("file", ScreenEdge::Top, draft);
    desk.say(&label);
    desk.key(Key::ENTER, NONE);
    assert_eq!(desk.log(), [format!("send {label} +1")]);
}

#[test]
fn down_reaches_the_offered_command_and_escape_keeps_only_words() {
    let desk = open("keys", ScreenEdge::Top, Rc::default());
    desk.say(&some()[1].label);
    desk.key(Key::DOWN, NONE);
    let chip = desk.find(&commands::automation_id(&some()[1].id)).unwrap();
    assert!(chip.is_focused());
    desk.key(Key::ESCAPE, NONE);
    assert_eq!(desk.log(), ["close"]);
    assert_eq!(*desk.draft.text.borrow(), some()[1].label);

    let draft = Rc::new(Draft::default());
    draft.files.borrow_mut().push("C:/notes.txt".into());
    let desk = open("escape", ScreenEdge::Top, draft);
    desk.key(Key::ESCAPE, NONE);
    assert!(desk.draft.is_empty());
}

#[test]
fn a_paste_that_works_takes_back_what_was_said_of_the_one_that_failed() {
    let desk = open("paste", ScreenEdge::Top, Rc::default());
    // A file where the folder should be.
    let _ = std::fs::remove_dir_all(&desk.folder);
    std::fs::write(&desk.folder, "").unwrap();
    *desk.clip.borrow_mut() = Some(Image::new(4, 4, vec![255; 64]));
    let failed = |desk: &Desk| desk.words().iter().any(|w| w.starts_with("Could not save the pasted picture"));
    let paste = || desk.key(Key::char('V'), Mods { ctrl: true, ..NONE });
    paste();
    assert!(failed(&desk) && desk.draft.files.borrow().is_empty());
    std::fs::remove_file(&desk.folder).unwrap();
    paste();
    assert!(!failed(&desk) && desk.draft.files.borrow().len() == 1);
    // A picture alone can be asked about, and taken off again.
    assert!(desk.find("Send").is_some() && desk.find("AskFan").is_none());
    desk.find("RemoveFile1").unwrap().press();
    desk.host.lay_out();
    assert!(desk.draft.is_empty() && desk.find("AskFan").is_some());
    std::fs::remove_dir_all(&desk.folder).unwrap();
}

#[test]
fn a_file_dropped_twice_is_there_once() {
    let desk = open("drop", ScreenEdge::Top, Rc::default());
    let at = pt(200.0, 30.0);
    assert!(desk.host.drag(at, Event::DragOver(vec!["C:/A.txt".into()])));
    assert!(desk.host.drag(at, Event::Drop(vec!["C:/A.txt".into(), "c:/a.TXT".into(), "C:/b.txt".into()])));
    assert_eq!(desk.draft.files.borrow().len(), 2);
}

#[test]
fn on_the_bottom_edge_the_list_stands_on_the_box() {
    let desk = open("up", ScreenEdge::Bottom, Rc::default());
    let place = |el: &El| el.to(&desk.panel.el).unwrap().bounds(Rect::at(Point::default(), el.size()));
    let (fan, input) = (place(&desk.find("AskFan").unwrap()), place(&desk.find("AskText").unwrap()));
    assert!(fan.bottom() <= input.y + 0.01, "{fan:?} {input:?}");
    let close = place(&desk.find("Close").unwrap());
    assert!(close.y > fan.y + 100.0, "{close:?}");
    let whole = desk.panel.el.size();
    assert!(desk.panel.held.as_ref().unwrap()(whole).h < whole.h - 140.0);
}

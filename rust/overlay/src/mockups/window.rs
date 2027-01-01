//! The rebuilt screen in a window of its own over the monitor it came from. The user changes it by hand, or circles a spot and tells Fuse
//! what to do there; Fuse's answer comes back through [`MockupWindow::update`].

use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;

use super::art::{self, MockupArt, said};
use super::brief::{self, PinState};
use super::editor::Editor;
use super::live_sheet::LiveSheet;
use super::note_box::NoteBox;
use super::note_sheet;
use super::view::{MockupView, Outside};
use crate::panels::cord::CordEnd;
use crate::panels::pasting::{Pasting, stamp};
use crate::panels::view::Act;
use crate::panels::words::{fill, get};
use crate::placement::{MonitorArea, monitor_at};
use crate::stage::{Layer, Stage, StageEvent, Surface, Watch};

/// Takes the picture and the words that go with it.
pub type Copies = Box<dyn Fn(&Image, &str) -> Result<(), String>>;

/// Takes a page as it was and as the user wants it.
pub type Pairs = Box<dyn Fn(&Mockup, &Mockup)>;

/// What the window asks of whoever opened it.
pub struct Asks {
    /// Fuse should change this; it answers with [`MockupWindow::update`] or [`MockupWindow::fail`].
    pub revise: Box<dyn Fn(MockupRevision)>,
    /// Puts the picture and the brief that goes with it on the clipboard, together, or says why it could not.
    pub copy: Copies,
    /// A live page was copied: as it was, and as the user wants it.
    pub copied: Pairs,
    pub close: Box<dyn Fn()>,
}

pub struct MockupWindow {
    stage: Rc<dyn Stage>,
    surface: Rc<dyn Surface>,
    pub view: Rc<MockupView>,
    pasting: Rc<Pasting>,
    asks: Asks,
    /// Where the copied picture is also saved, so an AI that reads files can open it.
    export_folder: PathBuf,
    monitor: Cell<MonitorArea>,
    /// Fuse's last version: what the brief says the user changed from.
    rebuild: RefCell<Rc<Mockup>>,
    opened: Duration,
    notes: Cell<u32>,
    copies: Cell<u32>,
    me: Weak<Self>,
    _display: Watch,
}

fn broken(why: String) -> Fail {
    Fail::new(fill("MockupBroken", &[&why]), why)
}

impl MockupWindow {
    /// Fails when the mockup cannot be drawn: a colour that is not one, or a source picture that is not the size it says. `flaws`: a
    /// review's flaws to pin on the page, in the same image pixels as the mockup's source.
    pub fn new(
        stage: Rc<dyn Stage>,
        mockup: Mockup,
        pasting: Rc<Pasting>,
        export_folder: PathBuf,
        flaws: &[DesignFlaw],
        asks: Asks,
    ) -> Outcome<Rc<Self>> {
        art::check(&mockup).map_err(broken)?;
        let picture = Image::decode(&mockup.source.png, None).map_err(|e| broken(said(e)))?;
        let (wide, high, source) = (picture.width(), picture.height(), &mockup.source);
        if (wide as i32, high as i32) != (source.width, source.height) {
            let says = format!("{} x {}", source.width, source.height);
            return Err(broken(format!("The mockup's source picture is {wide} x {high} pixels but says it is {says}.")));
        }
        let live = mockup.is_live.then(|| LiveSheet::new(&picture, &mockup));
        let monitor = monitor_at(&stage.monitors(), source.screen_bounds.center());
        let is_live = mockup.is_live;

        let window: Rc<RefCell<Weak<Self>>> = Rc::default();
        let with = |act: fn(&Self)| -> Act {
            let window = window.clone();
            Rc::new(move || {
                let me = window.borrow().upgrade();
                if let Some(me) = me {
                    act(&me);
                }
            })
        };
        let outside = Outside {
            copy: with(Self::copy),
            close: with(|me| (me.asks.close)()),
            circled: with(Self::open_note),
            note_wanted: with(|me| {
                if me.view.note().is_none() {
                    me.open_note();
                }
            }),
            note_closed: with(Self::close_note),
        };
        let editor = Editor::new(mockup);
        let rebuild = editor.state().clone();
        let view = MockupView::new(editor, MockupArt::new(picture, live), monitor, outside);
        view.show_flaws(flaws);
        if is_live {
            view.tell(Some(get("LiveHint")));
        }
        let surface = stage.create(view.el.clone(), Layer::Board)?;
        surface.on_put_away(with(|me| (me.asks.close)()));
        let place = with(Self::place);
        let display = stage.on_event(Rc::new(move |event| {
            if *event == StageEvent::DisplayChanged {
                place();
            }
        }));
        let me = Rc::new_cyclic(|me| Self {
            stage,
            surface,
            view,
            pasting,
            asks,
            export_folder,
            monitor: Cell::new(monitor),
            rebuild: RefCell::new(rebuild),
            opened: now(),
            notes: Cell::default(),
            copies: Cell::default(),
            me: me.clone(),
            _display: display,
        });
        *window.borrow_mut() = me.me.clone();
        Ok(me)
    }

    pub fn show(&self) {
        self.place();
        self.surface.activate();
        self.view.el.focus();
    }
    fn place(&self) {
        let monitor = monitor_at(&self.stage.monitors(), self.monitor.get().bounds.center());
        self.monitor.set(monitor);
        self.view.place(monitor);
        self.surface.show(monitor.bounds);
    }

    /// A revision was sent and Fuse has not answered yet.
    pub fn is_waiting(&self) -> bool {
        self.view.note().is_some_and(|note| note.is_waiting())
    }
    fn is_live(&self) -> bool {
        self.view.see(|e| e.state().is_live)
    }

    /// What the user sees at rest, the size of the source picture.
    pub fn picture(&self) -> Result<Image, String> {
        self.view.see(|e| self.view.art.picture(e.state(), &e.in_drawing_order(), e.homes()))
    }
    /// The picture that is copied. On a live page it carries the user's circles, their notes and the list of changes too, because many
    /// chats keep only the picture of a copy and drop the words that came with it.
    pub fn copied_picture(&self) -> Result<Image, String> {
        let page = self.picture()?;
        if !self.is_live() {
            return Ok(page);
        }
        let left = self.left();
        // As on its pin and in the brief.
        let first = left.len() + 1;
        self.view.see(|e| {
            let pins = brief::pending(&self.rebuild.borrow(), e.state(), &left);
            let left = pins.into_iter().map(brief::left);
            let changes = brief::live_changes(&self.rebuild.borrow(), e.state());
            note_sheet::draw(&page, &e.state().notes, &left.chain(changes).collect::<Vec<_>>(), first)
        })
    }
    /// The review's flaws, or what an earlier check found still not right, without the user's own notes.
    fn left(&self) -> Vec<PinState> {
        let pins = self.view.pins().into_iter().filter(|p| p.note.is_none());
        pins.map(|p| PinState { number: p.number, flaw: p.flaw.clone(), is_done: p.is_done() }).collect()
    }
    /// The brief as it would be copied now, without saving or copying anything.
    pub fn brief(&self, picture_path: Option<&str>) -> String {
        let write = if self.is_live() { brief::write_live } else { brief::write };
        self.view.see(|e| write(&self.rebuild.borrow(), e.state(), &self.left(), picture_path))
    }

    /// The picture and a brief for the user's own AI, in one copy: the picture is also saved as a file and the brief names it. When the
    /// file cannot be saved the copy still goes, and the line says why the path is missing.
    fn copy(&self) {
        self.view.finish_retyping();
        let is_live = self.is_live();
        // A note still open goes with the copy, as if it had been sent.
        if let Some(open) = self.view.note().filter(|note| is_live && note.is_ready()) {
            self.send(&open);
        }
        let picture = match self.copied_picture() {
            Ok(picture) => picture,
            Err(why) => return self.view.tell(Some(&fill("MockupBroken", &[&why]))),
        };
        let saved = self.save(&picture);
        let path = saved.as_ref().ok().map(|p| p.display().to_string());
        let brief = self.brief(path.as_deref());
        if let Err(why) = (self.asks.copy)(&picture, &brief) {
            // Another program holds the clipboard.
            return self.view.tell(Some(&fill("BriefNotCopied", &[&why])));
        }
        self.copies.set(self.copies.get() + 1);
        if is_live {
            let now = self.view.see(|e| e.state().clone());
            let was = self.rebuild.borrow().clone();
            (self.asks.copied)(&was, &now);
        }
        match saved {
            Ok(_) => self.view.tell(Some(get(if is_live { "LiveCopied" } else { "BriefCopied" }))),
            Err(why) => self.view.tell(Some(&fill("BriefCopiedNoFile", &[&why]))),
        }
    }
    fn save(&self, picture: &Image) -> io::Result<PathBuf> {
        std::fs::create_dir_all(&self.export_folder)?;
        let path = self.export_folder.join(format!("fuse-{}.png", stamp()));
        std::fs::write(&path, picture.encode_png().map_err(io::Error::other)?)?;
        Ok(path)
    }

    // ---- Telling Fuse

    fn open_note(&self) {
        self.view.finish_retyping();
        if let Some(open) = self.view.note() {
            if open.is_waiting() {
                // Fuse's answer still has to land here.
                return self.view.edit(|e| e.circle(&open.ring()));
            }
            // What was written about the circle before stays there. Fuse can do only one at a time, so elsewhere the words go along to the
            // new one.
            if open.is_ready() {
                if !self.is_live() {
                    return self.open(&open);
                }
                self.keep(&open);
            }
        }
        let with = |act: fn(&Self)| -> Act {
            let me = self.me.clone();
            Rc::new(move || {
                if let Some(me) = me.upgrade() {
                    act(&me);
                }
            })
        };
        let hint = get(if self.is_live() { "LiveNote" } else { "MockupNote" });
        let sent = with(|me| {
            if let Some(note) = me.view.note() {
                me.send(&note);
            }
        });
        let note = NoteBox::new(&self.pasting, self.stage.is_motion_on(), hint, sent, with(Self::close_note));
        self.open(&note);
    }
    fn open(&self, note: &Rc<NoteBox>) {
        self.view.see(|e| note.be_about(e));
        self.view.open_note(note);
        note.field.input.focus();
    }
    fn close_note(&self) {
        // While Fuse works the note stays, so its answer has somewhere to land.
        if self.is_waiting() {
            return;
        }
        self.view.close_note();
        self.view.edit(Editor::forget_loop);
        self.view.el.focus();
    }
    fn send(&self, note: &NoteBox) {
        self.view.finish_retyping();
        if self.is_live() {
            self.keep(note);
            return self.close_note();
        }
        let current_png = match self.picture().and_then(|p| p.encode_png().map_err(said)) {
            Ok(png) => png.into(),
            Err(why) => return note.tell(Some(&fill("MockupBroken", &[&why]))),
        };
        let revision = self.view.see(|e| MockupRevision {
            current: (**e.state()).clone(),
            current_png,
            note: note.note(),
            focus: note.area(),
            focus_ids: e.focus_ids_in(&note.ring()),
            references: note.files(),
        });
        note.wait();
        self.notes.set(self.notes.get() + 1);
        self.view.tell(None);
        (self.asks.revise)(revision);
    }
    /// On a live page there is nothing to wait for: the note goes with the copy.
    fn keep(&self, note: &NoteBox) {
        self.notes.set(self.notes.get() + 1);
        let kept = MockupNote { text: note.note(), area: note.area(), pictures: note.files(), ring: note.ring() };
        self.view.edit(|e| e.add_note(kept));
    }

    /// Fuse's version, as one step the user can undo, with a line saying what it did. Fails, with nothing changed, when it cannot be
    /// drawn or is of another size.
    pub fn update(&self, change: MockupChange) -> Outcome<()> {
        art::check(&change.result).map_err(broken)?;
        let (to, on) = (&change.result.source, self.view.see(|e| (e.width(), e.height())));
        if (to.width, to.height) != on {
            let why = format!("Fuse's mockup is {} x {} pixels but the one on screen is {} x {}.", to.width, to.height, on.0, on.1);
            return Err(Fail::new(get("MockupWrongSize"), why));
        }
        let is_motion_on = self.stage.is_motion_on();
        let plays = is_motion_on && change.result.elements.iter().any(|e| e.motion != MockupMotion::None);
        self.view.end_cord(CordEnd::Pop, is_motion_on);
        self.view.close_note();
        self.view.edit(|e| {
            e.forget_loop();
            e.replace(change.result);
        });
        *self.rebuild.borrow_mut() = self.view.see(|e| e.state().clone());
        self.view.tell(Some(change.summary.trim()).filter(|s| !s.is_empty()));
        if plays {
            self.view.play(None);
        }
        self.view.el.focus();
        Ok(())
    }
    /// Fuse could not do it: the note keeps its words, with the reason above them.
    pub fn fail(&self, message: &str) {
        self.view.end_cord(CordEnd::Fizzle, self.stage.is_motion_on());
        match self.view.note().filter(|note| note.is_waiting()) {
            Some(note) => note.fail(message),
            None => self.view.tell(Some(message)),
        }
    }

    /// How this editor was used, as counts only: the user's own actions, and the pins ticked done as they are now.
    pub fn session(&self) -> MockupSession {
        let counts = self.view.see(Editor::counts);
        MockupSession {
            moves: counts.moves,
            resizes: counts.resizes,
            retypes: counts.retypes,
            motions_set: counts.motions_set,
            notes: self.notes.get(),
            pins_done: self.view.pins().iter().filter(|p| p.is_done()).count() as u32,
            copies: self.copies.get(),
            open: now() - self.opened,
        }
    }
}

impl Drop for MockupWindow {
    fn drop(&mut self) {
        self.surface.hide();
    }
}

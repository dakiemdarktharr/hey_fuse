//! One open reference board: the frozen picture over the monitor and its panel beside Tia.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use fuse_contracts::*;
use fuse_ui::{Color, El, Event, Image, Key, Size, Visibility};

use super::art::{BoardArt, cut_filling, to_rect};
use super::editor::{Editor, Element, Hole};
use super::model::State;
use super::view::BoardView;
use crate::away::away;
use crate::drawing::fresh_eyes::FreshView;
use crate::drawing::hole_fill;
use crate::panels::eyes::EyesButton;
use crate::panels::factory::BoardPanel;
use crate::panels::view::Act;
use crate::panels::words;
use crate::placement::{self, MonitorArea, monitor_at};
use crate::stage::{Layer, Stage, StageEvent, Surface, Watch};

/// The generators take no mask, so the hole is shown to them as a colour no background has.
const FILL_PROMPT: &str = "The solid magenta rectangle is a hole in this picture. Paint over it so that the background around it continues naturally through it. Put no object, text, border or magenta there. Keep the framing and everything outside the hole exactly as they are.";
const HOLE_COLOR: Color = Color::rgb(255, 0, 255);

type Answer = Rc<dyn Fn(Option<ReferenceBoardResult>)>;
type Encode = Arc<dyn Fn(Raw) -> Result<Vec<u8>, String> + Send + Sync>;

/// A picture on its way to another thread.
pub struct Raw {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Raw {
    fn of(image: &Image) -> Self {
        Self { width: image.width(), height: image.height(), pixels: image.pixels().to_vec() }
    }
    pub fn into_png(self) -> Result<Vec<u8>, String> {
        Image::new(self.width, self.height, self.pixels).encode_png().map_err(|e| e.message())
    }
}

pub struct BoardWindow {
    me: Weak<Self>,
    stage: Rc<dyn Stage>,
    shot: Screenshot,
    region: PixelRect,
    images: Option<Arc<dyn ImageGenerator>>,
    answer: Answer,
    surface: Rc<dyn Surface>,
    pub view: Rc<BoardView>,
    pub panel: BoardPanel,
    pub eyes: EyesButton,
    closed: Cancel,
    is_filling: Cell<bool>,
    encode: RefCell<Encode>,
    _display: Watch,
}

impl BoardWindow {
    /// `images`: None hides the button for a generated filling. `answer` may be called more than once; the first one counts.
    pub fn new(
        stage: Rc<dyn Stage>,
        context: &ScreenContext,
        region: PixelRect,
        images: Option<Arc<dyn ImageGenerator>>,
        answer: impl Fn(Option<ReferenceBoardResult>) + 'static,
    ) -> Outcome<Rc<Self>> {
        let shot = context.screenshot.clone();
        let broken = |why: String| Fail::new("Fuse's picture of the screen is broken. Circle it again.", why);
        let picture = Image::decode(&shot.png, None).map_err(|e| broken(e.to_string()))?;
        if (picture.width(), picture.height()) != (shot.width as u32, shot.height as u32) {
            let (w, h) = (picture.width(), picture.height());
            return Err(broken(format!("The screenshot says {} x {} but its picture is {w} x {h}.", shot.width, shot.height)));
        }
        let monitor = monitor_at(&stage.monitors(), region.center());
        let unit = monitor.scale * shot.width as f64 / shot.screen_bounds.width as f64;
        let elements = context.elements.iter().map(|e| Element { name: e.name.clone(), bounds: to_image(&shot, e.bounds) }).collect();
        let editor = Editor::new(BoardArt::new(picture, unit), to_image(&shot, region), elements);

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
        let to_fill = window.clone();
        let fill = images.as_ref().map(|_| -> Rc<dyn Fn(i32)> {
            Rc::new(move |piece| {
                let me = to_fill.borrow().upgrade();
                if let Some(me) = me {
                    me.fill(piece);
                }
            })
        });
        let view = BoardView::new(editor, (shot.width, shot.height, shot.screen_bounds), monitor, fill);
        let surface = stage.create(view.el.clone(), Layer::Board)?;

        let eyes = EyesButton { el: EyesButton::new().el.id("FreshEyes") };
        let shown = Rc::downgrade(&view);
        eyes.on_change(move |to| {
            if let Some(view) = shown.upgrade() {
                view.show_fresh_view(to);
            }
        });
        let button = eyes.el.weak();
        view.on_fresh_view_ended(Rc::new(move || {
            if let Some(el) = button.get() {
                EyesButton { el }.set_view(FreshView::Normal);
            }
        }));
        let tools = Rc::downgrade(&view);
        let panel = BoardPanel::new(
            move |tool| {
                if let Some(view) = tools.upgrade() {
                    view.finish_writing();
                    view.edit(|e| e.choose(tool));
                }
            },
            with(Self::use_it),
            with(|me| {
                me.view.finish_writing();
                me.view.edit(Editor::undo);
            }),
            with(Self::escape),
            with(|me| (me.answer)(None)),
            Some(&eyes),
        );
        let keys = Rc::downgrade(&view);
        let _ = panel.panel.el.clone().on_first(move |_, event| {
            let (Event::KeyDown { key, mods, .. }, Some(view)) = (event, keys.upgrade()) else { return false };
            view.on_shared_key(*key, *mods)
        });
        let escape = with(Self::escape);
        let _: El = view.el.clone().on(move |_, event| {
            let is_escape = matches!(event, Event::KeyDown { key: Key::ESCAPE, .. });
            if is_escape {
                escape();
            }
            is_escape
        });
        let (undo, board) = (panel.undo.el.weak(), Rc::downgrade(&view));
        view.on_change(Rc::new(move || {
            if let (Some(undo), Some(view)) = (undo.get(), board.upgrade()) {
                undo.set_visibility(if view.see(Editor::can_undo) { Visibility::Visible } else { Visibility::Hidden });
            }
        }));
        let place = with(Self::place);
        let display = stage.on_event(Rc::new(move |event| {
            if *event == StageEvent::DisplayChanged {
                place();
            }
        }));
        let me = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            stage,
            shot,
            region,
            images,
            answer: Rc::new(answer),
            surface,
            view,
            panel,
            eyes,
            closed: Cancel::new(),
            is_filling: Cell::default(),
            encode: RefCell::new(Arc::new(Raw::into_png)),
            _display: display,
        });
        *window.borrow_mut() = me.me.clone();
        Ok(me)
    }

    fn monitor(&self) -> MonitorArea {
        monitor_at(&self.stage.monitors(), self.region.center())
    }
    pub fn show(&self) {
        self.place();
        // Opened by the user's own loop, and Delete, Ctrl+Z and the arrows should work at once.
        self.surface.activate();
        self.view.el.focus();
    }
    fn place(&self) {
        let monitor = self.monitor();
        self.view.place(monitor);
        self.surface.show(monitor.bounds);
    }

    /// Off the region if she and the panel fit beside it, otherwise in the corner, where they hide the least.
    pub fn tia_place(&self, now: PixelPoint) -> PixelPoint {
        let monitor = self.monitor();
        let at = placement::beside_region(self.region, Size::new(290.0, 240.0), now, &monitor);
        if placement::overlap(placement::tia_body(at, &monitor), self.region) {
            placement::keep_tia(PixelPoint::new(monitor.work.right(), monitor.work.bottom()), &monitor)
        } else {
            at
        }
    }

    /// The board as it is now, for [`Self::restore`].
    pub fn state(&self) -> State {
        self.view.see(|e| e.state().clone())
    }
    /// The board as the user left it last time, with a line saying so.
    pub fn restore(&self, state: State) {
        self.view.edit(|e| e.restore(state));
        self.panel.tell(Some(words::get("BoardBack")));
    }

    /// Esc never throws work away; only the close button does.
    fn escape(&self) {
        if !self.view.see(Editor::can_undo) {
            (self.answer)(None);
        }
    }

    fn use_it(&self) {
        self.view.finish_writing();
        self.panel.use_it.el.set_enabled(false);
        self.panel.tell(None);
        let changes = self.view.see(Editor::describe);
        if changes.is_empty() {
            (self.answer)(Some(ReferenceBoardResult { image: self.shot.clone(), changes }));
            return;
        }
        let picture = match self.view.see(|e| e.art.flatten(e.state())) {
            Ok(picture) => Raw::of(&picture),
            Err(error) => return self.could_not_pack(&error.message()),
        };
        // Packing a 4K picture takes a moment; the board stays smooth meanwhile.
        let (encode, me) = (self.encode.borrow().clone(), self.me.clone());
        away(
            move || encode(picture),
            move |packed| {
                let Some(me) = me.upgrade() else { return };
                match packed {
                    Ok(png) => {
                        let image = Screenshot { png: png.into(), ..me.shot.clone() };
                        (me.answer)(Some(ReferenceBoardResult { image, changes }));
                    }
                    Err(why) => me.could_not_pack(&why),
                }
            },
        );
    }
    /// The work is kept, and Use can be pressed again.
    fn could_not_pack(&self, why: &str) {
        self.panel.use_it.el.set_enabled(true);
        self.panel.tell(Some(&words::fill("BoardUseFailed", &[&why])));
    }
    #[cfg(test)]
    pub fn encode_with(&self, encode: Encode) {
        *self.encode.borrow_mut() = encode;
    }

    // ---- Generated filling

    fn fill(&self, piece: i32) {
        let hole = self.view.see(Editor::hole).filter(|h| h.piece == piece);
        let (Some(hole), Some(images)) = (hole.filter(|_| !self.is_filling.get()), self.images.clone()) else { return };
        self.is_filling.set(true);
        self.panel.tell(None);
        self.view.show_filling(true);

        let is_portrait = hole_fill::is_portrait(hole.home);
        let frame = self.view.see(|e| hole_fill::frame(hole.home, e.art.width(), e.art.height()));
        let seen = match self.what_is_around(&hole, frame, is_portrait) {
            Ok(seen) => Raw::of(&seen),
            Err(error) => return self.filled(piece, Err(Fail::new(error.message(), ""))),
        };
        let (closed, me) = (self.closed.clone(), self.me.clone());
        let generate = move || -> Outcome<GeneratedImage> {
            let png = seen.into_png().map_err(|e| Fail::new(e, ""))?;
            closed.check()?;
            let request = ImageRequest {
                prompt: FILL_PROMPT.into(),
                tier: ImageTier::Draft,
                references: vec![png.into()],
                mask: None,
                portrait: is_portrait,
            };
            images.generate(&request, &closed)
        };
        away(generate, move |made| {
            let Some(me) = me.upgrade().filter(|me| !me.closed.is_cancelled()) else { return };
            let broken = |e: windows::core::Error| Fail::new(words::get("BoardFillBroken"), e.to_string());
            let filling = made.and_then(|made| {
                let image = Image::decode(&made.png, None).map_err(broken)?;
                cut_filling(&image, frame, hole.home).map_err(broken)
            });
            me.filled(piece, filling);
        });
    }
    /// Only the hole's own layer, so nothing lying over the hole ends up in the background.
    fn what_is_around(&self, hole: &Hole, frame: PixelRect, is_portrait: bool) -> windows::core::Result<Image> {
        const LONGEST: i32 = 1536;
        const SHORTEST: i32 = 1024;
        let size = if is_portrait { (SHORTEST, LONGEST) } else { (LONGEST, SHORTEST) };
        self.view.see(|e| {
            e.art.crop(e.state(), hole.layer.as_deref(), frame, Some(size), |canvas| canvas.fill_rect(to_rect(hole.home), HOLE_COLOR))
        })
    }
    fn filled(&self, piece: i32, filling: Outcome<Image>) {
        match filling {
            Ok(filling) => {
                self.view.edit(|e| e.fill(piece, &filling));
            }
            Err(Fail::Because { message, .. }) => self.panel.tell(Some(&words::fill("BoardFillFailed", &[&message]))),
            Err(Fail::Cancelled) => {}
        }
        self.is_filling.set(false);
        self.view.show_filling(false);
    }
}

impl Drop for BoardWindow {
    fn drop(&mut self) {
        self.closed.cancel();
        self.surface.hide();
    }
}

fn to_image(shot: &Screenshot, on_screen: PixelRect) -> PixelRect {
    let b = shot.screen_bounds;
    let (sx, sy) = (shot.width as f64 / b.width as f64, shot.height as f64 / b.height as f64);
    let at = |v: i32, by: f64| (v as f64 * by).round_ties_even() as i32;
    let (left, top) = (at(on_screen.x - b.x, sx), at(on_screen.y - b.y, sy));
    PixelRect::new(left, top, at(on_screen.right() - b.x, sx) - left, at(on_screen.bottom() - b.y, sy) - top)
}

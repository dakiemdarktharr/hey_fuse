//! What a window is made of: a tree of elements, each with a [`Widget`] that decides its size, its look and what it does.
//!
//! Sizes are worked out as WPF does it, because Fuse's panels were designed there: first every element says how large it wants to be,
//! then each is given a place, with margins and alignment.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use crate::events::*;
use crate::geometry::*;
use crate::host::Host;
use crate::paint::*;

/// The part of an element that is its own. Everything has a default: a widget with none of these is an empty box.
pub trait Widget: 'static {
    /// The size it wants in this much room (which may be infinite), without margins. Asks its children with [`El::measure`].
    fn measure(&self, el: &El, room: Size) -> Size {
        stacked_measure(el, room)
    }
    /// Places its children with [`El::arrange`] in the size it got.
    fn arrange(&self, el: &El, size: Size) {
        for child in el.children().iter() {
            child.arrange(Rect::at(Point::default(), size));
        }
    }
    /// Behind its children.
    fn paint(&self, _el: &El, _canvas: &mut Canvas) {}
    /// In front of its children.
    fn paint_over(&self, _el: &El, _canvas: &mut Canvas) {}
    /// Whether this place is part of it. Its children are asked first.
    fn hits(&self, el: &El, at: Point) -> bool {
        Rect::at(Point::default(), el.size()).contains(at)
    }
    /// True when it has dealt with it, so its parents are not told.
    fn event(&self, _el: &El, _event: &Event) -> bool {
        false
    }
    fn as_any(&self) -> &dyn std::any::Any;
}

/// Every child in the same place, one over the other.
pub(crate) fn stacked_measure(el: &El, room: Size) -> Size {
    el.children().iter().fold(Size::default(), |most, child| most.max(child.measure(room)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Stretch,
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Visible,
    /// Keeps its room.
    Hidden,
    /// Takes no room.
    Collapsed,
}

/// Which clicks an element takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HitTest {
    #[default]
    All,
    /// It and everything in it let clicks through to what is behind.
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
    Cross,
    Move,
    SizeWidth,
    SizeHeight,
    SizeDown,
    SizeUp,
    None,
}

/// What it is to a screen reader. Elements without a role are looked through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    None,
    Group,
    Button,
    CheckBox,
    Radio,
    Slider,
    Text,
    TextInput,
    Image,
    Tab,
    ListItem,
    Dialog,
    Status,
}

type Listener = Rc<dyn Fn(&El, &Event) -> bool>;

pub struct Node {
    widget: Box<dyn Widget>,
    children: RefCell<Rc<[El]>>,
    parent: RefCell<Weak<Node>>,
    pub(crate) host: RefCell<Weak<Host>>,

    margin: Cell<Edges>,
    width: Cell<Option<f64>>,
    height: Cell<Option<f64>>,
    min: Cell<Size>,
    max: Cell<Size>,
    across: Cell<Place>,
    down: Cell<Place>,
    /// What the parent's layout goes by: a grid's column and row, a dock's side.
    slot: Cell<(u16, u16)>,
    span: Cell<(u16, u16)>,
    /// Where a [`crate::Free`] layout puts it.
    at: Cell<Point>,
    z: Cell<i32>,

    visibility: Cell<Visibility>,
    opacity: Cell<f64>,
    transform: Cell<Matrix>,
    /// The point its transform turns around, as a share of its size.
    origin: Cell<Point>,
    blur: Cell<f64>,
    clips: Cell<bool>,
    /// Only what lies in this shape shows and can be clicked, in its own units.
    cut: RefCell<Option<Path>>,
    /// How far it may draw past its own edges, in units: shadows, rings, crooked corners.
    bleed: Cell<f64>,
    ink: Cell<Option<Color>>,

    hit: Cell<HitTest>,
    enabled: Cell<bool>,
    focusable: Cell<bool>,
    click_focus: Cell<bool>,
    tab_stop: Cell<bool>,
    cursor: Cell<Option<Cursor>>,
    click: RefCell<Option<Rc<dyn Fn()>>>,
    listeners: RefCell<Vec<Listener>>,
    /// Told before anything inside it, from the root down.
    first: RefCell<Vec<Listener>>,
    tip: RefCell<Option<Rc<dyn Fn() -> El>>>,

    pub(crate) hovered: Cell<bool>,
    pub(crate) pressed: Cell<bool>,
    pub(crate) focused: Cell<bool>,

    role: Cell<Role>,
    name: RefCell<Rc<str>>,
    status: RefCell<Rc<str>>,
    help: RefCell<Rc<str>>,
    id: RefCell<Rc<str>>,
    /// Free for the owner's use.
    tag: Cell<u32>,

    measured_for: Cell<Option<Size>>,
    natural: Cell<Size>,
    desired: Cell<Size>,
    rect: Cell<Rect>,
    needs_arrange: Cell<bool>,
}

/// A handle on an element. Cheap to copy; the element lives as long as its parent or a handle.
#[derive(Clone)]
pub struct El(Rc<Node>);

pub struct WeakEl(Weak<Node>);

impl WeakEl {
    pub fn get(&self) -> Option<El> {
        self.0.upgrade().map(El)
    }
}

impl Clone for WeakEl {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Default for WeakEl {
    fn default() -> Self {
        Self(Weak::new())
    }
}

impl PartialEq for El {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

/// A builder that takes the element and gives it back, and a setter for later, for each property.
macro_rules! property {
    ($($(#[$doc:meta])* $name:ident, $set:ident: $kind:ty => $effect:ident;)*) => {$(
        $(#[$doc])*
        pub fn $name(self, value: $kind) -> Self {
            self.$set(value);
            self
        }
        pub fn $set(&self, value: $kind) {
            if self.0.$name.replace(value) != value {
                self.$effect();
            }
        }
    )*};
}

impl El {
    pub fn new(widget: impl Widget) -> Self {
        Self(Rc::new(Node {
            widget: Box::new(widget),
            children: RefCell::new(Rc::new([])),
            parent: RefCell::default(),
            host: RefCell::default(),
            margin: Cell::default(),
            width: Cell::default(),
            height: Cell::default(),
            min: Cell::default(),
            max: Cell::new(Size::INFINITE),
            across: Cell::default(),
            down: Cell::default(),
            slot: Cell::default(),
            span: Cell::new((1, 1)),
            at: Cell::default(),
            z: Cell::default(),
            visibility: Cell::default(),
            opacity: Cell::new(1.0),
            transform: Cell::default(),
            origin: Cell::default(),
            blur: Cell::default(),
            clips: Cell::default(),
            cut: RefCell::default(),
            bleed: Cell::new(12.0),
            ink: Cell::default(),
            hit: Cell::default(),
            enabled: Cell::new(true),
            focusable: Cell::default(),
            click_focus: Cell::new(true),
            tab_stop: Cell::new(true),
            cursor: Cell::default(),
            click: RefCell::default(),
            listeners: RefCell::default(),
            first: RefCell::default(),
            tip: RefCell::default(),
            hovered: Cell::default(),
            pressed: Cell::default(),
            focused: Cell::default(),
            role: Cell::default(),
            name: RefCell::new("".into()),
            status: RefCell::new("".into()),
            help: RefCell::new("".into()),
            id: RefCell::new("".into()),
            tag: Cell::default(),
            measured_for: Cell::default(),
            natural: Cell::default(),
            desired: Cell::default(),
            rect: Cell::default(),
            needs_arrange: Cell::new(true),
        }))
    }

    property! {
        margin, set_margin: Edges => invalidate_layout;
        slot, set_slot: (u16, u16) => invalidate_layout;
        span, set_span: (u16, u16) => invalidate_layout;
        at, set_at: Point => invalidate_place;
        z, set_z: i32 => invalidate_paint;
        min, set_min: Size => invalidate_layout;
        max, set_max: Size => invalidate_layout;
        across, set_across: Place => invalidate_layout;
        down, set_down: Place => invalidate_layout;
        opacity, set_opacity: f64 => invalidate_paint;
        /// The point its transform turns around, as a share of its size.
        origin, set_origin: Point => invalidate_paint;
        clips, set_clips: bool => invalidate_paint;
        bleed, set_bleed: f64 => invalidate_paint;
        ink, set_ink: Option<Color> => invalidate_paint;
        hit, set_hit: HitTest => no_effect;
        focusable, set_focusable: bool => no_effect;
        /// Whether a click on it brings it the keyboard, if it takes the keyboard at all.
        click_focus, set_click_focus: bool => no_effect;
        tab_stop, set_tab_stop: bool => no_effect;
        cursor, set_cursor: Option<Cursor> => no_effect;
        role, set_role: Role => no_effect;
        tag, set_tag: u32 => no_effect;
    }

    pub fn width(self, w: f64) -> Self {
        self.set_width(Some(w));
        self
    }
    pub fn height(self, h: f64) -> Self {
        self.set_height(Some(h));
        self
    }
    pub fn min_width(self, w: f64) -> Self {
        let min = self.0.min.get();
        self.min(Size::new(w, min.h))
    }
    pub fn max_width(self, w: f64) -> Self {
        let max = self.0.max.get();
        self.max(Size::new(w, max.h))
    }
    pub fn min_height(self, h: f64) -> Self {
        let min = self.0.min.get();
        self.min(Size::new(min.w, h))
    }
    pub fn max_height(self, h: f64) -> Self {
        let max = self.0.max.get();
        self.max(Size::new(max.w, h))
    }
    pub fn place(self, across: Place, down: Place) -> Self {
        self.across(across).down(down)
    }
    pub fn set_width(&self, w: Option<f64>) {
        if self.0.width.replace(w) != w {
            self.invalidate_layout();
        }
    }
    pub fn set_height(&self, h: Option<f64>) {
        if self.0.height.replace(h) != h {
            self.invalidate_layout();
        }
    }
    pub fn set_visibility(&self, v: Visibility) {
        let before = self.0.visibility.get();
        if before == v {
            return;
        }
        // Said before and after: what it covered shows again, and what it covers now is drawn.
        self.invalidate_paint();
        self.0.visibility.set(v);
        self.invalidate_paint();
        if before == Visibility::Collapsed || v == Visibility::Collapsed {
            self.invalidate_layout();
        }
        if v != Visibility::Visible
            && let Some(host) = self.host()
        {
            host.left(self);
        }
    }
    pub fn show(&self, is_shown: bool) {
        self.set_visibility(if is_shown { Visibility::Visible } else { Visibility::Collapsed });
    }
    pub fn set_transform(&self, m: Matrix) {
        if self.0.transform.get() != m {
            self.invalidate_paint();
            self.0.transform.set(m);
            self.invalidate_paint();
        }
    }
    pub fn transform(self, m: Matrix) -> Self {
        self.set_transform(m);
        self
    }
    /// Everything in it is drawn out of focus, by a blur of this radius as WPF counts it. 0 costs nothing.
    pub fn set_blur(&self, radius: f64) {
        if self.0.blur.replace(radius) != radius {
            self.invalidate_paint();
        }
    }
    /// Shows only what lies in this shape, in its own units. None shows all of it.
    pub fn set_cut(&self, cut: Option<Path>) {
        let had = self.0.cut.borrow().is_some();
        if had || cut.is_some() {
            *self.0.cut.borrow_mut() = cut;
            self.invalidate_paint();
        }
    }
    pub fn get_cut(&self) -> Option<Path> {
        self.0.cut.borrow().clone()
    }
    pub fn set_enabled(&self, enabled: bool) {
        if self.0.enabled.replace(enabled) != enabled {
            self.invalidate_paint();
            if !enabled && let Some(host) = self.host() {
                host.left(self);
            }
        }
    }
    pub fn enabled(self, enabled: bool) -> Self {
        self.set_enabled(enabled);
        self
    }
    /// What a screen reader calls it.
    pub fn name(self, name: &str) -> Self {
        self.set_name(name);
        self
    }
    pub fn set_name(&self, name: &str) {
        *self.0.name.borrow_mut() = name.into();
    }
    /// What a screen reader adds about how it is now.
    /// More about it, for screen readers.
    pub fn set_help(&self, help: &str) {
        *self.0.help.borrow_mut() = help.into();
    }
    pub fn set_status(&self, status: &str) {
        *self.0.status.borrow_mut() = status.into();
    }
    /// How tests and assistive tools find it. Not shown to anybody.
    pub fn id(self, id: &str) -> Self {
        *self.0.id.borrow_mut() = id.into();
        self
    }
    /// Makes it a thing to press: with the mouse, with Enter or Space, or by a screen reader.
    pub fn on_click(self, click: impl Fn() + 'static) -> Self {
        *self.0.click.borrow_mut() = Some(Rc::new(click));
        if self.0.cursor.get().is_none() {
            self.0.cursor.set(Some(Cursor::Hand));
        }
        self.focusable(true)
    }
    /// Hears every event that reaches it, after its widget. Answer true to keep it from the parents.
    pub fn on(self, listener: impl Fn(&El, &Event) -> bool + 'static) -> Self {
        self.0.listeners.borrow_mut().push(Rc::new(listener));
        self
    }
    /// Hears events meant for it or anything in it, before they get there. Answer true to keep it from them.
    pub fn on_first(self, listener: impl Fn(&El, &Event) -> bool + 'static) -> Self {
        self.0.first.borrow_mut().push(Rc::new(listener));
        self
    }
    /// A small card shown beside the pointer when it rests here.
    pub fn tip(self, make: impl Fn() -> El + 'static) -> Self {
        *self.0.tip.borrow_mut() = Some(Rc::new(make));
        self
    }
    pub(crate) fn get_tip(&self) -> Option<Rc<dyn Fn() -> El>> {
        self.0.tip.borrow().clone()
    }
    pub fn with(self, children: impl IntoIterator<Item = El>) -> Self {
        self.set_children(children);
        self
    }

    pub(crate) fn node(&self) -> &Node {
        &self.0
    }
    pub fn weak(&self) -> WeakEl {
        WeakEl(Rc::downgrade(&self.0))
    }
    /// Its widget, when it is of this kind.
    pub fn widget<W: Widget>(&self) -> Option<&W> {
        self.0.widget.as_any().downcast_ref()
    }
    pub fn children(&self) -> Rc<[El]> {
        self.0.children.borrow().clone()
    }
    pub fn parent(&self) -> Option<El> {
        self.0.parent.borrow().upgrade().map(El)
    }
    pub fn get_width(&self) -> Option<f64> {
        self.0.width.get()
    }
    pub fn get_margin(&self) -> Edges {
        self.0.margin.get()
    }
    pub fn get_max(&self) -> Size {
        self.0.max.get()
    }
    pub fn get_slot(&self) -> (u16, u16) {
        self.0.slot.get()
    }
    pub fn get_span(&self) -> (u16, u16) {
        self.0.span.get()
    }
    pub fn get_at(&self) -> Point {
        self.0.at.get()
    }
    pub fn get_opacity(&self) -> f64 {
        self.0.opacity.get()
    }
    pub fn get_transform(&self) -> Matrix {
        self.0.transform.get()
    }
    pub fn get_visibility(&self) -> Visibility {
        self.0.visibility.get()
    }
    pub fn get_hit(&self) -> HitTest {
        self.0.hit.get()
    }
    pub fn get_role(&self) -> Role {
        self.0.role.get()
    }
    pub fn get_name(&self) -> Rc<str> {
        self.0.name.borrow().clone()
    }
    pub fn get_help(&self) -> Rc<str> {
        self.0.help.borrow().clone()
    }
    pub fn get_status(&self) -> Rc<str> {
        self.0.status.borrow().clone()
    }
    pub fn get_id(&self) -> Rc<str> {
        self.0.id.borrow().clone()
    }
    pub fn get_tag(&self) -> u32 {
        self.0.tag.get()
    }
    pub fn is_hovered(&self) -> bool {
        self.0.hovered.get()
    }
    pub fn is_pressed(&self) -> bool {
        self.0.pressed.get()
    }
    pub fn is_focused(&self) -> bool {
        self.0.focused.get()
    }
    /// Focused by someone using the keyboard. A ring after every click would be noise.
    pub fn shows_focus(&self) -> bool {
        self.is_focused() && self.host().is_some_and(|h| h.is_keyboard_in_use())
    }
    pub(crate) fn takes_click_focus(&self) -> bool {
        self.0.click_focus.get()
    }
    pub fn is_focusable(&self) -> bool {
        self.0.focusable.get() && self.is_enabled()
    }
    pub(crate) fn is_tab_stop(&self) -> bool {
        self.0.tab_stop.get()
    }
    pub(crate) fn click_action(&self) -> Option<Rc<dyn Fn()>> {
        self.0.click.borrow().clone()
    }
    pub(crate) fn own_cursor(&self) -> Option<Cursor> {
        self.0.cursor.get()
    }
    /// Itself and all it is in.
    pub fn is_enabled(&self) -> bool {
        self.ancestors().all(|e| e.0.enabled.get())
    }
    /// Itself and all it is in, up to a window's root.
    pub fn is_shown(&self) -> bool {
        self.ancestors().all(|e| e.0.visibility.get() == Visibility::Visible)
    }
    /// Presses it, as a click would.
    pub fn press(&self) {
        if self.is_enabled()
            && let Some(click) = self.click_action()
        {
            click();
        }
    }
    /// The colour words and lines have here: its own, or that of what it is in.
    pub fn ink_here(&self) -> Color {
        self.ancestors().find_map(|e| e.0.ink.get()).unwrap_or(Color::BLACK)
    }

    /// From itself up to the root.
    pub fn ancestors(&self) -> impl Iterator<Item = El> + use<> {
        std::iter::successors(Some(self.clone()), El::parent)
    }
    /// It and everything in it, parents before children.
    pub fn descendants(&self) -> Vec<El> {
        let mut all = vec![self.clone()];
        let mut at = 0;
        while at < all.len() {
            let children = all[at].children();
            // Right behind their parent, so the order is that of reading.
            all.splice(at + 1..at + 1, children.iter().cloned());
            at += 1;
        }
        all
    }
    pub fn find(&self, id: &str) -> Option<El> {
        self.descendants().into_iter().find(|e| &*e.get_id() == id)
    }
    pub fn host(&self) -> Option<Rc<Host>> {
        self.ancestors().last().and_then(|root| root.0.host.borrow().upgrade())
    }

    pub fn set_children(&self, children: impl IntoIterator<Item = El>) {
        let new: Rc<[El]> = children.into_iter().collect();
        self.invalidate_paint();
        let old = self.0.children.replace(new.clone());
        for gone in old.iter().filter(|e| !new.contains(e)) {
            self.let_go(gone);
        }
        for child in new.iter() {
            // It may still be in another element, which must not go on drawing it.
            if let Some(before) = child.parent().filter(|p| p != self) {
                before.remove(child);
            }
            *child.0.parent.borrow_mut() = Rc::downgrade(&self.0);
        }
        self.invalidate_layout();
    }
    fn let_go(&self, child: &El) {
        if let Some(host) = self.host() {
            host.left(child);
        }
        *child.0.parent.borrow_mut() = Weak::new();
    }
    pub fn add(&self, child: El) {
        let all: Vec<_> = self.children().iter().cloned().chain([child]).collect();
        self.set_children(all);
    }
    pub fn insert(&self, at: usize, child: El) {
        let mut all: Vec<_> = self.children().to_vec();
        all.insert(at.min(all.len()), child);
        self.set_children(all);
    }
    pub fn remove(&self, child: &El) {
        let all: Vec<_> = self.children().iter().filter(|e| *e != child).cloned().collect();
        self.set_children(all);
    }

    fn no_effect(&self) {}

    /// Its size, or that of something in it, may have changed.
    pub fn invalidate_layout(&self) {
        for e in self.ancestors() {
            e.0.measured_for.set(None);
            e.0.needs_arrange.set(true);
        }
        if let Some(host) = self.host() {
            host.ask_layout();
        }
        self.invalidate_paint();
    }
    /// Its place changed but not its size: nothing is measured again.
    pub fn invalidate_place(&self) {
        for e in self.ancestors() {
            e.0.needs_arrange.set(true);
        }
        if let Some(host) = self.host() {
            host.ask_layout();
        }
    }
    /// It looks different.
    pub fn invalidate_paint(&self) {
        let Some(host) = self.host() else { return };
        if self.is_shown() {
            host.ask_paint(self.bounds_in_window());
        }
    }
    /// Only this part of it, in its own units, looks different. For something as large as a screen.
    pub fn invalidate_part(&self, part: Rect) {
        let Some(host) = self.host() else { return };
        if self.is_shown() {
            host.ask_paint(self.to_window().bounds(part));
        }
    }

    /// The size it wants in this much room, with its margin.
    pub fn measure(&self, room: Size) -> Size {
        let n = &self.0;
        if n.visibility.get() == Visibility::Collapsed {
            n.measured_for.set(Some(room));
            n.desired.set(Size::default());
            return Size::default();
        }
        if n.measured_for.get() == Some(room) {
            return n.desired.get();
        }
        let m = n.margin.get();
        let (min, max) = self.limits();
        let inner = Size::new((room.w - m.width()).max(0.0), (room.h - m.height()).max(0.0)).min(max).max(min);
        let natural = n.widget.measure(self, inner).max(min).min(max);
        n.natural.set(natural);
        let desired = Size::new((natural.w + m.width()).max(0.0), (natural.h + m.height()).max(0.0)).min(room);
        n.desired.set(desired);
        n.measured_for.set(Some(room));
        n.needs_arrange.set(true);
        desired
    }
    fn limits(&self) -> (Size, Size) {
        let n = &self.0;
        let (min, max) = (n.min.get(), n.max.get());
        let axis = |own: Option<f64>, min: f64, max: f64| match own {
            // A least size wins over a fixed one, and that over a largest one, as in WPF.
            Some(v) => (v.min(max).max(min), v.min(max).max(min)),
            None => (min, max.max(min)),
        };
        let (w, h) = (axis(n.width.get(), min.w, max.w), axis(n.height.get(), min.h, max.h));
        (Size::new(w.0, h.0), Size::new(w.1, h.1))
    }
    pub fn desired(&self) -> Size {
        self.0.desired.get()
    }

    /// Puts it in this place, which includes its margin, in its parent's units.
    pub fn arrange(&self, place: Rect) {
        let n = &self.0;
        if n.visibility.get() == Visibility::Collapsed {
            n.needs_arrange.set(false);
            return;
        }
        let m = n.margin.get();
        let room = Size::new((place.w - m.width()).max(0.0), (place.h - m.height()).max(0.0));
        let natural = n.natural.get();
        let (min, max) = self.limits();
        // Room is only taken when it stretches; what does not fit keeps its size and sticks out.
        let size = Size::new(
            if n.across.get() == Place::Stretch { room.w.max(natural.w) } else { natural.w },
            if n.down.get() == Place::Stretch { room.h.max(natural.h) } else { natural.h },
        )
        .min(max)
        .max(min);
        let along = |p: Place, room: f64, size: f64| match p {
            Place::Start => 0.0,
            Place::End => room - size,
            Place::Center => (room - size) / 2.0,
            // One that cannot stretch all the way stands in the middle; one that is too large starts at the start.
            Place::Stretch => ((room - size) / 2.0).max(0.0),
        };
        let at = pt(place.x + m.left + along(n.across.get(), room.w, size.w), place.y + m.top + along(n.down.get(), room.h, size.h));
        let new = Rect::at(at, size);
        let old = n.rect.get();
        if old != new {
            self.invalidate_paint();
            n.rect.set(new);
            self.invalidate_paint();
        }
        if n.needs_arrange.replace(false) || old.size() != size {
            n.widget.arrange(self, size);
        }
    }

    /// Where it is in its parent, before its transform.
    pub fn rect(&self) -> Rect {
        self.0.rect.get()
    }
    pub fn size(&self) -> Size {
        self.0.rect.get().size()
    }
    /// From its own units to its parent's.
    fn to_parent(&self) -> Matrix {
        let (r, m) = (self.0.rect.get(), self.0.transform.get());
        let place = Matrix::shift(r.x, r.y);
        if m == Matrix::IDENTITY {
            return place;
        }
        let o = self.0.origin.get();
        let o = pt(o.x * r.w, o.y * r.h);
        Matrix::shift(-o.x, -o.y).then(m).then(Matrix::shift(o.x, o.y)).then(place)
    }
    /// From its own units to those of the window.
    pub fn to_window(&self) -> Matrix {
        self.ancestors().fold(Matrix::IDENTITY, |m, e| m.then(e.to_parent()))
    }
    /// From its own units to another element's in the same window.
    pub fn to(&self, other: &El) -> Option<Matrix> {
        Some(self.to_window().then(other.to_window().inverse()?))
    }
    /// All it may draw on, with what is in it, in the window's units.
    pub(crate) fn bounds_in_window(&self) -> Rect {
        let mut bounds = self.drawn();
        for e in self.ancestors() {
            // What is cut off does not need drawing again.
            if e != *self && e.0.clips.get() {
                bounds = bounds.intersect(Rect::at(Point::default(), e.size()));
            }
            bounds = e.to_parent().bounds(bounds);
        }
        bounds
    }
    /// In its own units.
    fn drawn(&self) -> Rect {
        let n = &self.0;
        let own = Rect::at(Point::default(), self.size());
        let own = own.grow(n.bleed.get() + n.blur.get());
        if n.clips.get() {
            return own;
        }
        let children = n.children.borrow().clone();
        children
            .iter()
            .filter(|c| c.0.visibility.get() == Visibility::Visible)
            .fold(own, |all, c| all.union(c.to_parent().bounds(c.drawn())))
    }

    fn in_order(&self) -> Vec<El> {
        let mut children = self.children().to_vec();
        if children.iter().any(|c| c.0.z.get() != 0) {
            children.sort_by_key(|c| c.0.z.get());
        }
        children
    }

    pub(crate) fn paint(&self, canvas: &mut Canvas) {
        let n = &self.0;
        let opacity = n.opacity.get();
        if n.visibility.get() != Visibility::Visible || opacity <= 0.0 {
            return;
        }
        canvas.with_transform(self.to_parent(), |canvas| {
            if !canvas.is_dirty(self.drawn()) {
                return;
            }
            canvas.with_opacity(opacity, |canvas| {
                let radius = n.blur.get();
                if radius < 0.2 {
                    self.paint_inside(canvas);
                } else {
                    let area = Rect::at(Point::default(), self.size()).grow(n.bleed.get() + radius);
                    canvas.blurred(area, radius, |canvas| self.paint_inside(canvas));
                }
            });
        });
    }
    fn paint_inside(&self, canvas: &mut Canvas) {
        let n = &self.0;
        let all = |canvas: &mut Canvas| {
            n.widget.paint(self, canvas);
            for child in self.in_order() {
                child.paint(canvas);
            }
            n.widget.paint_over(self, canvas);
        };
        let all = |canvas: &mut Canvas| {
            if n.clips.get() { canvas.with_clip(Rect::at(Point::default(), self.size()), all) } else { all(canvas) }
        };
        match self.get_cut() {
            Some(cut) => canvas.with_shape(&cut, all),
            None => all(canvas),
        }
    }

    /// The front-most element at this place, which is in its parent's units.
    pub(crate) fn element_at(&self, at: Point) -> Option<El> {
        let n = &self.0;
        if n.visibility.get() != Visibility::Visible || n.hit.get() == HitTest::Nothing {
            return None;
        }
        let at = self.to_parent().inverse()?.apply(at);
        if n.clips.get() && !Rect::at(Point::default(), self.size()).contains(at) || self.get_cut().is_some_and(|c| !c.contains(at)) {
            return None;
        }
        self.in_order().iter().rev().find_map(|c| c.element_at(at)).or_else(|| n.widget.hits(self, at).then(|| self.clone()))
    }

    /// Tells it, and then its parents until one has dealt with it.
    pub(crate) fn send(&self, event: &Event) -> bool {
        self.send_until(None, event)
    }
    /// The same, but what `last` is in does not hear of it: letting go of a pressed button is the button's own affair.
    pub(crate) fn send_until(&self, last: Option<&El>, event: &Event) -> bool {
        let mut way: Vec<El> = self.ancestors().collect();
        if let Some(at) = last.and_then(|last| way.iter().position(|e| e == last)) {
            way.truncate(at + 1);
        }
        let is_taken = |e: &El| {
            let first = e.0.first.borrow().clone();
            first.iter().any(|l| l(e, event))
        };
        way.iter().rev().any(is_taken) || way.iter().any(|e| e.tell(event))
    }
    /// Tells only it.
    pub(crate) fn tell(&self, event: &Event) -> bool {
        if self.0.widget.event(self, event) {
            return true;
        }
        // Out of the cell first: a listener may add or drop listeners.
        let listeners = self.0.listeners.borrow().clone();
        listeners.iter().any(|l| l(self, event))
    }

    /// Takes the keyboard, if the window has it or gets it.
    pub fn focus(&self) {
        if let Some(host) = self.host() {
            host.set_focus(Some(self));
        }
    }
    /// Every mouse event comes here until the button is let go or this is given back.
    pub fn capture(&self) {
        if let Some(host) = self.host() {
            host.set_capture(Some(self));
        }
    }
    /// A press on it that is under way will not count when it is let go.
    pub fn cancel_press(&self) {
        if let Some(host) = self.host() {
            host.cancel_press(self);
        }
    }
    /// It or something in it has the keyboard.
    pub fn has_focus_inside(&self) -> bool {
        self.host().and_then(|h| h.focused()).is_some_and(|f| f.ancestors().any(|e| e == *self))
    }
    pub fn release_capture(&self) {
        if let Some(host) = self.host().filter(|h| h.has_capture(self)) {
            host.set_capture(None);
        }
    }
    /// Moves whatever scrolls around it so that it can be seen.
    pub fn scroll_into_view(&self) {
        let whole = Rect::at(Point::default(), self.size());
        for e in self.ancestors().skip(1) {
            if let (Some(scroll), Some(m)) = (e.widget::<crate::Scroll>(), self.to(&e)) {
                scroll.show(&e, m.bounds(whole));
            }
        }
    }
}

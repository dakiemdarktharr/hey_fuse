//! The ideas window. An ordinary window, not one of the see-through surfaces: the browser in it cannot be drawn on one of those, and the
//! user's own windows may lie over it. The sites are opened as the user would open them; Fuse reads nothing from them, and only the
//! picture the user picks leaves this PC, to Claude.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use fuse_contracts::*;
use fuse_ui::{Clipboard, Event, Image, Key, Mods, Ordinary, Point, Rect, Size, later, mods, pt};

use super::view::{Asks, IdeasView, SITES};
use crate::away::Home;
use crate::drawing::pixels::Pixels;
use crate::panels::pasting::is_picture;
use crate::panels::words;
use crate::placement::MonitorArea;
use crate::web::{Allowed, Browser, OpenElsewhere, Web};
use crate::windows;
use crate::windows::dialogs::{Pick, pick};

const LEAST: Size = Size::new(640.0, 400.0);

/// What it asks of the program. All of it is called on the UI thread.
pub struct Outside {
    /// The monitors as they are now.
    pub monitors: Box<dyn Fn() -> Rc<[MonitorArea]>>,
    /// Opens a page in the user's own browser, for when this one cannot start.
    pub open_elsewhere: OpenElsewhere,
    pub told: Box<dyn Fn(IdeasEvent)>,
    /// For the log.
    pub noted: Box<dyn Fn(String)>,
}

/// The window from any thread.
pub struct Ideas {
    home: Home<Desk>,
    bounds: Arc<Mutex<Option<PixelRect>>>,
}

impl Ideas {
    /// Called on the UI thread. `folder` is where the browser keeps cookies and its cache.
    pub fn new(folder: PathBuf, outside: Outside) -> Self {
        let bounds: Arc<Mutex<Option<PixelRect>>> = Arc::default();
        Self { home: Home::of(Desk::new(folder, outside, bounds.clone())), bounds }
    }
}

impl IdeasWindow for Ideas {
    fn open(&self, near: PixelPoint) {
        self.home.ask(move |desk| desk.open(near));
    }
    fn add_layout(&self, idea: LayoutIdea) {
        self.home.ask(move |desk| desk.with(|o| o.view.add(idea)));
    }
    fn search(&self, query: &str) {
        let query = query.to_owned();
        self.home.ask(move |desk| {
            desk.pages.forget();
            desk.with(|o| o.view.search(&query));
        });
    }
    fn end_layouts(&self, problem: Option<&str>) {
        let problem = problem.map(str::to_owned);
        self.home.ask(move |desk| desk.with(|o| o.view.end_layouts(problem.as_deref())));
    }
    fn close(&self) {
        self.home.ask(|desk| desk.shut());
    }
    fn pick(&self, region: PixelRect) {
        self.home.ask(move |desk| desk.pick(region));
    }
    fn bounds(&self) -> Option<PixelRect> {
        *self.bounds.lock().unwrap()
    }
}

/// While the window is open.
pub(super) struct Opened {
    pub window: Rc<Ordinary>,
    pub view: Rc<IdeasView>,
    web: Rc<Web>,
    is_starting: Cell<bool>,
}

/// Which page the tab of each of [`SITES`] opens: the one the user left there, or else the site's own search.
#[derive(Default)]
pub(super) struct SitePages {
    last: RefCell<HashMap<usize, String>>,
    /// The site shown last.
    current: Cell<Option<usize>>,
}

impl SitePages {
    /// `shown`: what the browser shows now, which belongs to the site before.
    pub fn open(&self, site: usize, shown: Option<String>) {
        if let (Some(before), Some(page)) = (self.current.replace(Some(site)), shown)
            && page.starts_with("https:")
        {
            self.last.borrow_mut().insert(before, page);
        }
    }
    /// The site in front, and what it is to show.
    pub fn address(&self, query: &str) -> Option<(usize, String)> {
        let site = self.current.get()?;
        let last = self.last.borrow().get(&site).cloned();
        Some((site, last.unwrap_or_else(|| SITES[site].address(query))))
    }
    /// The browser is gone.
    fn leave(&self) {
        self.current.set(None);
    }
    /// Something else is looked for, also in the tab in front.
    pub fn forget(&self) {
        self.last.borrow_mut().clear();
        self.leave();
    }
}

/// The window on its own thread.
pub(super) struct Desk {
    folder: PathBuf,
    outside: Outside,
    bounds: Arc<Mutex<Option<PixelRect>>>,
    pages: SitePages,
    /// The browser did not start, and is not tried again.
    is_broken: Cell<bool>,
    open: RefCell<Option<Rc<Opened>>>,
    #[cfg(test)]
    pub is_off_screen: Cell<bool>,
}

impl Desk {
    pub fn new(folder: PathBuf, outside: Outside, bounds: Arc<Mutex<Option<PixelRect>>>) -> Rc<Self> {
        Rc::new(Self {
            folder,
            outside,
            bounds,
            pages: SitePages::default(),
            is_broken: Cell::default(),
            open: RefCell::default(),
            #[cfg(test)]
            is_off_screen: Cell::default(),
        })
    }

    pub fn opened(&self) -> Option<Rc<Opened>> {
        self.open.borrow().clone()
    }
    fn with(&self, act: impl FnOnce(&Opened)) {
        if let Some(opened) = self.opened() {
            act(&opened);
        }
    }
    fn is_open(&self, opened: &Rc<Opened>) -> bool {
        self.open.borrow().as_ref().is_some_and(|now| Rc::ptr_eq(now, opened))
    }

    pub fn open(self: &Rc<Self>, near: PixelPoint) {
        match self.opened() {
            Some(opened) => opened.view.clear(),
            None => {
                if let Err(why) = self.create(near) {
                    (self.outside.noted)(format!("The ideas window did not open: {why}"));
                    (self.outside.told)(IdeasEvent::Dismissed);
                    return;
                }
            }
        }
        self.with(|opened| opened.window.bring_forward());
    }

    fn create(self: &Rc<Self>, near: PixelPoint) -> Outcome<()> {
        let act = |act: fn(&Rc<Self>)| {
            let me = Rc::downgrade(self);
            move || {
                if let Some(me) = me.upgrade() {
                    act(&me);
                }
            }
        };
        let web = Web::new();
        let me = Rc::downgrade(self);
        let asks = Asks {
            close: Box::new(act(Self::dismiss)),
            used: Rc::new(act(Self::use_it)),
            // After the click: a dialog has a message loop of its own.
            picture_wanted: Box::new(act(|me| {
                let me = me.clone();
                later(move || me.take_colours());
            })),
            site_wanted: Box::new(move |site| {
                if let Some(me) = me.upgrade() {
                    me.show_site(site);
                }
            }),
            drag: Box::new(act(|me| me.with(|o| o.window.drag()))),
        };
        let view = IdeasView::new(web.el.clone(), asks);
        let me = Rc::downgrade(self);
        let root = view.el.clone().on_first(move |_, event| {
            let (Event::KeyDown { key, mods, .. }, Some(me)) = (event, me.upgrade()) else { return false };
            me.pressed(*key, *mods)
        });
        let monitors = (self.outside.monitors)();
        #[cfg(test)]
        let window = if self.is_off_screen.get() {
            windows::large_off_screen(&monitors, near, root)
        } else {
            windows::large(&monitors, near, "Fuse", LEAST, root)?
        };
        #[cfg(not(test))]
        let window = windows::large(&monitors, near, "Fuse", LEAST, root)?;

        let opened = Rc::new(Opened { window, view, web, is_starting: Cell::default() });
        let (me, this) = (Rc::downgrade(self), Rc::downgrade(&opened));
        opened.window.on_closed(move || {
            // From the taskbar or with Alt+F4: nothing was chosen.
            if let (Some(me), Some(this)) = (me.upgrade(), this.upgrade())
                && me.is_open(&this)
            {
                me.forget();
                (me.outside.told)(IdeasEvent::Dismissed);
            }
        });
        let (bounds, this) = (self.bounds.clone(), Rc::downgrade(&opened));
        let measure = move || {
            if let Some(this) = this.upgrade() {
                *bounds.lock().unwrap() = this.window.bounds();
                this.web.moved();
            }
        };
        opened.window.on_moved(measure.clone());
        *self.open.borrow_mut() = Some(opened.clone());
        opened.window.show();
        measure();
        Ok(())
    }

    // ---- Keys

    fn pressed(self: &Rc<Self>, key: Key, mods: Mods) -> bool {
        // After the key: the window that is told of it is still in the middle of doing so.
        let me = self.clone();
        if key == Key::ESCAPE {
            later(move || me.dismiss());
            return true;
        }
        // Pasted words stay with the box they are pasted in.
        if key == Key::char('V')
            && mods == (Mods { ctrl: true, shift: false, alt: false })
            && let Some(png) = self.pasted().and_then(|p| p.encode_png().ok())
        {
            later(move || me.choose(Reference::Picture { png: png.into(), is_theirs: true }));
            return true;
        }
        false
    }

    /// The first picture among files copied in Explorer, or else a copied picture.
    fn pasted(&self) -> Option<Image> {
        let failed = |why: &dyn std::fmt::Display| (self.outside.noted)(format!("A pasted picture could not be read: {why}"));
        let clipboard = Clipboard::open().inspect_err(|e| failed(e)).ok()?;
        let Some(file) = clipboard.files().and_then(|files| files.into_iter().find(|f| is_picture(f))) else { return clipboard.picture() };
        drop(clipboard);
        read(&file).inspect_err(|e| failed(e)).ok()
    }

    /// The colours of the picture just copied, or else of a file the user picks. Only the colours are kept.
    fn take_colours(self: &Rc<Self>) {
        let Some(opened) = self.opened() else { return };
        let picture = match self.pasted() {
            Some(copied) => Ok(Some(copied)),
            None => {
                let what = Pick::File { kind: words::get("LookPictureFiles"), patterns: "*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp" };
                pick(opened.window.hwnd(), None, what).and_then(|file| file.map(|file| read(&file)).transpose())
            }
        };
        // Closed while the user was choosing.
        if !self.is_open(&opened) {
            return;
        }
        match picture {
            Ok(Some(picture)) => {
                if !opened.view.look.take_colours(&picture) {
                    opened.view.say(words::get("LookPictureBad"));
                }
            }
            Ok(None) => {}
            Err(e) => {
                // Not the message, which may name the file.
                (self.outside.noted)(format!("The colours of a picture could not be read: {:?}", e.code()));
                opened.view.say(words::get("LookPictureBad"));
            }
        }
    }

    // ---- The sites

    fn show_site(self: &Rc<Self>, site: usize) {
        let Some(opened) = self.opened() else { return };
        let browser = opened.web.browser();
        self.pages.open(site, browser.as_ref().and_then(|b| b.address()));
        opened.web.settle();
        if let Some(browser) = browser {
            self.go(&opened, &browser);
        } else if self.is_broken.get() {
            self.show_elsewhere(&opened);
        } else if !opened.is_starting.replace(true) {
            // Whatever site is in front when it has started is shown.
            let (me, this, pressed) = (self.clone(), opened.clone(), Rc::downgrade(self));
            let rules = move |browser: &Rc<Browser>| {
                only_the_web(browser)?;
                browser.on_shortcut(move |key| pressed.upgrade().is_some_and(|me| me.pressed(key, mods())))
            };
            opened.web.start(&opened.window, &self.folder, rules, move |started| {
                if !me.is_open(&this) {
                    return;
                }
                match started {
                    Ok(browser) => me.go(&this, &browser),
                    Err(e) => me.give_up(&this, &e),
                }
            });
        }
    }
    fn go(&self, opened: &Opened, browser: &Browser) {
        if let Some((_, address)) = self.pages.address(&opened.view.query())
            && let Err(e) = browser.go_to(&address)
        {
            self.give_up(opened, &e);
        }
    }
    fn give_up(&self, opened: &Opened, why: &::windows::core::Error) {
        self.is_broken.set(true);
        (self.outside.noted)(format!("The browser of the ideas window did not start: {why}"));
        self.show_elsewhere(opened);
    }
    fn show_elsewhere(&self, opened: &Opened) {
        if let Some((site, address)) = self.pages.address(&opened.view.query()) {
            if let Err(why) = (self.outside.open_elsewhere)(&address) {
                (self.outside.noted)(format!("The site did not open in the browser either: {why}"));
            }
            opened.view.say(&words::fill("IdeasNoBrowser", &[&SITES[site].name]));
        }
    }

    // ---- Choosing

    fn use_it(self: &Rc<Self>) {
        let Some(opened) = self.opened() else { return };
        if opened.view.tab() > 0 {
            self.page(&opened, |me, page| me.choose(Reference::Picture { png: page.into(), is_theirs: false }));
        } else if let Some(layout) = opened.view.chosen() {
            self.choose(Reference::Layout(layout));
        }
    }

    /// What the page shows, or a word to the user when there is no picture of it.
    fn page(self: &Rc<Self>, opened: &Rc<Opened>, then: impl FnOnce(&Rc<Self>, Vec<u8>) + 'static) {
        let (me, this) = (self.clone(), opened.clone());
        let done = move |page: ::windows::core::Result<Vec<u8>>| {
            if !me.is_open(&this) {
                return;
            }
            match page {
                // After the browser's own call: it may be closed now.
                Ok(page) => later(move || then(&me, page)),
                Err(e) => me.no_picture(&this, &e.to_string()),
            }
        };
        match opened.web.browser() {
            Some(browser) => browser.picture(done),
            None => self.no_picture(opened, "The browser is not running."),
        }
    }
    fn no_picture(&self, opened: &Opened, why: &str) {
        (self.outside.noted)(format!("No picture of the page: {why}"));
        let site = self.pages.current.get().map_or("", |s| SITES[s].name);
        opened.view.say(&words::fill("IdeasNoPicture", &[&site]));
    }

    /// A loop on a layout chooses that layout; a loop on a site's page takes that part of it.
    pub fn pick(self: &Rc<Self>, region: PixelRect) {
        let Some(opened) = self.opened() else { return };
        let on_screen = |el: &fuse_ui::El| {
            let r = el.to_window().bounds(Rect::at(Point::default(), el.size()));
            let (a, b) = (opened.window.to_screen(r.origin()), opened.window.to_screen(pt(r.right(), r.bottom())));
            PixelRect::new(a.x, a.y, b.x - a.x, b.y - a.y)
        };
        if opened.view.tab() == 0 {
            let cards = opened.view.cards();
            if let Some(card) = cards.iter().find(|c| c.el.is_shown() && on_screen(&c.el).contains(region.center())) {
                self.choose(Reference::Layout(card.idea().clone()));
            }
            return;
        }
        let shown = on_screen(&opened.web.el);
        self.page(&opened, move |me, page| {
            if let Some(part) = part(&page, shown, region) {
                me.choose(Reference::Picture { png: part.into(), is_theirs: false });
            }
        });
    }

    fn choose(&self, like: Reference) {
        let Some(opened) = self.opened() else { return };
        let wishes = opened.view.look.wishes();
        self.shut();
        (self.outside.told)(IdeasEvent::Chosen(PageDirection { like, wishes }));
    }
    fn dismiss(self: &Rc<Self>) {
        if self.opened().is_some() {
            self.shut();
            (self.outside.told)(IdeasEvent::Dismissed);
        }
    }
    fn shut(&self) {
        if let Some(opened) = self.opened() {
            self.forget();
            opened.window.close();
        }
    }
    fn forget(&self) {
        let opened = self.open.borrow_mut().take();
        self.pages.leave();
        if let Some(opened) = opened {
            opened.web.close();
        }
        *self.bounds.lock().unwrap() = None;
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.shut();
    }
}

fn read(file: &Path) -> ::windows::core::Result<Image> {
    Image::decode(&std::fs::read(file)?, None)
}

/// One window and no side doors: links stay here, nothing is downloaded, and no page gets the camera, the place or other apps.
pub(super) fn only_the_web(browser: &Rc<Browser>) -> ::windows::core::Result<()> {
    browser.allow(Allowed { menus: true, zoom: true, ..Default::default() })?;
    let here = Rc::downgrade(browser);
    browser.no_new_windows(move |address| {
        if let Some(browser) = here.upgrade().filter(|_| is_web(address)) {
            // An address that cannot be opened leaves the page as it is.
            let _ = browser.go_to(address);
        }
    })?;
    browser.only_open(|address| is_web(address) || address == "about:blank")?;
    browser.no_downloads()?;
    browser.no_permissions()?;
    browser.no_other_apps()
}

pub(super) fn is_web(address: &str) -> bool {
    let rest = |start: &str| address.get(..start.len()).filter(|a| a.eq_ignore_ascii_case(start)).map(|_| &address[start.len()..]);
    rest("https://").or_else(|| rest("http://")).is_some_and(|host| !host.is_empty() && !host.starts_with(['/', '?', '#']))
}

/// The part of a page under a loop. `shown`: where the whole picture is on the screen. None when they do not meet, or barely.
pub(super) fn part(page: &[u8], shown: PixelRect, region: PixelRect) -> Option<Vec<u8>> {
    let wanted = shown.intersect(region).filter(|w| w.width >= 8 && w.height >= 8)?;
    let image = Image::decode(page, None).ok()?;
    let (width, height) = (image.width() as i32, image.height() as i32);
    let (x, y) = (width as f64 / shown.width as f64, height as f64 / shown.height as f64);
    let at = |v: i32, by: f64| (v as f64 * by) as i32;
    let (left, top) = (at(wanted.x - shown.x, x), at(wanted.y - shown.y, y));
    let area = PixelRect::new(left, top, at(wanted.width, x).min(width - left).max(1), at(wanted.height, y).min(height - top).max(1));
    Pixels::of(&image).cut(area).to_image().encode_png().ok()
}

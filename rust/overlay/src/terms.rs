//! The terminology window: every UI, UX and motion term with its name, one line on what it is, and a clip of it in action that plays
//! round and round. One page of Fuse's own, drawn by code, so nothing is downloaded and it works without the internet.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use fuse_contracts::{Outcome, PixelPoint};
use fuse_ui::{Color, Edges, El, Ordinary, Size, card, edges, later};

use crate::panels::words;
use crate::placement::MonitorArea;
use crate::web::{Allowed, Browser, OpenElsewhere, Web, percent_encoded};
use crate::windows;

const LEAST: Size = Size::new(420.0, 360.0);

macro_rules! page {
    ($file:literal) => {
        include_str!(concat!("../../../src/Fuse.Overlay/Terms/page/", $file))
    };
}
const TERMS: &str = page!("terms.js");
const CLIPS: [&str; 3] = [page!("clips-a.js"), page!("clips-b.js"), page!("clips-c.js")];

/// The whole page in one piece: its scripts are put in where the page asks for them.
fn page() -> String {
    let [a, b, c] = CLIPS;
    page!("index.html").replace("/*SCRIPTS*/", &[TERMS, page!("kit.js"), a, b, c, page!("page.js")].join("\n"))
}

/// What it asks of the program. All of it is called on the UI thread.
pub struct Outside {
    /// Opens the page in the user's own browser, for when this one cannot start.
    pub open_elsewhere: OpenElsewhere,
    /// A sentence for the user.
    pub failed: Box<dyn Fn(&str)>,
    /// For the log.
    pub noted: Box<dyn Fn(String)>,
}

pub struct TermsWindow {
    /// The browser's, shared with the ideas window so both use one browser.
    folder: PathBuf,
    outside: Outside,
    open: RefCell<Option<Rc<Opened>>>,
    /// The check with a real browser stays out of the user's sight.
    #[cfg(test)]
    is_hidden: std::cell::Cell<bool>,
}

struct Opened {
    window: Rc<Ordinary>,
    web: Rc<Web>,
}

impl TermsWindow {
    pub fn new(folder: PathBuf, outside: Outside) -> Rc<Self> {
        Rc::new(Self {
            folder,
            outside,
            open: RefCell::default(),
            #[cfg(test)]
            is_hidden: Default::default(),
        })
    }

    fn opened(&self) -> Option<Rc<Opened>> {
        self.open.borrow().clone()
    }
    fn is_open(&self, opened: &Rc<Opened>) -> bool {
        self.open.borrow().as_ref().is_some_and(|now| Rc::ptr_eq(now, opened))
    }

    /// Opens it on the monitor the point is on, or brings it back where it was.
    pub fn open(self: &Rc<Self>, monitors: &[MonitorArea], near: PixelPoint) {
        match self.opened() {
            Some(opened) if opened.window.is_minimized() => opened.window.restore(),
            Some(_) => {}
            None => {
                if let Err(why) = self.create(monitors, near) {
                    (self.outside.noted)(format!("The terminology window did not open: {why}"));
                    self.open_elsewhere();
                    return;
                }
            }
        }
        #[cfg(test)]
        if self.is_hidden.get() {
            return;
        }
        if let Some(opened) = self.opened() {
            opened.window.bring_forward();
        }
    }

    fn create(self: &Rc<Self>, monitors: &[MonitorArea], near: PixelPoint) -> Outcome<()> {
        let web = Web::new();
        // The browser covers the window; without this rim there is no edge left to pull.
        let root: El = card(Some(Color::BLACK.into()), None, 0.0, Edges::default(), web.el.clone().margin(edges(4.0, 4.0, 4.0, 4.0)));
        let window = windows::large(monitors, near, words::get("TermsTitle"), LEAST, root)?;
        let opened = Rc::new(Opened { window, web });
        let (me, this) = (Rc::downgrade(self), Rc::downgrade(&opened));
        opened.window.on_closed(move || {
            if let (Some(me), Some(this)) = (me.upgrade(), this.upgrade())
                && me.is_open(&this)
            {
                me.forget();
            }
        });
        let web = Rc::downgrade(&opened.web);
        opened.window.on_moved(move || {
            if let Some(web) = web.upgrade() {
                web.moved();
            }
        });
        *self.open.borrow_mut() = Some(opened.clone());
        #[cfg(test)]
        let is_shown = !self.is_hidden.get();
        #[cfg(not(test))]
        let is_shown = true;
        if is_shown {
            opened.window.show();
        } else {
            opened.window.host().lay_out();
        }

        let me = Rc::downgrade(self);
        let leave = move || {
            let me = me.clone();
            // After the browser's own call: it is closed then.
            later(move || {
                if let Some(me) = me.upgrade() {
                    me.shut();
                }
            });
        };
        let (me, this) = (self.clone(), opened.clone());
        opened.web.start(
            &opened.window,
            &self.folder,
            move |browser| only_this_page(browser, leave),
            move |started| {
                if !me.is_open(&this) {
                    return;
                }
                match started.and_then(|browser| browser.show_page(&page())) {
                    Ok(()) => this.web.focus(),
                    Err(e) => {
                        (me.outside.noted)(format!("The browser of the terminology window did not start: {e}"));
                        me.shut();
                        me.open_elsewhere();
                    }
                }
            },
        );
        Ok(())
    }

    fn open_elsewhere(&self) {
        let written = || -> std::io::Result<PathBuf> {
            std::fs::create_dir_all(&self.folder)?;
            let file = self.folder.join("terminology.html");
            std::fs::write(&file, format!("\u{FEFF}{}", page()))?;
            Ok(file)
        };
        let failed = match written() {
            Ok(file) => (self.outside.open_elsewhere)(&file_address(&file.to_string_lossy())).err().map(|e| e.to_string()),
            Err(e) => Some(e.to_string()),
        };
        if let Some(why) = failed {
            (self.outside.noted)(format!("The terminology page did not open in the browser either: {why}"));
            (self.outside.failed)(words::get("TermsFailed"));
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
        if let Some(opened) = opened {
            opened.web.close();
        }
    }
}

impl Drop for TermsWindow {
    fn drop(&mut self) {
        self.shut();
    }
}

fn file_address(file: &str) -> String {
    let parts: Vec<_> = file.split(['\\', '/']).enumerate().map(|(i, p)| if i == 0 { p.into() } else { percent_encoded(p) }).collect();
    format!("file:///{}", parts.join("/"))
}

/// Only Fuse's own page is ever shown here.
fn only_this_page(browser: &Rc<Browser>, leave: impl Fn() + 'static) -> ::windows::core::Result<()> {
    // The page's top bar moves the window.
    browser.allow(Allowed { menus: false, zoom: true, autofill: true, messages: true, title_bar: true })?;
    browser.only_open(|address| address.starts_with("data:text/html") || address == "about:blank")?;
    browser.no_new_windows(|_| {})?;
    browser.no_downloads()?;
    browser.no_permissions()?;
    browser.on_message(move |message| {
        if message == "close" {
            leave();
        }
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::web::pump;
    use fuse_contracts::PixelRect;

    /// The text between the quotes, and what follows them.
    fn quoted(text: &str) -> Option<(&str, &str)> {
        let quote = text.chars().next().filter(|c| "'\"".contains(*c))?;
        // The meaning is last, and may have the other quote or an escaped one in it.
        let end = text[1..].find(&format!("{quote}, ")).or_else(|| text[1..].find(&format!("{quote}]")))?;
        Some((&text[1..=end], &text[end + 2..]))
    }

    #[test]
    fn every_one_of_the_hundred_terms_has_a_name_a_meaning_and_a_clip() {
        let mut names = vec![];
        for (i, line) in
            TERMS.lines().filter_map(|l| l.trim_start().strip_prefix('[')).filter(|l| l.starts_with(char::is_numeric)).enumerate()
        {
            let (number, rest) = line.split_once(", ").unwrap();
            assert_eq!(number.parse(), Ok(i + 1));
            let (_, rest) = quoted(rest).unwrap();
            let (name, rest) = quoted(rest.trim_start_matches(", ")).unwrap();
            let (meaning, _) = quoted(rest.trim_start_matches(", ")).unwrap();
            assert!((10..=140).contains(&meaning.chars().count()), "{name}: {meaning}");
            names.push(name);
        }
        assert_eq!(names.len(), 100);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 100);

        let mut clips = vec![];
        for start in ["clip(", "curve(", "hung(", "overThing("] {
            for (at, _) in CLIPS
                .iter()
                .flat_map(|file| file.match_indices(start).map(move |(at, _)| (&file[at + start.len()..], file[..at].chars().next_back())))
                .filter(|(_, before)| !before.is_some_and(|c| c.is_alphanumeric() || c == '_'))
            {
                clips.extend(at.split_once(',').and_then(|(number, _)| number.parse::<u32>().ok()));
            }
        }
        clips.sort();
        assert_eq!(clips, (1..=100).collect::<Vec<_>>());
    }

    #[test]
    fn the_page_is_whole_and_asks_the_internet_for_nothing() {
        let page = page();
        assert!(!page.contains("/*SCRIPTS*/") && page.trim_end().ends_with("</html>"));
        for outside in ["http://", "https://", "@import", "fetch("] {
            assert!(!page.contains(outside), "{outside}");
        }
        for link in ["src", "href"] {
            assert!(page.match_indices(link).all(|(at, _)| !page[at + link.len()..].trim_start().starts_with('=')), "{link}");
        }
        // Nothing in a script may end it early, and WebView2 refuses a page over 2 MB.
        assert_eq!(page.matches("</script").count(), 1);
        assert!((50_000..900_000).contains(&page.len()));
    }

    #[test]
    fn without_a_browser_the_page_opens_in_the_users_own() {
        let folder = std::env::temp_dir().join(format!("fuse terms {}", std::process::id()));
        let (opened, said) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(vec![])));
        let (o, s) = (opened.clone(), said.clone());
        let is_refused = Rc::new(Cell::new(false));
        let refused = is_refused.clone();
        let outside = Outside {
            open_elsewhere: Box::new(move |address| {
                o.borrow_mut().push(address.to_owned());
                if refused.get() { Err(fuse_contracts::Fail::new("no", "")) } else { Ok(()) }
            }),
            failed: Box::new(move |words| s.borrow_mut().push(words.to_owned())),
            noted: Box::new(|_| {}),
        };
        let terms = TermsWindow::new(folder.clone(), outside);
        terms.open_elsewhere();
        let address = opened.borrow()[0].clone();
        assert!(address.starts_with("file:///") && address.ends_with("/terminology.html") && address.contains("fuse%20terms"), "{address}");
        let written = std::fs::read_to_string(folder.join("terminology.html")).unwrap();
        assert_eq!(written.trim_start_matches('\u{FEFF}'), page());
        assert!(said.borrow().is_empty());
        is_refused.set(true);
        terms.open_elsewhere();
        assert_eq!(*said.borrow(), [words::get("TermsFailed")]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// With a real browser in a window that is never shown, so only when asked: FUSE_LIVE_WINDOWS names a folder for its profile and
    /// picture, and FUSE_WEBVIEW2_LOADER the loader.
    #[test]
    fn in_a_real_browser_the_clips_play_the_search_finds_and_esc_closes() {
        let Some(folder) = std::env::var_os("FUSE_LIVE_WINDOWS").map(PathBuf::from) else { return };
        let outside = Outside {
            open_elsewhere: Box::new(|_| panic!("the browser did not start")),
            failed: Box::new(|why| panic!("{why}")),
            noted: Box::new(|why| println!("{why}")),
        };
        let terms = TermsWindow::new(folder.join("browser"), outside);
        terms.is_hidden.set(true);
        let screen = PixelRect::new(0, 0, 1920, 1200);
        terms.open(&[MonitorArea { bounds: screen, work: screen, scale: 1.0 }], PixelPoint::new(200, 200));
        fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(20) {
                pump(Duration::from_millis(20));
                if let Some(it) = ready() {
                    return it;
                }
            }
            panic!("{what} never happened");
        }
        let browser = wait("the start", || terms.opened()?.web.browser());
        let ask = |script: &str| {
            let answer = Rc::new(RefCell::new(None));
            let to = answer.clone();
            browser.run(script, move |a| *to.borrow_mut() = Some(a));
            wait(script, || answer.borrow_mut().take())
        };
        wait("the page", || (ask("document.querySelectorAll('article').length") == "100").then_some(()));
        assert_eq!(browser.is_allowed(), [true, false, false, false]);
        pump(Duration::from_millis(700));
        let drawn = "document.querySelector('.stage').innerHTML";
        let first = ask(drawn);
        pump(Duration::from_millis(400));
        assert_ne!(first, ask(drawn));

        let picture = Rc::new(RefCell::new(None));
        let to = picture.clone();
        browser.picture(move |p| *to.borrow_mut() = Some(p.unwrap()));
        let png = wait("the picture", || picture.borrow_mut().take());
        let image = fuse_ui::Image::decode(&png, None).unwrap();
        assert_eq!((image.width(), image.height()), (1144, 712));
        std::fs::write(folder.join("terms.png"), png).unwrap();

        // Neither another page, nor another window.
        ask("location.href = 'https://example.invalid/'; window.open('https://example.invalid/'); 1");
        pump(Duration::from_millis(300));
        assert_eq!(ask("document.querySelectorAll('article').length"), "100");

        let found = "lookUp('parallax'); [...document.querySelectorAll('article')].filter(a => !a.hidden).map(a => a.querySelector('h2').textContent)[0].split(' ')[0]";
        assert_eq!(ask(found), "\"Parallax\"");
        browser.run("find.value = ''; dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))", |_| {});
        wait("the end", || terms.opened().is_none().then_some(()));
    }
}

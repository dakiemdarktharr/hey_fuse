use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use fuse_contracts::*;
use fuse_ui::*;

use super::view::*;
use super::window::*;
use crate::drawing::page_picture::{render, tests::PAGE};
use crate::drawing::pixels::Pixels;
use crate::panels::words;
use crate::placement::MonitorArea;

pub fn idea(title: &str) -> LayoutIdea {
    LayoutIdea { title: title.into(), why: "Shows the tool at work before it says a word".into(), preview_svg: PAGE.into() }
}

struct Shown {
    view: Rc<IdeasView>,
    web: El,
    host: Rc<Host>,
    wanted: Rc<RefCell<Vec<usize>>>,
    used: Rc<Cell<u32>>,
}

fn view() -> Shown {
    stop_the_clock();
    let web = drawing(Size::default(), |_, _| {});
    let (wanted, used) = (Rc::new(RefCell::new(vec![])), Rc::new(Cell::new(0)));
    let (w, u) = (wanted.clone(), used.clone());
    let view = IdeasView::new(
        web.clone(),
        Asks {
            close: Box::new(|| {}),
            used: Rc::new(move || u.set(u.get() + 1)),
            picture_wanted: Box::new(|| {}),
            site_wanted: Box::new(move |site| w.borrow_mut().push(site)),
            drag: Box::new(|| {}),
        },
    );
    let host = Host::off_screen(view.el.clone(), Size::new(1152.0, 720.0), 1.0);
    host.lay_out();
    Shown { view, web, host, wanted, used }
}

#[test]
fn layouts_arrive_one_by_one_and_one_can_be_used() {
    let Shown { view, web, host, used, .. } = view();
    assert!(!view.use_it.el.is_enabled());
    assert_eq!(view.note(), "Drawing layouts…");
    (1..5).for_each(|i| view.add(idea(&format!("Layout {i}"))));
    view.end_layouts(None);
    host.lay_out();
    assert!(!web.is_shown() && web.size().w > 1000.0, "hidden, and as large as it will be");
    assert!(!view.use_it.el.is_enabled());
    // Two beside each other, and as many rows as they need.
    let places: Vec<_> = view.cards().iter().map(|c| c.el.to_window().apply(Point::default())).collect();
    assert!(places[0].y == places[1].y && places[0].x < places[1].x);
    assert!(places[2].x == places[0].x && places[2].y > places[0].y + 300.0);
    view.cards()[2].el.press();
    assert_eq!(view.chosen().unwrap().title, "Layout 3");
    assert!(view.use_it.el.is_enabled());

    let on_first = places[0] + pt(50.0, 50.0);
    for clicks in [1, 2] {
        host.pointer_down(on_first, Button::Left, clicks, Mods::default());
        host.pointer_up(on_first, Button::Left, Mods::default());
    }
    advance(Duration::ZERO);
    assert_eq!(used.get(), 1);
    view.clear();
    assert!(view.chosen().is_none() && view.cards().is_empty());
}

#[test]
fn a_site_opens_while_the_layouts_are_drawn_and_nobody_is_pulled_away_later() {
    let Shown { view, web, wanted, .. } = view();
    view.search("design tool & more");
    assert_eq!(*wanted.borrow(), [0]);
    assert_eq!(SITES[0].address(&view.query()), "https://dribbble.com/search/design%20tool%20%26%20more");
    assert!(view.use_it.el.is_enabled());
    view.add(idea("One"));
    assert_eq!(view.tab(), 1);
    assert!(web.is_shown());
}

#[test]
fn another_search_opens_its_own_page_also_in_the_tab_in_front() {
    let pages = SitePages::default();
    let open = |site: usize, shown: Option<&str>, query: &str| {
        pages.open(site, shown.map(str::to_owned));
        pages.address(query).unwrap().1
    };
    assert!(open(0, None, "bakery").contains("bakery"));
    // Back in a tab, the user is where they left it.
    let left = "https://example.com/shot/1";
    open(1, Some(left), "bakery");
    assert_eq!(open(0, Some("https://example.com/2"), "bakery"), left);
    pages.forget();
    assert_eq!(open(0, Some(left), "bank"), SITES[0].address("bank"));
    assert_eq!(open(1, None, "bank"), SITES[1].address("bank"));
}

#[test]
fn why_no_layouts_came_is_still_said_after_looking_at_a_site() {
    let Shown { view, host, .. } = view();
    view.search("bakery");
    view.end_layouts(Some("No layouts came."));
    let pick = |tab: &str| host.root().find(tab).unwrap().press();
    pick("IdeasTab2");
    assert_eq!(view.note(), words::get("IdeasHint"));
    pick("IdeasTab0");
    assert_eq!(view.note(), "No layouts came.");
    view.clear();
    assert_eq!(view.note(), words::get("IdeasDrawing"));
}

#[test]
fn a_picture_without_colours_is_not_a_choice_and_a_smooth_blend_has_some() {
    let Shown { view, .. } = view();
    assert!(!view.look.take_colours(&Image::new(64, 64, vec![0; 64 * 64 * 4])));
    assert!(view.look.wishes().is_empty());
    let blend: Vec<u8> = (0..=255).flat_map(|y| (0..=255).flat_map(move |x| [x, y, 0, 255])).collect();
    assert!(view.look.take_colours(&Image::new(256, 256, blend)));
    let wishes = view.look.wishes();
    assert!(wishes.len() == 1 && wishes[0].contains('#'), "{wishes:?}");
}

#[test]
fn colours_and_a_font_can_be_picked_and_what_is_left_alone_is_not_said() {
    let Shown { view, host, .. } = view();
    view.add(idea("One"));
    let click = |id: &str| host.root().find(id).unwrap_or_else(|| panic!("no {id}")).press();
    let wishes = || view.look.wishes();
    assert!(wishes().is_empty());
    click("LookColours2");
    click("FontSlab");
    assert_eq!(wishes().len(), 2);
    assert!(wishes()[0].contains("ground #E3ECF2, words #1B2A41"));
    assert!(wishes()[1].contains("a slab serif"));
    view.look.font.set_text("Archivo Narrow");
    assert_eq!(wishes()[1], "The font I picked: Archivo Narrow.");
    // Clicked again, the colours are Fuse's to choose.
    click("LookColours2");
    assert_eq!(wishes().len(), 1);
    view.look.take_colours(&Image::decode(&render(PAGE).unwrap(), None).unwrap());
    assert!(wishes()[0].contains("#F4F0E6") && wishes()[0].contains("#FF5C00"), "{}", wishes()[0]);
    view.clear();
    assert!(wishes().is_empty());
}

#[test]
fn only_web_pages_open() {
    for (address, opens) in [
        ("https://dribbble.com/x", true),
        ("http://a.example", true),
        ("HTTPS://a.example", true),
        ("file:///C:/Windows/win.ini", false),
        ("javascript:alert(1)", false),
        ("ms-settings:", false),
        ("https://", false),
        ("", false),
    ] {
        assert_eq!(is_web(address), opens, "{address}");
    }
}

#[test]
fn a_loop_takes_only_its_part_of_the_page() {
    let page = render(PAGE).unwrap();
    // Shown at twice its size, from 100,100.
    let shown = PixelRect::new(100, 100, 1440, 900);
    let image = Image::decode(&part(&page, shown, PixelRect::new(196, 580, 300, 88)).unwrap(), None).unwrap();
    assert_eq!((image.width(), image.height()), (150, 44));
    assert_eq!(Pixels::of(&image).at(75, 22), Color::rgb(0xFF, 0x5C, 0));
    assert!(part(&page, shown, PixelRect::new(0, 0, 50, 50)).is_none());
}

// ---- The window, without a real one

struct Heard {
    told: Rc<RefCell<Vec<IdeasEvent>>>,
    elsewhere: Rc<RefCell<Vec<String>>>,
    desk: Rc<Desk>,
}

fn desk() -> Heard {
    stop_the_clock();
    let (told, elsewhere) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(vec![])));
    let (t, e) = (told.clone(), elsewhere.clone());
    let screen = PixelRect::new(0, 0, 1920, 1200);
    let outside = Outside {
        monitors: Box::new(move || Rc::new([MonitorArea { bounds: screen, work: screen, scale: 1.0 }])),
        open_elsewhere: Box::new(move |address| {
            e.borrow_mut().push(address.to_owned());
            Ok(())
        }),
        told: Box::new(move |event| t.borrow_mut().push(event)),
        noted: Box::new(|_| {}),
    };
    let desk = Desk::new(PathBuf::new(), outside, Arc::default());
    desk.is_off_screen.set(true);
    desk.open(PixelPoint::new(10, 10));
    Heard { told, elsewhere, desk }
}

#[test]
fn a_chosen_layout_goes_with_its_wishes_and_closes_the_window() {
    let Heard { told, desk, .. } = desk();
    let opened = desk.opened().unwrap();
    opened.view.add(idea("One"));
    opened.window.host().root().find("FontMono").unwrap().press();
    opened.view.cards()[0].el.press();
    opened.view.use_it.el.press();
    assert!(desk.opened().is_none() && !opened.window.is_open());
    let [IdeasEvent::Chosen(direction)] = &told.borrow()[..] else { panic!("{:?}", told.borrow()) };
    assert_eq!(direction.like, Reference::Layout(idea("One")));
    assert_eq!(direction.wishes, ["The font I picked: a monospaced font."]);
}

#[test]
fn a_loop_on_a_layout_chooses_it() {
    let Heard { told, desk, .. } = desk();
    let opened = desk.opened().unwrap();
    ["One", "Two"].iter().for_each(|t| opened.view.add(idea(t)));
    opened.window.host().lay_out();
    let corner = opened.window.to_screen(opened.view.cards()[1].el.to_window().apply(pt(40.0, 40.0)));
    desk.pick(PixelRect::new(5, 5, 4, 4));
    assert!(told.borrow().is_empty());
    desk.pick(PixelRect::new(corner.x, corner.y, 60, 60));
    let told = told.borrow();
    let [IdeasEvent::Chosen(PageDirection { like: Reference::Layout(layout), .. })] = &told[..] else { panic!("{told:?}") };
    assert_eq!(layout.title, "Two");
}

#[test]
fn esc_and_the_taskbar_dismiss_it_once() {
    let Heard { told, desk, .. } = desk();
    desk.opened().unwrap().window.host().key_down(Key::ESCAPE, Mods::default(), false);
    advance(Duration::ZERO);
    assert!(desk.opened().is_none());
    assert_eq!(*told.borrow(), [IdeasEvent::Dismissed]);
    desk.open(PixelPoint::new(10, 10));
    desk.opened().unwrap().window.close();
    assert!(desk.opened().is_none());
    assert_eq!(told.borrow().len(), 2);
}

/// There is no real window here, so no browser can start in it.
#[test]
fn without_a_browser_the_site_opens_in_the_users_own() {
    let Heard { elsewhere, desk, told } = desk();
    let opened = desk.opened().unwrap();
    opened.view.search("a & b");
    assert_eq!(*elsewhere.borrow(), ["https://dribbble.com/search/a%20%26%20b"]);
    assert_eq!(opened.view.note(), words::fill("IdeasNoBrowser", &[&"Dribbble"]));
    // There is no page to take a picture of.
    opened.view.use_it.el.press();
    assert_eq!(opened.view.note(), words::fill("IdeasNoPicture", &[&"Dribbble"]));
    assert!(told.borrow().is_empty() && desk.opened().is_some());
}

/// With a real browser in a window that is never shown, and pages this test serves itself. Only when asked: see the one of the terms.
#[test]
fn in_a_real_browser_links_stay_here_and_side_doors_are_shut() {
    use std::io::{Read, Write};

    use crate::web::{Web, pump};
    let Some(folder) = std::env::var_os("FUSE_LIVE_WINDOWS").map(PathBuf::from) else { return };
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let home = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut request in server.incoming().flatten() {
            let mut asked = [0; 4096];
            let n = request.read(&mut asked).unwrap_or(0);
            let name = if asked[..n].starts_with(b"GET /second") { "second" } else { "first" };
            let page =
                format!("<!doctype html><title>{name}</title><body style='background:#FF5C00'><a href='/second' target='_blank'>on</a>");
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", page.len());
            let _ = request.write_all((head + &page).as_bytes());
        }
    });
    let screen = PixelRect::new(0, 0, 1000, 1000);
    let monitors = [MonitorArea { bounds: screen, work: screen, scale: 1.0 }];
    let web = Web::new();
    let window = crate::windows::large(&monitors, PixelPoint::new(1, 1), "Fuse", Size::default(), web.el.clone()).unwrap();
    window.host().lay_out();
    let started = Rc::new(RefCell::new(None));
    let to = started.clone();
    web.start(&window, &folder.join("browser"), only_the_web, move |b| *to.borrow_mut() = Some(b.unwrap()));
    let wait = |what: &str, ready: &dyn Fn() -> bool| {
        for _ in 0..1000 {
            pump(Duration::from_millis(20));
            if ready() {
                return;
            }
        }
        panic!("{what} never happened");
    };
    wait("the start", &|| started.borrow().is_some());
    let browser = started.borrow().clone().unwrap();
    assert_eq!(browser.is_allowed(), [false; 4]);
    let ask = |script: &str| {
        let answer = Rc::new(RefCell::new(String::new()));
        let to = answer.clone();
        browser.run(script, move |a| *to.borrow_mut() = a);
        wait(script, &|| !answer.borrow().is_empty());
        answer.take()
    };
    let is_at = |name: &str| ask("document.readyState + document.title") == format!("\"complete{name}\"");
    browser.go_to(&home).unwrap();
    wait("the first page", &|| is_at("first"));

    // Another window is the next page of this one.
    ask("document.querySelector('a').click(); 1");
    wait("the second page", &|| is_at("second"));
    assert_eq!(browser.address(), Some(format!("{home}/second")));
    // Not a file, and not a page made up on the spot, which only Fuse's own window shows.
    let _ = browser.go_to("file:///C:/Windows/win.ini");
    let _ = browser.show_page("<title>own</title>");
    pump(Duration::from_millis(400));
    assert!(is_at("second"));
    ask("navigator.geolocation.getCurrentPosition(() => document.title = 'told', e => document.title = 'refused' + e.code); 1");
    wait("the refusal", &|| is_at("refused1"));

    let picture = Rc::new(RefCell::new(None));
    let to = picture.clone();
    browser.picture(move |p| *to.borrow_mut() = Some(p.unwrap()));
    wait("the picture", &|| picture.borrow().is_some());
    let image = Image::decode(&picture.take().unwrap(), None).unwrap();
    assert_eq!((image.width(), image.height()), (600, 600));
    assert_eq!(Pixels::of(&image).at(300, 300), Color::rgb(0xFF, 0x5C, 0));
    web.close();
    assert!(web.browser().is_none());
}

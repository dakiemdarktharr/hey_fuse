//! Walks an app's control tree level by level, one call per parent, so toolbars come before deep page content and stopping early keeps
//! what was read.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, PixelRect, WebPage, WindowHandle};
use windows::core::Result;

use crate::win;
use crate::win::automation::{Automation, explain};
use crate::window_stack::{TopWindow, WindowStack};

const RETRY: Duration = Duration::from_millis(40);
const MAX_PROBLEMS: usize = 5;
/// Thinner parts are window edges and dividers, not something to point at.
const MIN_SIDE: i32 = 6;
/// Unnamed pictures smaller than this are mostly spacers and trackers.
const PICTURE_SIDE: i32 = 16;

const TEXT: i32 = 50020;
const DOCUMENT: i32 = 50030;

/// What the walk asks of UI Automation, so tests can give a tree of their own.
pub trait Tree {
    type Part: Part;
    fn window(&self, window: WindowHandle) -> Result<Option<Self::Part>>;
    fn children(&self, of: &Self::Part) -> Result<Vec<Result<Self::Part>>>;
}

/// One element of the tree. All but its value are as they were when it was read.
pub trait Part {
    fn control_type(&self) -> Result<i32>;
    fn bounds(&self) -> Result<PixelRect>;
    fn name(&self) -> Result<String>;
    fn is_offscreen(&self) -> Result<bool>;
    /// Selected or pressed.
    fn is_on(&self) -> Result<bool>;
    /// What it holds right now: for a page, its address. Never ask this of a field, which holds what the user typed.
    fn value(&self) -> Result<Option<String>>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FoundControl {
    /// 0 for the app's topmost window.
    pub window: usize,
    pub kind: &'static str,
    pub name: String,
    pub bounds: PixelRect,
}

/// The name of a control type that is a thing a person points at. Everything else is structure.
fn kind_of(control_type: i32) -> Option<&'static str> {
    Some(match control_type {
        50000 => "Button",
        50002 => "CheckBox",
        50003 => "ComboBox",
        50004 => "Edit",
        50005 => "Link",
        50006 => "Image",
        50007 => "ListItem",
        50011 => "MenuItem",
        50013 => "RadioButton",
        50015 => "Slider",
        50016 => "Spinner",
        50019 => "Tab",
        TEXT => "Text",
        50024 => "TreeItem",
        50025 => "Custom",
        50029 => "DataItem",
        50031 => "SplitButton",
        50035 => "HeaderItem",
        _ => return None,
    })
}

pub fn is_read_only(kind: &str) -> bool {
    matches!(kind, "Text" | "Image" | "Custom")
}

/// Parts inside these only repeat the control's name, so they are not worth a call to the app.
fn is_leaf(kind: Option<&str>) -> bool {
    matches!(kind, Some("Button" | "CheckBox" | "Link" | "Image" | "RadioButton" | "Slider" | "Text" | "Edit"))
}

/// Whether it is only the words on the control it is in.
fn repeats(label: Option<&str>, control_type: i32, name: &str) -> bool {
    control_type == TEXT && label.is_some_and(|label| label.to_lowercase().contains(&name.to_lowercase()))
}

/// A page and its address, which go together: a side panel is a page too.
#[derive(Clone, Debug, PartialEq)]
struct FoundPage {
    /// What is visible of it. Empty when it did not say.
    place: PixelRect,
    url: Option<String>,
}

impl FoundPage {
    /// The page the user works on is the largest, but never the developer tools around it.
    fn is_rather(&self, known: &Self) -> bool {
        if self.is_tools() == known.is_tools() { self.place.area() > known.place.area() } else { known.is_tools() }
    }

    fn is_tools(&self) -> bool {
        const TOOLS: &str = "devtools:";
        self.url.as_deref().and_then(|url| url.get(..TOOLS.len())).is_some_and(|start| start.eq_ignore_ascii_case(TOOLS))
    }
}

/// What has been read so far.
#[derive(Clone, Default)]
pub struct Findings {
    pub controls: Vec<FoundControl>,
    /// Kind and name of the controls that are selected or pressed.
    pub switched_on: Vec<(&'static str, String)>,
    pub problems: Vec<String>,
    /// Whether a page answered, even one that does not say where it is.
    page_seen: bool,
    page: Option<FoundPage>,
    pictures: Vec<PixelRect>,
    unnamed_controls: Vec<(&'static str, PixelRect)>,
    /// A browser window may be walked twice.
    seen: HashSet<FoundControl>,
}

impl Findings {
    pub fn web_page(&self) -> Option<WebPage> {
        let page = self.page.as_ref().filter(|page| page.place.width > 0)?;
        Some(WebPage { bounds: page.place, pictures: self.pictures.clone(), unnamed_controls: self.unnamed_controls.clone() })
    }

    /// The address of that page.
    pub fn url(&self) -> Option<&str> {
        self.page.as_ref()?.url.as_deref()
    }
}

/// An element whose children are still to be read.
struct Node<P> {
    element: P,
    window: usize,
    visible: PixelRect,
    /// Name of the nearest listed ancestor, whose text parts would repeat it.
    label: Option<String>,
    /// What is visible of the page or frame it is in, or that it is. None outside a page.
    page: Option<PixelRect>,
    /// A page that may not be built yet when nothing is in it.
    is_awaited: bool,
}

/// A frame this large holds what the user works on. Smaller ones are often advertisements and trackers that stay empty.
fn is_most_of(frame: Option<PixelRect>, page: Option<PixelRect>) -> bool {
    frame.zip(page).is_some_and(|(frame, page)| frame.area() * 2 >= page.area())
}

pub struct TreeWalk {
    stack: WindowStack,
    windows: Vec<TopWindow>,
    monitor: PixelRect,
    hosts_page: bool,
    found: Mutex<Findings>,
}

impl TreeWalk {
    /// `hosts_page`: a browser, or an app that is a web page in a window of its own.
    pub fn new(stack: WindowStack, windows: Vec<TopWindow>, monitor: PixelRect, hosts_page: bool) -> Self {
        Self { stack, windows, monitor, hosts_page, found: Mutex::default() }
    }

    /// May be called at any time from another thread.
    pub fn snapshot(&self) -> Findings {
        self.found.lock().unwrap().clone()
    }

    /// Blocks on the other app.
    pub fn run(&self, budget: Duration, stop: &Cancel) -> Result<()> {
        let started = Instant::now();
        let uia = Automation::start(budget)?;
        self.walk(&uia, budget.saturating_sub(started.elapsed()), stop);
        Ok(())
    }

    fn walk<T: Tree>(&self, uia: &T, budget: Duration, stop: &Cancel) {
        let started = Instant::now();
        // Chromium builds a page's tree only once something asks the page's own child window for it, and until then leaves the page
        // out of the main window.
        let mut pages: Vec<T::Part> = vec![];
        if self.hosts_page {
            let children = self.windows.iter().flat_map(|w| win::page_windows(w.handle));
            pages.extend(children.filter_map(|child| self.attempt(uia.window(child)).flatten()));
        }
        let mut queue = VecDeque::from(self.roots(uia));
        let mut empty_pages = vec![];

        while !stop.is_cancelled() && started.elapsed() < budget {
            let Some(node) = queue.pop_front() else {
                if pages.is_empty() || self.page_seen() {
                    if empty_pages.is_empty() {
                        return;
                    }
                } else if pages.iter().any(|page| self.attempt(uia.children(page)).is_some_and(|c| !c.is_empty())) {
                    pages.clear();
                    queue.extend(self.roots(uia));
                    continue;
                }
                if stop.sleep(RETRY).is_err() {
                    return;
                }
                queue.extend(empty_pages.drain(..));
                continue;
            };
            let children = self.attempt(uia.children(&node.element));
            if node.is_awaited && children.as_ref().is_none_or(|c| c.is_empty()) {
                empty_pages.push(node);
                continue;
            }
            for child in children.into_iter().flatten() {
                if stop.is_cancelled() {
                    break;
                }
                queue.extend(self.attempt(child).and_then(|child| self.visit(child, &node)));
            }
        }
    }

    fn roots<T: Tree>(&self, uia: &T) -> Vec<Node<T::Part>> {
        let root = |(i, window): (usize, &TopWindow)| {
            let visible = window.bounds.intersect(self.monitor)?;
            let element = self.attempt(uia.window(window.handle)).flatten()?;
            Some(Node { element, window: i, visible, label: None, page: None, is_awaited: false })
        };
        self.windows.iter().enumerate().filter_map(root).collect()
    }

    fn page_seen(&self) -> bool {
        self.found.lock().unwrap().page_seen
    }

    /// The part the user sees. In a browser's page things hang out of their container, such as a menu below its bar, and the browser
    /// itself says what scrolling hides. A part that only sticks out is still cut, since the container may clip it.
    fn shown<P>(&self, bounds: PixelRect, parent: &Node<P>, is_offscreen: bool) -> Option<PixelRect> {
        let on_the_page = || parent.page.filter(|_| self.hosts_page && !is_offscreen).and_then(|page| bounds.intersect(page));
        bounds.intersect(parent.visible).or_else(on_the_page)
    }

    /// Lists the element if it is a control, and returns it if its children should be read.
    fn visit<P: Part>(&self, element: P, parent: &Node<P>) -> Option<Node<P>> {
        let control_type = self.attempt(element.control_type()).unwrap_or_default();
        let bounds = self.attempt(element.bounds()).unwrap_or_default();
        let has_size = bounds.width > 0 && bounds.height > 0;
        // One that does not say counts as on the screen.
        let is_offscreen = self.attempt(element.is_offscreen()).unwrap_or_default();
        let shown = if has_size { self.shown(bounds, parent, is_offscreen) } else { None };
        let kind = kind_of(control_type);
        // Some containers report no size although their children have one.
        if has_size && shown.is_none() {
            // What flows over a box as tall as the window is still in view when the box itself has scrolled away.
            let is_tall = |page: &PixelRect| i64::from(bounds.height) * 2 >= i64::from(page.height);
            let around = parent.page.filter(|page| self.hosts_page && is_tall(page) && !is_leaf(kind))?;
            let label = parent.label.clone();
            return Some(Node { element, window: parent.window, visible: around, label, page: Some(around), is_awaited: false });
        }
        let is_document = control_type == DOCUMENT;
        let page = if is_document { shown.or(parent.page).or(Some(parent.visible)) } else { parent.page };
        let is_top_page = is_document && parent.page.is_none() && self.hosts_page;
        if is_top_page {
            self.found_page(&element, shown);
        }

        let reported_name = self.attempt(element.name());
        let name = reported_name.as_deref().unwrap_or_default().trim().to_owned();
        let mut label = parent.label.clone();
        let is_uncovered = |area: PixelRect| self.stack.is_visible_at(&self.windows[parent.window], area.center());
        let at_least = |side: i32| shown.filter(|r| r.width >= side && r.height >= side);
        if let Some(kind) = kind
            && !name.is_empty()
            && let Some(area) = at_least(MIN_SIDE)
            && !is_offscreen
        {
            if !repeats(label.as_deref(), control_type, &name) && is_uncovered(area) {
                // A browser's own selected tab says nothing about the tool used in the page.
                let is_tool = self.attempt(element.is_on()).unwrap_or_default() && page.is_some() == self.hosts_page;
                self.found_control(FoundControl { window: parent.window, kind, name: name.clone(), bounds: area }, is_tool);
            }
            label = Some(name);
        } else if kind == Some("Image")
            && page.is_some()
            && let Some(picture) = at_least(PICTURE_SIDE)
            && !is_offscreen
            && is_uncovered(picture)
        {
            self.found_picture(picture);
        } else if page.is_some() && reported_name.is_some() && name.is_empty() && !is_offscreen
            && let Some(role @ ("Button" | "SplitButton" | "Link" | "Edit" | "ComboBox" | "Spinner" | "CheckBox" | "RadioButton" | "Slider" | "Tab" | "MenuItem")) = kind
            && let Some(blank) = at_least(MIN_SIDE)
            && is_uncovered(blank)
        {
            let controls = &mut self.found.lock().unwrap().unnamed_controls;
            if !controls.contains(&(role, blank)) {
                controls.push((role, blank));
            }
        }
        let is_awaited = is_top_page || (is_document && self.hosts_page && is_most_of(shown, parent.page));
        let next = Node { element, window: parent.window, visible: shown.unwrap_or(parent.visible), label, page, is_awaited };
        (!is_leaf(kind)).then_some(next)
    }

    fn found_control(&self, control: FoundControl, is_tool: bool) {
        let mut found = self.found.lock().unwrap();
        if is_tool {
            found.switched_on.push((control.kind, control.name.clone()));
        }
        if found.seen.insert(control.clone()) {
            found.controls.push(control);
        }
    }

    fn found_picture(&self, picture: PixelRect) {
        let pictures = &mut self.found.lock().unwrap().pictures;
        if !pictures.contains(&picture) {
            pictures.push(picture);
        }
    }

    fn found_page<P: Part>(&self, page: &P, shown: Option<PixelRect>) {
        let page = FoundPage { place: shown.unwrap_or_default(), url: self.attempt(page.value()).flatten() };
        let mut found = self.found.lock().unwrap();
        found.page_seen = true;
        if found.page.as_ref().is_none_or(|known| page.is_rather(known)) {
            found.page = Some(page);
        }
    }

    /// Controls come and go while they are read, so one that fails is skipped and reported instead of ending the read.
    fn attempt<T>(&self, answer: Result<T>) -> Option<T> {
        answer
            .inspect_err(|e| {
                let problems = &mut self.found.lock().unwrap().problems;
                if problems.len() < MAX_PROBLEMS {
                    problems.push(explain(e));
                }
            })
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_on_a_control_are_not_listed_again() {
        assert!(repeats(Some("Save file"), TEXT, "save"));
        assert!(!repeats(Some("Save file"), TEXT, "Undo"));
        assert!(!repeats(Some("Save file"), 50000, "Save"));
        assert!(!repeats(None, TEXT, "Save"));
    }

    // ---- Made-up browser windows, because how a page is built decides what is found. No real app is read.

    const BUTTON: i32 = 50000;
    const GROUP: i32 = 50026;
    const SCREEN: PixelRect = PixelRect::new(0, 0, 1000, 800);
    const PAGE: &str = "https://a.example/";
    const TOOLS: &str = "devtools://devtools/bundled/devtools_app.html";

    /// One element of the made-up tree. Bounds are not cut by its parent's, as in Chromium.
    #[derive(Clone)]
    struct Drawn {
        control_type: i32,
        name: &'static str,
        bounds: PixelRect,
        children: Vec<Drawn>,
        is_offscreen: bool,
        url: Option<&'static str>,
    }

    impl Drawn {
        fn offscreen(self) -> Self {
            Self { is_offscreen: true, ..self }
        }
    }

    impl Part for Drawn {
        fn control_type(&self) -> Result<i32> {
            Ok(self.control_type)
        }
        fn bounds(&self) -> Result<PixelRect> {
            Ok(self.bounds)
        }
        fn name(&self) -> Result<String> {
            Ok(self.name.into())
        }
        fn is_offscreen(&self) -> Result<bool> {
            Ok(self.is_offscreen)
        }
        fn is_on(&self) -> Result<bool> {
            Ok(false)
        }
        fn value(&self) -> Result<Option<String>> {
            Ok(self.url.map(Into::into))
        }
    }

    /// The window with everything in it.
    struct Drawing(Drawn);

    impl Tree for Drawing {
        type Part = Drawn;
        fn window(&self, _: WindowHandle) -> Result<Option<Drawn>> {
            Ok(Some(self.0.clone()))
        }
        fn children(&self, of: &Drawn) -> Result<Vec<Result<Drawn>>> {
            Ok(of.children.iter().cloned().map(Ok).collect())
        }
    }

    fn part(control_type: i32, name: &'static str, place: (i32, i32, i32, i32), children: Vec<Drawn>) -> Drawn {
        let (x, y, width, height) = place;
        Drawn { control_type, name, bounds: PixelRect::new(x, y, width, height), children, is_offscreen: false, url: None }
    }

    fn button(name: &'static str, place: (i32, i32, i32, i32)) -> Drawn {
        part(BUTTON, name, place, vec![])
    }

    fn group(place: (i32, i32, i32, i32), children: Vec<Drawn>) -> Drawn {
        part(GROUP, "", place, children)
    }

    fn page(url: &'static str, place: (i32, i32, i32, i32), children: Vec<Drawn>) -> Drawn {
        Drawn { url: Some(url), ..part(DOCUMENT, "", place, children) }
    }

    const WHOLE: (i32, i32, i32, i32) = (0, 0, 1000, 800);

    struct Walked {
        names: Vec<String>,
        web: Option<WebPage>,
        url: Option<String>,
        page: Option<PixelRect>,
        took: Duration,
    }

    fn walk(in_window: Vec<Drawn>) -> Walked {
        let (class, title) = (String::new(), String::new());
        // No window has this handle, so none is asked for its pages.
        let window = TopWindow { handle: -1, owner: -1, process: 1, class, title, bounds: SCREEN, is_layered: false };
        let walk = TreeWalk::new(WindowStack::new(vec![window.clone()], |_| 0), vec![window], SCREEN, true);
        let started = Instant::now();
        walk.walk(&Drawing(group(WHOLE, in_window)), Duration::from_secs(3), &Cancel::new());
        let (took, found) = (started.elapsed(), walk.snapshot());
        let mut names: Vec<_> = found.controls.iter().map(|c| c.name.clone()).collect();
        names.sort();
        Walked { names, web: found.web_page(), url: found.url().map(Into::into), page: found.web_page().map(|page| page.bounds), took }
    }

    #[test]
    fn a_cleared_label_leaves_only_the_visible_role_and_bounds_for_page_checks() {
        let save = button("", (100, 100, 80, 30));
        let children = vec![
            button("Home", (100, 30, 80, 30)), save.clone(), save.clone(),
            button("", (300, 100, 80, 30)).offscreen(), button("", (400, 100, 2, 2)),
            part(TEXT, "", (500, 100, 80, 30), vec![]),
        ];
        let found = walk(vec![button("", (20, 10, 50, 20)), page(PAGE, WHOLE, children)]);
        assert_eq!(found.names, ["Home"]);
        assert_eq!(found.web.unwrap().unnamed_controls, [("Button", save.bounds)]);
    }

    #[test]
    fn what_hangs_out_of_its_container_is_found() {
        let menu = group((0, 60, 200, 240), vec![button("In the menu", (0, 80, 200, 40))]);
        let card = button("Above the footer", (300, 580, 200, 100));
        let parts = vec![group((0, 0, 1000, 60), vec![menu]), group((0, 700, 1000, 100), vec![card])];
        assert_eq!(walk(vec![page(PAGE, WHOLE, parts)]).names, ["Above the footer", "In the menu"]);
    }

    #[test]
    fn the_content_of_a_box_as_tall_as_the_page_is_found_after_the_box_scrolled_away() {
        let parts = vec![button("In view", (100, 100, 100, 40)), button("Above", (100, -900, 100, 40)).offscreen()];
        let main = group((0, -1000, 1000, 800), parts).offscreen();
        assert_eq!(walk(vec![page(PAGE, WHOLE, vec![main])]).names, ["In view"]);
    }

    #[test]
    fn what_a_scrolling_part_hides_stays_out() {
        let list = |hidden: Drawn| group((0, 0, 200, 100), vec![button("Shown", (0, 10, 200, 40)), hidden]);
        let hidden = button("Scrolled out", (0, 300, 200, 40));
        assert_eq!(walk(vec![page(PAGE, WHOLE, vec![list(hidden.clone().offscreen())])]).names, ["Shown"]);
        // Outside a page, an app's own container still cuts what is in it.
        assert_eq!(walk(vec![list(hidden), page(PAGE, WHOLE, vec![group(WHOLE, vec![])])]).names, ["Shown"]);
    }

    #[test]
    fn an_empty_frame_in_the_page_is_not_waited_for() {
        let frame = page("https://ads.example/", (600, 100, 300, 250), vec![]);
        let found = walk(vec![page(PAGE, WHOLE, vec![button("Save", (10, 10, 80, 30)), frame])]);
        assert_eq!(found.names, ["Save"]);
        assert!(found.took < Duration::from_millis(1500), "{:?}", found.took);
    }

    #[test]
    fn a_page_that_is_not_built_yet_is_waited_for() {
        assert!(walk(vec![page(PAGE, WHOLE, vec![])]).took >= Duration::from_millis(2900));
    }

    #[test]
    fn the_address_is_that_of_the_page_and_not_of_a_side_panel() {
        let panel = page("https://panel.example/", (0, 0, 300, 800), vec![group((0, 0, 10, 10), vec![])]);
        let editor = page("https://www.figma.com/design/a", (300, 0, 700, 800), vec![group((300, 0, 10, 10), vec![])]);
        let found = walk(vec![panel, editor]);
        assert_eq!(found.url.as_deref(), Some("https://www.figma.com/design/a"));
        assert_eq!(found.page, Some(PixelRect::new(300, 0, 700, 800)));
    }

    #[test]
    fn docked_developer_tools_are_not_the_page() {
        let tools = page(TOOLS, WHOLE, vec![group((700, 0, 10, 10), vec![])]);
        let inspected = page(PAGE, (0, 0, 600, 800), vec![group((0, 0, 10, 10), vec![])]);
        for order in [vec![tools.clone(), inspected.clone()], vec![inspected, tools.clone()]] {
            let found = walk(order);
            assert_eq!((found.url.as_deref(), found.page), (Some(PAGE), Some(PixelRect::new(0, 0, 600, 800))));
        }
        // In a window of their own they are what the user looks at.
        assert_eq!(walk(vec![tools]).page, Some(SCREEN));
    }
}

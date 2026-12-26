//! Walks an app's control tree level by level, one call per parent, so toolbars come before deep page content and stopping early keeps
//! what was read.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use fuse_contracts::{Cancel, PixelRect, WebPage};

use crate::win;
use crate::win::automation::{Automation, Element, explain};
use crate::window_stack::{TopWindow, WindowStack};

const RETRY: Duration = Duration::from_millis(40);
const MAX_PROBLEMS: usize = 5;
/// Thinner parts are window edges and dividers, not something to point at.
const MIN_SIDE: i32 = 6;
/// Unnamed pictures smaller than this are mostly spacers and trackers.
const PICTURE_SIDE: i32 = 16;

const TEXT: i32 = 50020;
const DOCUMENT: i32 = 50030;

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

/// What has been read so far.
#[derive(Clone, Default)]
pub struct Findings {
    pub controls: Vec<FoundControl>,
    /// Kind and name of the controls that are selected or pressed.
    pub switched_on: Vec<(&'static str, String)>,
    pub url: Option<String>,
    pub problems: Vec<String>,
    /// Whether a page answered, even one that does not say where it is.
    page_seen: bool,
    page: Option<PixelRect>,
    pictures: Vec<PixelRect>,
    /// A browser window may be walked twice.
    seen: HashSet<FoundControl>,
}

impl Findings {
    pub fn web_page(&self) -> Option<WebPage> {
        self.page.map(|bounds| WebPage { bounds, pictures: self.pictures.clone() })
    }
}

/// An element whose children are still to be read.
struct Node {
    element: Element,
    window: usize,
    visible: PixelRect,
    /// Name of the nearest listed ancestor, whose text parts would repeat it.
    label: Option<String>,
    in_page: bool,
    is_page: bool,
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
    pub fn run(&self, budget: Duration, stop: &Cancel) -> windows::core::Result<()> {
        let started = Instant::now();
        let uia = Automation::start(budget)?;
        // Chromium builds a page's tree only once something asks the page's own child window for it, and until then leaves the page
        // out of the main window.
        let mut pages: Vec<Element> = vec![];
        if self.hosts_page {
            let children = self.windows.iter().flat_map(|w| win::page_windows(w.handle));
            pages.extend(children.filter_map(|child| self.attempt(uia.window(child)).flatten()));
        }
        let mut queue = VecDeque::from(self.roots(&uia));
        let mut empty_pages = vec![];

        while !stop.is_cancelled() && started.elapsed() < budget {
            let Some(node) = queue.pop_front() else {
                if pages.is_empty() || self.page_seen() {
                    if empty_pages.is_empty() {
                        return Ok(());
                    }
                } else if pages.iter().any(|page| self.attempt(uia.children(page)).is_some_and(|c| !c.is_empty())) {
                    pages.clear();
                    queue.extend(self.roots(&uia));
                    continue;
                }
                if stop.sleep(RETRY).is_err() {
                    return Ok(());
                }
                queue.extend(empty_pages.drain(..));
                continue;
            };
            let children = self.attempt(uia.children(&node.element));
            if self.hosts_page && node.is_page && children.as_ref().is_none_or(|c| c.is_empty()) {
                empty_pages.push(node);
                continue;
            }
            for child in children.iter().flat_map(|c| c.iter()) {
                if stop.is_cancelled() {
                    break;
                }
                queue.extend(self.attempt(child).and_then(|child| self.visit(child, &node)));
            }
        }
        Ok(())
    }

    fn roots(&self, uia: &Automation) -> Vec<Node> {
        let root = |(i, window): (usize, &TopWindow)| {
            let visible = window.bounds.intersect(self.monitor)?;
            let element = self.attempt(uia.window(window.handle)).flatten()?;
            let is_page = self.attempt(element.control_type()) == Some(DOCUMENT);
            Some(Node { element, window: i, visible, label: None, in_page: false, is_page })
        };
        self.windows.iter().enumerate().filter_map(root).collect()
    }

    fn page_seen(&self) -> bool {
        self.found.lock().unwrap().page_seen
    }

    /// Lists the element if it is a control, and returns it if its children should be read.
    fn visit(&self, element: Element, parent: &Node) -> Option<Node> {
        let control_type = self.attempt(element.control_type()).unwrap_or_default();
        let bounds = self.attempt(element.bounds()).unwrap_or_default();
        let has_size = bounds.width > 0 && bounds.height > 0;
        let shown = if has_size { bounds.intersect(parent.visible) } else { None };
        // Some containers report no size although their children have one.
        if has_size && shown.is_none() {
            return None;
        }
        let is_page = control_type == DOCUMENT;
        let in_page = parent.in_page || is_page;
        if is_page && !parent.in_page && self.hosts_page {
            self.found_page(&element, shown);
        }

        let kind = kind_of(control_type);
        let name = self.attempt(element.name()).unwrap_or_default().trim().to_owned();
        let mut label = parent.label.clone();
        // One that does not say counts as on the screen.
        let is_on_screen = || !self.attempt(element.is_offscreen()).unwrap_or_default();
        let is_uncovered = |area: PixelRect| self.stack.is_visible_at(&self.windows[parent.window], area.center());
        let at_least = |side: i32| shown.filter(|r| r.width >= side && r.height >= side);
        if let Some(kind) = kind
            && !name.is_empty()
            && let Some(area) = at_least(MIN_SIDE)
            && is_on_screen()
        {
            if !repeats(label.as_deref(), control_type, &name) && is_uncovered(area) {
                // A browser's own selected tab says nothing about the tool used in the page.
                let is_tool = self.attempt(element.is_on()).unwrap_or_default() && in_page == self.hosts_page;
                self.found_control(FoundControl { window: parent.window, kind, name: name.clone(), bounds: area }, is_tool);
            }
            label = Some(name);
        } else if kind == Some("Image")
            && in_page
            && let Some(picture) = at_least(PICTURE_SIDE)
            && is_on_screen()
            && is_uncovered(picture)
        {
            self.found_picture(picture);
        }
        let next = Node { element, window: parent.window, visible: shown.unwrap_or(parent.visible), label, in_page, is_page };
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

    fn found_page(&self, page: &Element, shown: Option<PixelRect>) {
        let url = self.attempt(page.value()).flatten();
        let mut found = self.found.lock().unwrap();
        found.page_seen = true;
        found.url = found.url.take().or(url);
        // A side panel is a page too; the one the user works on is the largest.
        if let Some(place) = shown
            && found.page.is_none_or(|known| place.area() > known.area())
        {
            found.page = Some(place);
        }
    }

    /// Controls come and go while they are read, so one that fails is skipped and reported instead of ending the read.
    fn attempt<T>(&self, answer: windows::core::Result<T>) -> Option<T> {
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
}

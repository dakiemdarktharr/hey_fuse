//! Reads a chain of elements as the one control the rules are about.

use crate::address;

/// The kind of something that can be pressed, has no words, and is not a button by itself.
pub const SURFACE: &str = "Surface";

/// One element, as Windows describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub kind: &'static str,
    pub name: String,
    pub is_password: bool,
    /// Whether it says that pressing it does something.
    pub can_invoke: bool,
    /// A page's own address, when it tells.
    pub address: Option<String>,
}

/// One control as Windows describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Control {
    /// Such as "Button"; for a text or picture inside something clickable, what is clickable.
    pub kind: &'static str,
    pub name: String,
    /// Whether it hides what is typed.
    pub is_password: bool,
    /// For a web page, the site it is on, such as "https://www.figma.com"; None for the browser around the page.
    pub site: Option<String>,
    /// Something nameless that can be pressed lies over it and takes the click, so its own name may not say what happens.
    pub is_under_layer: bool,
}

/// `upwards` is the element itself, then what it is in.
///
/// `is_pointed`: take the nearest thing around it that can be pressed, since the words on a button are often a text of their own inside
/// it. The keyboard, though, is in one element only.
pub fn describe(upwards: impl IntoIterator<Item = Node>, is_pointed: bool) -> Option<Control> {
    let mut found: Option<Control> = None;
    let (mut is_pressed, mut is_under_layer) = (false, false);
    let mut site = None;
    for node in upwards {
        let is_page = node.kind == "Document";
        if is_page {
            // The outermost page is the tab's; the ones inside it are frames.
            site = node.address.as_deref().and_then(address::site);
        }
        if found.is_some() && (is_pressed || !is_pointed) {
            continue;
        }
        let inner = found.take();
        let is_password = node.is_password || inner.as_ref().is_some_and(|c| c.is_password);
        let words = if node.name.is_empty() { inner.as_ref().map(|c| c.name.clone()).unwrap_or_default() } else { node.name.clone() };
        let pressable = pressed_as(&node, &words);
        found = match (inner, pressable) {
            (Some(inner), None) => Some(inner),
            (_, pressable) => Some(Control { kind: pressable.unwrap_or(node.kind), name: words, is_password, ..Default::default() }),
        };
        is_under_layer |= pressable == Some(SURFACE);
        // A nameless layer may lie over the button it belongs to, so the way up goes on. What lies around a whole page is not a button
        // the page is on.
        is_pressed = is_page || pressable.is_some_and(|kind| kind != SURFACE);
    }
    found.map(|control| Control { site, is_under_layer: is_under_layer && control.kind != SURFACE, ..control })
}

/// What it counts as when pressing it does something.
fn pressed_as(node: &Node, words: &str) -> Option<&'static str> {
    match node.kind {
        "Button" | "Hyperlink" | "MenuItem" | "SplitButton" | "ListItem" | "TabItem" | "CheckBox" | "RadioButton" => Some(node.kind),
        "Document" | "Edit" => None,
        _ if !node.can_invoke => None,
        // Pages make buttons out of anything. An editor's canvas is such a thing too, and it has no words on it.
        "Group" | "Text" | "Custom" | "Pane" if words.is_empty() => Some(SURFACE),
        "Group" | "Text" | "Custom" | "Pane" | "Image" => Some("Button"),
        kind => Some(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::{self, Surroundings};
    use crate::lines;

    const FIGMA: &str = "https://www.figma.com";

    fn node(kind: &'static str, name: &str) -> Node {
        Node { kind, name: name.into(), ..Default::default() }
    }
    fn pressable(kind: &'static str, name: &str) -> Node {
        Node { can_invoke: true, ..node(kind, name) }
    }
    fn page_at(name: &str, address: &str) -> Node {
        Node { address: Some(address.into()), ..node("Document", name) }
    }
    fn page() -> Node {
        page_at("Untitled", "https://www.figma.com/design/abc?x=1")
    }
    fn window() -> Node {
        node("Window", "Untitled - Google Chrome")
    }
    fn at(upwards: impl IntoIterator<Item = Node>) -> Control {
        describe(upwards, true).unwrap()
    }
    fn control(kind: &'static str, name: &str) -> Control {
        Control { kind, name: name.into(), site: Some(FIGMA.into()), ..Default::default() }
    }

    #[test]
    fn anything_that_can_be_pressed_counts_as_a_button() {
        for kind in ["Group", "Text", "Image", "Custom", "Pane"] {
            let upwards = [pressable(kind, "Publish"), page(), window()];
            assert_eq!(at(upwards.clone()), control("Button", "Publish"), "{kind}");
            assert_eq!(describe(upwards, false).unwrap().kind, "Button", "{kind}");
        }
    }

    #[test]
    fn words_and_pictures_take_the_button_they_are_in() {
        let short = |c: Control| (c.kind, c.name);
        let nested = [node("Text", "Delete"), node("Group", ""), node("Button", ""), page(), window()];
        assert_eq!(short(at(nested)), ("Button", "Delete".into()));
        let in_a_row = [node("Text", "Delete"), node("Button", "Delete file"), node("ListItem", "Row"), page()];
        assert_eq!(short(at(in_a_row)), ("Button", "Delete file".into()));
        assert_eq!(short(at([pressable("Image", ""), page()])), ("Button", String::new()));
    }

    #[test]
    fn a_canvas_without_words_is_told_apart_from_a_button() {
        assert_eq!(at([pressable("Group", ""), page(), window()]).kind, SURFACE);
    }

    #[test]
    fn a_nameless_layer_over_a_button_is_that_button() {
        let layer = || pressable("Group", "");
        let under = |name| Control { is_under_layer: true, ..control("Button", name) };
        assert_eq!(at([layer(), node("Button", "Publish"), page(), window()]), under("Publish"));
        assert_eq!(at([layer(), node("Group", ""), layer(), pressable("Group", "Delete"), page(), window()]), under("Delete"));
        assert_eq!(at([layer(), node("Group", "Toolbar"), page(), window()]).kind, SURFACE);
    }

    #[test]
    fn what_lies_under_a_nameless_layer_never_makes_it_harmless() {
        for (kind, name, is_refused) in
            [("ListItem", "Row", false), ("ListItem", "", false), ("Button", "Zoom", false), ("Button", "Pay now", true)]
        {
            let places = vec![at([pressable("Group", ""), node(kind, name), page(), window()])];
            let click = lines::parse("click 1 1", 800, 600).unwrap().act;
            let verdict = gate::judge(&click, &Surroundings { places, site: Some(FIGMA.into()), ..Default::default() });
            match verdict {
                gate::Verdict::Ask(_) => assert!(!is_refused, "{kind} {name}"),
                gate::Verdict::Refuse(_) => assert!(is_refused, "{kind} {name}"),
                gate::Verdict::Allow => panic!("{kind} {name} was allowed"),
            }
        }
    }

    #[test]
    fn the_keyboard_is_in_one_element_only() {
        assert_eq!(describe([node("Edit", "Name"), node("Button", "Pay"), page()], false).unwrap().kind, "Edit");
    }

    #[test]
    fn the_tab_decides_the_site_not_a_frame_in_it() {
        let site = |upwards: &[Node]| at(upwards.to_vec()).site;
        assert_eq!(site(&[node("Edit", ""), page_at("Ad", "https://ads.example/"), page(), window()]).as_deref(), Some(FIGMA));
        assert_eq!(site(&[node("Edit", "Address and search bar"), window()]), None);
        assert_eq!(site(&[node("Text", "Console"), page_at("DevTools", "devtools://devtools/bundled/x.html"), window()]), None);
        assert_eq!(site(&[node("Text", "x"), node("Document", "No address"), window()]), None);
    }

    #[test]
    fn nothing_there_is_not_known() {
        assert_eq!(describe([], true), None);
    }
}

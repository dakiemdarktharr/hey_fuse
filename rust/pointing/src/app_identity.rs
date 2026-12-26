//! Recognizes the design apps Fuse knows, and the tool in use when the app reports one.

use fuse_contracts::{DesignApp, is_browser};

const FIGMA_TOOLS: [&str; 21] = [
    "Move",
    "Hand",
    "Scale",
    "Frame",
    "Section",
    "Slice",
    "Rectangle",
    "Line",
    "Arrow",
    "Ellipse",
    "Polygon",
    "Star",
    "Image/video",
    "Pen",
    "Pencil",
    "Brush",
    "Text",
    "Comment",
    "Annotation",
    "Measurement",
    "Actions",
];

/// `url` is the page's address when the browser reported it. It decides alone, because page titles can say anything.
pub fn identify(process: &str, title: &str, url: Option<&str>) -> DesignApp {
    match process.to_lowercase().as_str() {
        "powerpnt" => return DesignApp::PowerPoint,
        "blender" => return DesignApp::Blender,
        // The desktop apps are the same web editors in a window of their own.
        "figma" => return DesignApp::FigmaWeb,
        "canva" => return DesignApp::Canva,
        _ => {}
    }
    if !is_browser(process) {
        return DesignApp::Unknown;
    }
    match url {
        Some(url) if !url.is_empty() => by_address(url),
        _ => by_title(title),
    }
}

fn by_address(url: &str) -> DesignApp {
    match web_host(url) {
        Some(host) if is_site(&host, "figma.com") => DesignApp::FigmaWeb,
        Some(host) if is_site(&host, "canva.com") => DesignApp::Canva,
        _ => DesignApp::Unknown,
    }
}

/// "Poster – Figma - Google Chrome", "Poster - Canva and 3 more pages - Personal - Microsoft Edge"
fn by_title(title: &str) -> DesignApp {
    let is = |part: &str, name: &str| part.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(" and "));
    for part in title.split(" - ").flat_map(|p| p.split(" – ")).flat_map(|p| p.split(" — ")).map(str::trim) {
        if is(part, "Figma") {
            return DesignApp::FigmaWeb;
        }
        if is(part, "Canva") {
            return DesignApp::Canva;
        }
    }
    DesignApp::Unknown
}

/// The lowercase host of an http or https address. None for everything else, and for a host that is not plainly one.
fn web_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    // What stands before an @ is a user name, however much it looks like a site.
    let place = authority.rsplit('@').next()?;
    let host = place.split_once(':').map_or(place, |(host, _)| host);
    let is_plain = !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_'));
    is_plain.then(|| host.to_lowercase())
}

fn is_site(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

/// `switched_on`: kind and name of the controls reported as selected or pressed, in the order found.
pub fn active_tool(app: DesignApp, switched_on: &[(&str, String)]) -> Option<String> {
    let tab = || switched_on.iter().find(|(kind, _)| *kind == "Tab").map(|(_, name)| name);
    match app {
        DesignApp::PowerPoint => tab().map(|tab| format!("{tab} (ribbon tab)")),
        DesignApp::Canva => tab().map(|panel| format!("{panel} (side panel)")),
        DesignApp::FigmaWeb => switched_on.iter().map(|(_, name)| name).find(|name| is_figma_tool(name)).cloned(),
        // Blender draws its own interface and reports no controls.
        DesignApp::Blender | DesignApp::Unknown => None,
    }
}

fn is_figma_tool(name: &str) -> bool {
    let name = name.to_lowercase();
    FIGMA_TOOLS.iter().any(|tool| name.strip_prefix(&tool.to_lowercase()).is_some_and(|rest| rest.is_empty() || rest.starts_with(" tool")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_design_apps() {
        use DesignApp::*;
        for (process, title, url, expected) in [
            ("POWERPNT", "Presentation1 - PowerPoint", None, PowerPoint),
            ("wpp", "Presentation1 - WPS Presentation", None, Unknown),
            ("blender", "* (Unsaved) - Blender 5.2", None, Blender),
            ("Figma", "Poster", None, FigmaWeb),
            ("Canva", "Poster", None, Canva),
            ("chrome", "Poster – Figma - Google Chrome", None, FigmaWeb),
            ("msedge", "Poster - Canva and 3 more pages - Personal - Microsoft Edge", None, Canva),
            ("chrome", "How to use Figma - YouTube - Google Chrome", None, Unknown),
            ("notepad", "Poster – Figma", None, Unknown),
            ("chrome", "Poster", Some("https://www.figma.com/design/abc/Poster"), FigmaWeb),
            ("msedge", "Poster", Some("https://www.canva.com/design/abc/edit"), Canva),
            ("chrome", "x – Figma - Google Chrome", Some("https://notfigma.com/"), Unknown),
            ("chrome", "x – Figma - Google Chrome", Some("https://figma.com.evil.example/"), Unknown),
        ] {
            assert_eq!(identify(process, title, url), expected, "{process}, {title}, {url:?}");
        }
    }

    #[test]
    fn an_address_that_only_looks_like_figma_is_not() {
        for url in [
            "https://www.figma.com@evil.example/",
            "https://evil.example\\@figma.com/",
            "https://evil.example/https://figma.com",
            "https://evil.example?figma.com",
            "ftp://figma.com/",
            "chrome://figma.com",
            "figma.com",
            "https://",
        ] {
            assert_eq!(identify("chrome", "x – Figma - Google Chrome", Some(url)), DesignApp::Unknown, "{url}");
        }
        assert_eq!(identify("chrome", "", Some("HTTPS://WWW.Figma.com:443/x")), DesignApp::FigmaWeb);
    }

    #[test]
    fn reports_the_tool_only_where_it_is_known() {
        let on = [("Button", "Bold".to_string()), ("RadioButton", "Frame".into()), ("Tab", "Insert".into())];
        assert_eq!(active_tool(DesignApp::PowerPoint, &on).as_deref(), Some("Insert (ribbon tab)"));
        assert_eq!(active_tool(DesignApp::FigmaWeb, &on).as_deref(), Some("Frame"));
        assert_eq!(active_tool(DesignApp::FigmaWeb, &on[..1]), None);
        assert_eq!(active_tool(DesignApp::Blender, &on), None);
        assert_eq!(active_tool(DesignApp::PowerPoint, &[]), None);
    }
}

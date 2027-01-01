use std::time::Duration;

use crate::{Cancel, Outcome, PixelPoint, PixelRect, Screenshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DesignApp {
    #[default]
    Unknown,
    PowerPoint,
    Blender,
    FigmaWeb,
    Canva,
}

/// A window handle, kept as a number so it can cross threads.
pub type WindowHandle = isize;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForegroundApp {
    pub window: WindowHandle,
    pub process_name: String,
    pub window_title: String,
    pub app: DesignApp,
    pub active_tool: Option<String>,
    /// The web page shown in a browser or web app; None for other apps, or when it could not be read.
    pub page: Option<WebPage>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebPage {
    /// The part of the page that shows, in screen pixels, without the browser's own bars.
    pub bounds: PixelRect,
    /// Pictures on it that have no name, so they are not among the controls.
    pub pictures: Vec<PixelRect>,
    /// Only the role and position, for checking a cleared label without adding empty names to the control list.
    pub unnamed_controls: Vec<(&'static str, PixelRect)>,
}

/// A control reported by Windows UI Automation. Ids are only valid within the snapshot that produced them.
#[derive(Clone, Debug, PartialEq)]
pub struct UiElement {
    pub id: i32,
    pub kind: String,
    pub name: String,
    pub bounds: PixelRect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenContext {
    pub screenshot: Screenshot,
    pub app: ForegroundApp,
    pub elements: Vec<UiElement>,
}

pub trait ScreenCapture: Send + Sync {
    /// Captures the monitor containing the point. Fuse's own windows are never in the image.
    fn capture_monitor(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<Screenshot>;
    fn capture_region(&self, region: PixelRect, cancel: &Cancel) -> Outcome<Screenshot>;
    /// Only this window's own pixels, whatever lies over it.
    fn capture_window(&self, window: WindowHandle, cancel: &Cancel) -> Outcome<Screenshot>;
}

pub trait ScreenReader: Send + Sync {
    /// Returns whatever was found within the budget; a huge web page must not stall an answer.
    fn read(&self, at: PixelPoint, budget: Duration, cancel: &Cancel) -> Outcome<(ForegroundApp, Vec<UiElement>)>;
}

/// Turns a model's answer into an exact place: a listed control when one matches, otherwise the image point.
pub trait PointResolver: Send + Sync {
    fn resolve(&self, context: &ScreenContext, target: &PointTarget) -> PixelRect;
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointTarget {
    /// Preferred when the model named a listed control.
    pub element_id: Option<i32>,
    pub image_point: PixelPoint,
    pub label: String,
}

/// Whether a program, by its process name, is a browser. One list, so no module takes a browser for something else.
pub fn is_browser(process: &str) -> bool {
    const KNOWN: [&str; 11] =
        ["chrome", "msedge", "brave", "opera", "vivaldi", "firefox", "arc", "browser", "chromium", "zen", "librewolf"];
    KNOWN.iter().any(|k| k.eq_ignore_ascii_case(process))
}

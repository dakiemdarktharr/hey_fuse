//! Builds the simple panels. Nothing here keeps state or knows about windows.

use std::rc::Rc;

use fuse_contracts::{DiagnosticRow, EditPlan, EditStep, GeneratedImage, ImageChoice, Screenshot, SearchPermission};
use fuse_ui::*;

use super::controls::{BAR, Look, PaperButton, dab, note, numbered, set_plain, spec, text};
use super::cord::Cord;
use super::diagnostic::diagnostic_line;
use super::eyes::EyesButton;
use super::flip::FlipPicture;
use super::keycaps::{Keycap, key_label, key_tray};
use super::plain::plain;
use super::view::{Act, PanelView};
use super::words;
use crate::drawing::hand::SlipKind;
use crate::drawing::ink;
use crate::island::notch::SHOULDER;
use crate::island::view::SURFACE;

/// The widest a panel on the island may be: the island's room less its shoulders.
const ISLAND_MOST: f64 = SURFACE.w - 2.0 * SHOULDER - 8.0;

const fn below(bottom: f64) -> Edges {
    edges(0.0, 0.0, 0.0, bottom)
}
const fn above(top: f64) -> Edges {
    edges(0.0, top, 0.0, 0.0)
}

/// A click anywhere on it is enough. A button on it takes its own click first.
fn closes_when_clicked(panel: PanelView, close: Act) -> PanelView {
    let _ = panel.el.clone().on(move |_, event| {
        let is_click = matches!(event, Event::Up { button: Button::Left, .. });
        if is_click {
            close();
        }
        is_click
    });
    panel
}

/// How to call Fuse, once: the keys to hold and what to do then, and what is not ready yet.
pub fn welcome(problems: &[String], close: Act) -> PanelView {
    let word = |name| fuse_ui::text(spec(words::get(name), Font { weight: 600, ..ink::body(13.5) }, false));
    let then = || fuse_ui::text(spec("→", ink::body(13.0), false)).ink(Some(ink::SOFT));
    let hold =
        [word("WelcomeHold"), key_label("Ctrl"), then(), key_label("Win"), then(), key_label("Alt"), word("WelcomeOr"), key_label("Menu")];
    let keys = wrap(Size::default(), hold.map(|e| e.margin(edges(0.0, 0.0, 6.0, 6.0)).down(Place::Center)));
    let mut all = vec![keys, text(words::get("WelcomeThen"), SlipKind::None, 13.5)];
    for problem in problems.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let said = text(problem, SlipKind::None, 12.5);
        all.push(card(Some(ink::FIELD.into()), None, 8.0, edges(12.0, 7.0, 12.0, 8.0), said).margin(above(6.0)));
    }
    let mut panel = PanelView::new(words::get("WelcomeHold"), column(4.0, all), Some(close.clone())).width(360.0);
    panel.closes_on_outside_click = true;
    // Read once, then gone.
    closes_when_clicked(panel, close)
}

/// What a button in a bubble says, its id for screen readers and tests, and what it does.
pub struct Action {
    pub text: &'static str,
    pub id: &'static str,
    pub act: Act,
}

/// One sentence and what can be done about it. `second`: a quieter action before the first, such as Compare before Undo. `cord`: shown
/// while Fuse works on it.
pub fn bubble(said: &str, cord: Option<Rc<Cord>>, action: Action, close: Act, shows_close: bool, second: Option<Action>) -> PanelView {
    let sentence = fuse_ui::text(spec(said, Font { weight: 600, ..ink::body(13.0) }, true)).max_width(260.0);
    let button = |a: Action| PaperButton::new(Look::Quiet, a.text, move || (a.act)()).id(a.id).el;
    // A wait says it can be stopped with Esc too.
    let esc = cord.is_some().then(|| fuse_ui::text(spec("Esc", Font { weight: 700, ..ink::code(10.0) }, false)).opacity(0.6));
    let closing = close.clone();
    let cross = shows_close.then(|| PaperButton::new(Look::Close, words::get("Close"), move || closing()).id("Close").el);
    let all = [sentence].into_iter().chain(second.map(button)).chain([button(action)]).chain(esc).chain(cross);
    let is_waiting = cord.is_some();
    let content = row(14.0, all.map(|e| e.down(Place::Center)));
    let mut panel = PanelView::bare(said, content, close).at_least(if is_waiting { 330.0 } else { 250.0 });
    panel.stops_on_escape = is_waiting;
    // The wait burns along the bottom edge.
    if let Some(cord) = cord { panel.burning(cord) } else { panel }
}

/// What Fuse answers.
pub struct Reply {
    pub panel: Rc<PanelView>,
    /// Only makes sense while Fuse points at something.
    pub next: PaperButton,
    text: El,
    number: El,
    buttons: El,
}

impl Reply {
    pub fn new(next: Act, new_conversation: Act, close: Act) -> Self {
        let text = note("").role(Role::Status).margin(edges(0.0, 0.0, 10.0, 0.0)).down(Place::Center).slot((1, 0));
        let number = layers([]).down(Place::Center);
        number.show(false);
        // A guide step is one row: its number, the line, and Next.
        let next = PaperButton::new(Look::Main, words::get("NextStep"), move || next()).id("NextStep").down(Place::Center);
        next.el.show(false);
        let line = [number.clone(), text.clone(), next.el.clone().slot((2, 0))];
        let line = grid(&[Track::Auto, Track::Share(1.0), Track::Auto], &[], line);
        let fresh = PaperButton::new(Look::Quiet, words::get("NewConversation"), move || new_conversation()).id("NewConversation");
        let buttons = wrap(Size::default(), [fresh.el]).margin(above(8.0));
        let panel = PanelView::new(words::get("Reply"), column(0.0, [line, buttons.clone()]), Some(close)).at_least(300.0);
        Self { panel: Rc::new(panel), next, text, number, buttons }
    }
    pub fn set_text(&self, said: &str) {
        super::controls::set_text(&self.text, said);
        self.panel.scroll_to_end();
    }
    /// Turns it into one step of a guide: its number beside the line, and nothing else to choose but the next one. None turns it back.
    pub fn set_step(&self, step: Option<usize>) {
        self.number.set_children(step.map(|n| dab(n, true, false).id("GuideStep")));
        self.number.show(step.is_some());
        self.buttons.show(step.is_none());
        // A step is meant to be one short line. A longer one takes a second, rather than end in the middle of a word.
        self.text.set_margin(edges(if step.is_some() { 12.0 } else { 0.0 }, 0.0, 10.0, 0.0));
    }
}

/// `finished`: None while asking for approval, otherwise how many steps are done. `cord`, while it runs: how far it has got, measured in
/// steps.
pub fn plan(plan: &EditPlan, finished: Option<usize>, act: Act, close: Act, cord: Option<Rc<Cord>>) -> PanelView {
    let count = plan.steps.len();
    let step = |(i, step): (usize, &EditStep)| {
        let is_done = finished.is_some_and(|f| i < f);
        let said = text(&step.description, SlipKind::Wide, 13.0);
        if is_done {
            said.set_ink(Some(ink::SOFT));
        }
        if Some(i) == finished {
            super::controls::change(&said, |spec| spec.font.weight = 700);
        }
        // What the user approves is what will run, not only how the model describes it.
        let sentence = if finished.is_none() { column(1.0, [said, operation(step)]) } else { said };
        numbered(dab(i + 1, is_done, is_done), sentence)
    };
    let steps = column(5.0, plan.steps.iter().enumerate().map(step));
    let button = if finished.is_none() {
        let run = if count == 1 { words::get("RunOne").to_owned() } else { words::fill("RunMany", &[&count]) };
        PaperButton::new(Look::Main, &run, move || act()).id("RunPlan")
    } else {
        PaperButton::new(Look::Quiet, words::get("Stop"), move || act()).id("StopPlan")
    };
    let button = button.margin(0.0, 10.0, 0.0, 0.0).el;
    let footer = match (&cord, finished) {
        (Some(cord), Some(done)) => {
            cord.measure(done as f64 / count as f64, 1.0 / count as f64);
            row(0.0, [cord.picture().margin(edges(0.0, 10.0, 14.0, 0.0)).down(Place::Center), button])
        }
        _ => button,
    };
    let name = if plan.summary.is_empty() { words::get("PlanSteps") } else { &plan.summary };
    let content = with_footer(steps, footer, if finished.is_none() { 18.0 } else { 0.0 });
    let mut panel = if finished.is_none() { PanelView::new(name, content, Some(close)) } else { PanelView::bare(name, content, close) };
    panel.cord = cord;
    panel
}

/// The change itself, read from the step and never from the model's sentence. Every value is shown in full, as plain text.
fn operation(step: &EditStep) -> El {
    let (mut said, mut runs) = (String::new(), vec![]);
    let mut add = |text: &str, look: Run| {
        let from = said.encode_utf16().count() as u32;
        said.push_str(text);
        runs.push(Run { range: from..said.encode_utf16().count() as u32, ..look });
    };
    let word = |kind: &str, name: &str| words::find(&format!("{kind}_{name}")).map_or_else(|| plain(name), str::to_owned);
    let (verb, action) = (word("Do", &step.action), step.action.to_lowercase());
    let strong = Run { weight: Some(700), ..Default::default() };
    if action.contains("delete") || action.contains("remove") {
        add(&format!(" {verb} "), Run { color: Some(ink::IRON), back: Some(ink::PAPER), ..strong });
    } else {
        add(&verb, strong);
    }
    let is_target = |name: &str| ["shape", "object", "node"].contains(&name);
    let (targets, others): (Vec<_>, Vec<_>) = step.arguments.iter().partition(|a| is_target(a.0));
    for (name, value) in targets.into_iter().chain(others) {
        add(&if is_target(name) { " ".into() } else { format!("  {} ", word("Arg", name)) }, Run::default());
        // Values have their own ink and letters, so no value can pass for another argument.
        add(&plain(value), Run { color: Some(ink::PAPER), family: Some("Consolas"), ..Default::default() });
    }
    fuse_ui::text(TextSpec { runs, line_height: Some(17.0), ..spec(&said, ink::body(11.5), true) }).ink(Some(ink::SOFT))
}

fn yes_or_no(yes: &str, id: &str, agree: impl Fn() + 'static, refuse: Act) -> El {
    let no = PaperButton::new(Look::Quiet, words::get("No"), move || refuse()).id("No").down(Place::Center);
    row(16.0, [PaperButton::new(Look::Main, yes, agree).id(id).el, no.el])
}

pub fn search(query: &str, answer: impl Fn(SearchPermission) + 'static) -> PanelView {
    let answer = Rc::new(answer);
    let exact = note("").margin(edges(0.0, 2.0, 0.0, 12.0));
    // The query word for word: nothing in it is read as formatting, and nothing in it can hide.
    set_plain(&exact, &plain(query));
    super::controls::change(&exact, |spec| spec.font.weight = 700);
    let question = note(words::get("SearchAsk")).margin(edges(0.0, 0.0, 22.0, 0.0));
    let (yes, no) = (answer.clone(), answer);
    let refuse: Act = Rc::new(move || no(SearchPermission::Deny));
    let buttons = yes_or_no(words::get("SearchOnce"), "SearchOnce", move || yes(SearchPermission::Once), refuse.clone());
    PanelView::new(words::get("SearchAsk"), column(0.0, [question, exact, buttons]), Some(refuse))
}

/// `question` may quote a name from the screen, so it is shown word for word.
pub fn confirm(question: &str, answer: impl Fn(bool) + 'static) -> PanelView {
    let answer = Rc::new(answer);
    let said = note("").margin(edges(0.0, 0.0, 22.0, 12.0));
    set_plain(&said, &plain(question));
    let (yes, no) = (answer.clone(), answer);
    let refuse: Act = Rc::new(move || no(false));
    let buttons = yes_or_no(words::get("Yes"), "Yes", move || yes(true), refuse.clone());
    PanelView::new(&plain(question), column(0.0, [said, buttons]), Some(refuse))
}

/// Before a picture of the screen goes to another company: that very picture, and every word sent with it. A picture that cannot be shown
/// cannot be agreed to either.
pub fn send_picture(picture: &Screenshot, prompt: &str, answer: impl Fn(bool) + 'static) -> PanelView {
    let answer = Rc::new(answer);
    let (yes, no) = (answer.clone(), answer);
    let refuse: Act = Rc::new(move || no(false));
    let Ok(shown) = Image::decode(&picture.png, None) else {
        let broken = words::get("PictureNotShown");
        return PanelView::new(broken, note(broken), Some(refuse));
    };
    let shown = image(shown).max_height(220.0).across(Place::Start).margin(below(10.0)).id("PictureToSend");
    let question = note(words::get("PictureAsk")).margin(edges(0.0, 0.0, 22.0, 8.0));
    let said = text("", SlipKind::None, 13.0).id("PromptToSend");
    set_plain(&said, &plain(prompt));
    let buttons = yes_or_no(words::get("Send"), "SendPicture", move || yes(true), refuse.clone()).margin(above(8.0));
    let content = column(0.0, [question, with_footer(column(0.0, [shown, said]), buttons, 0.0)]);
    PanelView::new(words::get("PictureAsk"), content, Some(refuse))
}

/// The changed area as it is now. Holding the picture, with the pointer or Space, shows it as it was.
pub fn compare(before: &Screenshot, after: &Screenshot, undo: Act, close: Act) -> PanelView {
    let undo = PaperButton::new(Look::Main, words::get("Undo"), move || undo()).id("Undo").el;
    let (Ok(before), Ok(after)) = (Image::decode(&before.png, None), Image::decode(&after.png, None)) else {
        let broken = note(words::get("CompareBroken")).margin(edges(0.0, 0.0, 22.0, 12.0));
        return PanelView::new(words::get("Compare"), column(0.0, [broken, undo]), Some(close));
    };
    let picture = FlipPicture::new(before, after).el.margin(edges(0.0, 18.0, 0.0, 10.0)).id("ComparePicture");
    let hint = text(words::get("CompareHint"), SlipKind::Wide, 12.5).margin(below(12.0));
    let panel = PanelView::new(words::get("Compare"), column(0.0, [picture, hint, undo]), Some(close));
    // As wide as the picture needs, so a small change stays big enough to see, and no wider than the island can grow.
    panel.el.set_max(Size::new(ISLAND_MOST, f64::INFINITY));
    panel
}

pub fn generated(made: &GeneratedImage, answer: impl Fn(ImageChoice) + 'static) -> PanelView {
    let answer = Rc::new(answer);
    let choose = |choice| {
        let answer = answer.clone();
        move || answer(choice)
    };
    let picture = Image::decode(&made.png, None).ok();
    let is_broken = picture.is_none();
    let shown = picture.map(|p| image(p).max_height(300.0).across(Place::Start).margin(edges(0.0, 18.0, 0.0, 12.0)));
    let shown = shown.unwrap_or_else(|| note(words::get("ImageBroken")).margin(edges(0.0, 0.0, 22.0, 12.0)));
    let keep = PaperButton::new(Look::Main, words::get("UseImage"), choose(ImageChoice::Use)).id("UseImage").margin(0.0, 0.0, 12.0, 0.0);
    keep.el.show(!is_broken);
    let again = if is_broken { Look::Main } else { Look::Quiet };
    let again = PaperButton::new(again, words::get("TryAgain"), choose(ImageChoice::TryAgain)).id("TryAgain");
    let price = made.cost_usd.map(|cost| {
        // Two decimals, and a third only when it says something.
        let price = format!("{cost:.3}");
        let price = format!("${}", price.strip_suffix('0').unwrap_or(&price));
        fuse_ui::text(spec(&price, ink::body(12.0), false)).ink(Some(ink::SOFT)).margin(edges(14.0, 0.0, 0.0, 0.0)).down(Place::Center)
    });
    let row = wrap(Size::default(), [keep.el, again.el].into_iter().chain(price));
    PanelView::new(words::get("ImageResult"), column(0.0, [shown, row]), Some(Rc::new(choose(ImageChoice::Discard))))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardTool {
    Select,
    Pen,
    Arrow,
    Text,
}

/// The board's tools.
pub struct BoardPanel {
    pub panel: Rc<PanelView>,
    pub use_it: PaperButton,
    /// Shows only when there is something to undo.
    pub undo: PaperButton,
    message: El,
}

impl BoardPanel {
    /// `eyes`: shown at the end of the row below the tools: beside them, its words would take the keys' room.
    pub fn new(choose: impl Fn(BoardTool) + 'static, use_it: Act, undo: Act, escape: Act, close: Act, eyes: Option<&EyesButton>) -> Self {
        let choose = Rc::new(choose);
        let hint = note(words::get("BoardHint")).margin(edges(0.0, 0.0, 22.0, 0.0));
        let key = |tool: BoardTool| {
            let choose = choose.clone();
            Keycap::new(words::get(&format!("Board{tool:?}")), tool == BoardTool::Select, move || choose(tool)).id(&format!("Tool{tool:?}"))
        };
        let tools = [BoardTool::Select, BoardTool::Pen, BoardTool::Arrow, BoardTool::Text].map(key);
        let tools = key_tray(words::get("BoardTools"), 4, tools).margin(above(12.0));
        let message = text("", SlipKind::None, 12.5).role(Role::Status).margin(above(10.0));
        message.show(false);
        let use_it = PaperButton::new(Look::Main, words::get("BoardUse"), move || use_it()).id("BoardUse").margin(0.0, 0.0, 12.0, 0.0);
        let undo = PaperButton::new(Look::Quiet, words::get("Undo"), move || undo()).id("BoardUndo");
        undo.el.set_visibility(Visibility::Hidden);
        let own = wrap(Size::default(), [use_it.el.clone(), undo.el.clone()]);
        let eyes = eyes.map(|e| e.el.clone().slot((1, 0)));
        let actions = grid(&[Track::Share(1.0), Track::Auto], &[], [own].into_iter().chain(eyes)).margin(above(14.0));
        let content = column(0.0, [hint, tools, message.clone(), actions]);
        let panel = Rc::new(PanelView::new(words::get("BoardTools"), content, Some(close)).escaped(escape).width(430.0));
        Self { panel, use_it, undo, message }
    }
    pub fn tell(&self, said: Option<&str>) {
        set_plain(&self.message, said.unwrap_or_default());
        self.message.show(said.is_some());
    }
}

/// How Fuse stands, one line per check, with no title. Lines that can be fixed act when clicked; two buttons below.
pub fn diagnostics(rows: &[DiagnosticRow], act: impl Fn(&str) + 'static, copy_report: Act, open_log: Act, close: Act) -> PanelView {
    let act = Rc::new(act);
    let line = |row: &DiagnosticRow| {
        let act = row.action_id.clone().map(|id| {
            let act = act.clone();
            Rc::new(move || act(&id)) as Act
        });
        let mut id = row.id.clone();
        if let Some(first) = id.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        diagnostic_line(row, act).id(&format!("Diagnostic{id}"))
    };
    let copy = PaperButton::new(Look::Main, words::get("CopyReport"), move || copy_report()).id("CopyReport").el;
    let log = PaperButton::new(Look::Quiet, words::get("OpenLog"), move || open_log()).id("OpenLog").down(Place::Center);
    let buttons = row(16.0, [copy.clone(), log.el]).margin(above(14.0));
    let content = with_footer(column(6.0, rows.iter().map(line)), buttons, 24.0);
    let mut panel = PanelView::new(words::get("Diagnostics"), content, Some(close));
    panel.first_focus = Some(copy);
    panel
}

pub fn error(message: &str, undo: Option<Act>, close: Act) -> PanelView {
    let said = note(message).role(Role::Status).margin(edges(0.0, 0.0, 18.0, 0.0));
    let undo = undo.map(|undo| PaperButton::new(Look::Main, words::get("Undo"), move || undo()).id("Undo").el);
    let panel = PanelView::new(words::get("Error"), column(8.0, [said].into_iter().chain(undo)), Some(close.clone()));
    // Read, then gone.
    closes_when_clicked(panel, close)
}

/// The action stays in view while a long list above it scrolls.
pub fn with_footer(list: El, button: El, right: f64) -> El {
    let scroll = scroll(BAR, padded(edges(8.0, 4.0, 8.0 + right, 8.0), list)).max_height(360.0);
    column(0.0, [scroll.margin(edges(-8.0, -4.0, -8.0, -8.0)), button])
}

#[cfg(test)]
mod tests;

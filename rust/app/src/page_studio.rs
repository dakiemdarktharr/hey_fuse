use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

use fuse_contracts::*;
use fuse_free_style::{FreeStyleEnd, FreeStyleJob, FreeStyleResult};
use regex::Regex;

use crate::conductor::{Parts, SORRY, read_picture};
use crate::jobs::{End, Job, Turn, attempt};
use crate::usage::Fact;
use crate::win;

const GAP: i32 = 160;
const READ_BUDGET: Duration = Duration::from_millis(800);

/// FreeStyle: the real mouse and keyboard. Takes the job, where to say what happens, and how to ask.
pub type Work = Box<
    dyn Fn(&FreeStyleJob, &mut dyn FnMut(&str), &mut dyn FnMut(&str, &Cancel) -> Outcome<bool>, &Cancel) -> Outcome<FreeStyleResult>
        + Send
        + Sync,
>;

type FromSvg<T> = Box<dyn Fn(&str) -> Outcome<T> + Send + Sync>;

pub struct StudioParts {
    pub designer: Arc<dyn PageDesigner>,
    pub ideas: Arc<dyn IdeasWindow>,
    pub work: Work,
    /// A page as a PNG.
    pub render: FromSvg<Png>,
    /// Puts Fuse's own artwork where a page leaves room for it.
    pub fill_in: FromSvg<String>,
    /// Puts Fuse's own windows, such as Settings, out of the way of the page it is about to work on.
    pub step_aside: Box<dyn Fn() + Send + Sync>,
    /// How long a wink or a surprise stays on Tia's face.
    pub face_stays: Duration,
    pub look_again: Duration,
    /// How long Fuse waits for a Figma file to come to the front, sign-in included.
    pub canvas_patience: Duration,
}

impl StudioParts {
    pub const FACE_STAYS: Duration = Duration::from_millis(1800);
    pub const LOOK_AGAIN: Duration = Duration::from_secs(1);
    pub const CANVAS_PATIENCE: Duration = Duration::from_secs(3 * 60);
}

/// One page from the first wish to the finished design in Figma: ideas, the direction the user picks, the page, and their notes on it.
/// Its long work runs beside the conductor's jobs, so the user can say something about the page while it is being made.
pub struct PageStudio {
    me: Weak<Self>,
    parts: Arc<Parts>,
    turn: Turn,
    /// The work reads it when it starts a step.
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// None while no page is being designed.
    brief: Option<PageBrief>,
    direction: Option<PageDirection>,
    /// With the places for Fuse's artwork still open, so a later change keeps them.
    page: Option<PageDesign>,
    notes: Vec<String>,
    circled: Option<Screenshot>,
    wants_fuse: bool,
    is_placed: bool,
    /// This version was begun in Figma and not finished, so it may stand on the canvas already.
    is_begun: bool,
    placed: u32,
}

#[derive(Clone, Copy)]
enum Step {
    Ideas,
    Draw,
    Revise,
    Place,
}

impl Step {
    /// As the C# version counted them.
    fn name(self) -> &'static str {
        match self {
            Self::Ideas => "ideas_async",
            Self::Draw => "draw_async",
            Self::Revise => "revise_async",
            Self::Place => "place_async",
        }
    }
}

impl PageStudio {
    pub fn new(parts: Arc<Parts>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self { me: me.clone(), parts, turn: Turn::default(), state: Mutex::default() })
    }

    fn with(&self) -> &StudioParts {
        &self.parts.studio
    }

    /// The newest long work.
    pub fn work(&self) -> Job {
        self.turn.job()
    }
    pub fn is_working(&self) -> bool {
        !self.work().is_done()
    }
    pub fn ideas_bounds(&self) -> Option<PixelRect> {
        self.with().ideas.bounds()
    }
    pub fn pick_idea(&self, region: PixelRect) {
        self.with().ideas.pick(region);
    }

    pub fn on_ideas(&self, event: IdeasEvent) {
        match event {
            IdeasEvent::Chosen(direction) => self.choose(direction),
            IdeasEvent::Dismissed => self.forget(),
        }
    }

    /// A loop on a page Fuse made is a place for a note, not a design to review.
    pub fn wants_note(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<bool> {
        let has_page = self.state.lock().unwrap().page.is_some();
        Ok(has_page && self.app_at(at, cancel)? == DesignApp::FigmaWeb)
    }

    /// Takes what the user said when it is about designing a page. False leaves it to the rest of Fuse.
    pub fn take(&self, said: &str, at: PixelPoint, region: Option<PixelRect>, pictures: &[PathBuf], cancel: &Cancel) -> Outcome<bool> {
        let said = said.trim();
        if said.is_empty() {
            return Ok(false);
        }
        let words = win::normalize(said, false).to_lowercase();
        let (is_live, has_page, has_direction) = {
            let state = self.state.lock().unwrap();
            (state.brief.is_some(), state.page.is_some(), state.direction.is_some())
        };

        let question = is_question(&words);
        let addition = ADDS_FUSE.find(&words);
        let declines_fuse = is_live && addition.is_some_and(|m| REFUSES.is_match(&words[..m.start()]));
        if is_live {
            if words.chars().count() < 80 && SLOP.is_match(&words) && REFUSES.is_match(&words) && !declines_fuse {
                self.add_guideline(said);
                self.face(MascotMood::Wink, "Slop? Not on my watch.", cancel)?;
                return Ok(true);
            }
            // A refusal is a guideline or a revision in its own words. It also cancels a pending addition.
            if declines_fuse {
                self.state.lock().unwrap().wants_fuse = false;
            } else if addition.is_some() && !question {
                self.state.lock().unwrap().wants_fuse = true;
                let reply = if has_page { "Me? On the page? Give me a moment." } else { "Me? On the page? I'll be on it." };
                self.face(MascotMood::Surprised, reply, cancel)?;
                if has_page {
                    self.begin(Step::Revise);
                }
                return Ok(true);
            }
            if GO_ON.is_match(&words) && has_page && !self.state.lock().unwrap().is_placed && !self.is_working() {
                self.begin(Step::Place);
                return Ok(true);
            }
        }

        if !declines_fuse && question {
            return Ok(false);
        }
        // In PowerPoint and Blender Fuse edits the open document itself.
        let follows = FOLLOWS.is_match(&words) && !matches!(self.app_at(at, cancel)?, DesignApp::PowerPoint | DesignApp::Blender);
        if region.is_none() && NEW_PAGE.is_match(&words) && !EXISTING.is_match(&words) || follows && !has_page {
            let mut picture = pictures.first().map(|file| read_picture(file).map(Png::from)).transpose()?;
            if picture.is_none() && follows {
                let Some(shown) = self.shown(region, cancel)? else { return Ok(false) };
                picture = Some(shown.png);
            }
            self.reset(Some(PageBrief { request: said.into(), ..Default::default() }));
            match picture {
                Some(png) => self.choose(PageDirection { like: Reference::Picture { png, is_theirs: true }, wishes: vec![] }),
                None => self.open_ideas(at),
            }
            return Ok(true);
        }
        if region.is_none() && pictures.is_empty() && WANTS_IDEAS.is_match(&words) {
            // Such as "design ideas for this": what "this" is, only the screen says.
            let open = self.shown(None, cancel)?.map(|shown| shown.png);
            self.reset(Some(PageBrief { request: said.into(), guidelines: vec![], open }));
            self.open_ideas(at);
            return Ok(true);
        }
        if !is_live {
            return Ok(false);
        }

        if !has_page {
            // Only while the ideas are open or the page is being drawn is anything said about the page.
            if !self.is_working() && self.ideas_bounds().is_none() {
                return Ok(false);
            }
            self.add_guideline(said);
            self.say("Got it.");
            if has_direction {
                self.begin(Step::Draw);
            }
            return Ok(true);
        }
        if self.app_at(at, cancel)? != DesignApp::FigmaWeb {
            return Ok(false);
        }
        let circled = if region.is_some() { self.shown(region, cancel)? } else { None };
        {
            let mut state = self.state.lock().unwrap();
            // Notes the running work had not finished yet are done together with this one.
            state.notes.push(said.into());
            if circled.is_some() {
                state.circled = circled;
            }
        }
        self.begin(Step::Revise);
        Ok(true)
    }

    fn add_guideline(&self, said: &str) {
        if let Some(brief) = &mut self.state.lock().unwrap().brief {
            brief.guidelines.push(said.into());
        }
    }

    fn say(&self, words: &str) {
        self.parts.overlay.begin_reply();
        self.parts.overlay.append_reply(words);
    }

    fn face(&self, mood: MascotMood, words: &str, cancel: &Cancel) -> Outcome<()> {
        self.say(words);
        self.parts.overlay.set_mood(mood);
        cancel.sleep(self.with().face_stays)
    }

    fn reset(&self, brief: Option<PageBrief>) {
        self.stop();
        *self.state.lock().unwrap() = State { brief, ..Default::default() };
    }

    /// The user closed the ideas or started over.
    pub fn forget(&self) {
        self.reset(None);
        self.with().ideas.close();
    }

    pub fn stop(&self) {
        self.turn.cancel();
    }

    pub fn close(&self) {
        self.turn.close();
    }

    fn choose(&self, direction: PageDirection) {
        let from = match &direction.like {
            Reference::Layout(_) => "layout",
            Reference::Picture { is_theirs: true, .. } => "own_picture",
            Reference::Picture { .. } => "site",
        };
        let wishes = direction.wishes.len();
        {
            let mut state = self.state.lock().unwrap();
            let Some(brief) = &mut state.brief else { return };
            brief.guidelines.extend(direction.wishes.iter().cloned());
            (state.direction, state.page) = (Some(direction), None);
        }
        (self.parts.track)("page_direction", &[("from", from.into()), ("wishes", wishes.into())]);
        self.begin(Step::Draw);
    }

    /// Starts long work and ends the work before it.
    fn begin(&self, step: Step) {
        let Some(me) = self.me.upgrade() else { return };
        self.turn.start(move |cancel| me.run(step, cancel));
    }

    fn run(&self, step: Step, cancel: &Cancel) {
        let started = Instant::now();
        let overlay = &self.parts.overlay;
        let end = attempt(cancel, SORRY, || {
            overlay.set_mood(MascotMood::Thinking);
            match step {
                Step::Ideas => self.find_ideas(cancel),
                Step::Draw => self.draw(cancel),
                Step::Revise => self.revise(cancel),
                Step::Place => self.place(cancel).map(|_| ()),
            }
        });
        let outcome = match end {
            End::Done => {
                overlay.set_mood(MascotMood::Happy);
                "ok"
            }
            End::CalledOff => {
                overlay.set_mood(MascotMood::Idle);
                "cancelled"
            }
            End::Failed { said, log } => {
                (self.parts.log)(&log);
                overlay.show_error(&said);
                overlay.set_mood(MascotMood::Confused);
                "failed"
            }
        };
        overlay.show_progress(None, None);
        (self.parts.track)("page_work", &[("step", step.name().into()), ("ms", started.into()), ("outcome", outcome.into())]);
    }

    // ---- The steps

    fn open_ideas(&self, at: PixelPoint) {
        self.with().ideas.open(at);
        self.begin(Step::Ideas);
    }

    fn find_ideas(&self, cancel: &Cancel) -> Outcome<()> {
        let ideas = &self.with().ideas;
        let end = self.with().designer.ideas(&self.brief()?, cancel, &mut |idea| match idea {
            _ if cancel.is_cancelled() => {}
            PageIdea::Search(query) => ideas.search(&query),
            PageIdea::Layout(layout) => ideas.add_layout(layout),
        });
        cancel.check()?;
        let problem = match end {
            Ok(()) => None,
            Err(Fail::Cancelled) => return Err(Fail::Cancelled),
            // The sites and a pasted picture still work.
            Err(Fail::Because { message, detail }) => {
                (self.parts.log)(&format!("{message} ({detail})"));
                Some(message)
            }
        };
        ideas.end_layouts(problem.as_deref());
        Ok(())
    }

    fn brief(&self) -> Outcome<PageBrief> {
        // It is gone only when the user started over, which also called this work off.
        self.state.lock().unwrap().brief.clone().ok_or(Fail::Cancelled)
    }

    fn draw(&self, cancel: &Cancel) -> Outcome<()> {
        let with = self.with();
        let direction = self.state.lock().unwrap().direction.clone().ok_or(Fail::Cancelled)?;
        self.parts.overlay.show_progress(Some("Designing your page…"), None);
        let mut page = with.designer.draw(&self.brief()?, &direction, cancel)?;
        if matches!(direction.like, Reference::Picture { .. }) {
            self.parts.overlay.show_progress(Some("Comparing it with the design you picked…"), None);
            let change = PageChange {
                brief: self.brief()?,
                current_png: (with.render)(&page.svg)?,
                current: page.clone(),
                notes: vec![],
                circled: None,
                reference: Some(direction),
                add_fuse: false,
            };
            match with.designer.revise(&change, cancel) {
                Ok(better) => page = better,
                Err(Fail::Cancelled) => return Err(Fail::Cancelled),
                // The first drawing is whole; it only was not improved.
                Err(e) => (self.parts.log)(&e.to_string()),
            }
        }
        let wants_fuse = {
            let mut state = self.state.lock().unwrap();
            cancel.check()?;
            (state.page, state.is_placed, state.is_begun) = (Some(page), false, false);
            state.wants_fuse
        };
        if wants_fuse { self.revise(cancel) } else { self.place(cancel).map(|_| ()) }
    }

    fn revise(&self, cancel: &Cancel) -> Outcome<()> {
        let with = self.with();
        let (page, notes, circled, wants_fuse) = {
            let state = self.state.lock().unwrap();
            (state.page.clone().ok_or(Fail::Cancelled)?, state.notes.clone(), state.circled.clone(), state.wants_fuse)
        };
        let doing = if wants_fuse { "Finding my place on the page…" } else { "Changing the page…" };
        self.parts.overlay.show_progress(Some(doing), None);
        let noted = notes.len();
        let change = PageChange {
            brief: self.brief()?,
            current_png: (with.render)(&(with.fill_in)(&page.svg)?)?,
            current: page,
            notes,
            circled,
            reference: None,
            add_fuse: wants_fuse,
        };
        let changed = with.designer.revise(&change, cancel)?;
        {
            let mut state = self.state.lock().unwrap();
            cancel.check()?;
            state.notes.drain(..noted);
            (state.page, state.circled) = (Some(changed), None);
            (state.wants_fuse, state.is_placed, state.is_begun) = (false, false, false);
        }
        if self.place(cancel)? && wants_fuse {
            self.parts.overlay.append_reply("\nSo, did I give you an outcome that isn't slop?");
        }
        Ok(())
    }

    /// Puts the newest version on the Figma canvas, beside the ones before it, and checks it there.
    fn place(&self, cancel: &Cancel) -> Outcome<bool> {
        let (with, overlay) = (self.with(), &self.parts.overlay);
        let (page, placed) = {
            let state = self.state.lock().unwrap();
            (state.page.clone().ok_or(Fail::Cancelled)?, state.placed)
        };
        (with.step_aside)();
        let at = self.canvas(placed == 0, cancel)?;
        overlay.show_progress(Some("Building it in Figma. Move the mouse to stop me…"), None);
        let svg = (with.fill_in)(&page.svg)?;
        let is_begun = std::mem::replace(&mut self.state.lock().unwrap().is_begun, true);
        let job = FreeStyleJob {
            goal: goal(&page, placed, is_begun),
            at,
            target: Some((with.render)(&svg)?),
            paste: Some(svg),
            stays_on: Some(DesignApp::FigmaWeb),
        };
        let mut say = |words: &str| overlay.show_progress(Some(words), None);
        let mut ask = |question: &str, cancel: &Cancel| overlay.confirm(question, cancel);
        let result = (with.work)(&job, &mut say, &mut ask, cancel)?;
        (self.parts.track)(
            "freestyle",
            &[("end", Fact::name(&result.end)), ("turns", result.turns.into()), ("actions", result.actions.into())],
        );
        overlay.show_progress(None, None);
        match result.end {
            FreeStyleEnd::Done => {
                {
                    let mut state = self.state.lock().unwrap();
                    (state.is_placed, state.is_begun, state.placed) = (true, false, placed + 1);
                }
                let summary = page.summary.trim_end_matches('.');
                let summary = if summary.is_empty() { String::new() } else { format!("{summary}. ") };
                self.say(&format!("{summary}Circle anything you want changed."));
                return Ok(true);
            }
            FreeStyleEnd::TookOver => self.say("You took over, so I let go. Say \"go on\" and I'll finish it."),
            FreeStyleEnd::Stuck => self.say(&format!("I couldn't finish it in Figma: {} Then say \"go on\".", result.text)),
        }
        Ok(false)
    }

    fn canvas(&self, is_first: bool, cancel: &Cancel) -> Outcome<PixelPoint> {
        let started = Instant::now();
        let mut is_opened = false;
        loop {
            if let Some(window) = (self.parts.active_window)()
                && self.app_at(window.center(), cancel)? == DesignApp::FigmaWeb
            {
                return Ok(window.center());
            }
            if started.elapsed() > self.with().canvas_patience {
                return Err(Fail::new(
                    "No Figma file came to the front, so the page isn't placed yet. Open one, then say \"go on\".",
                    "Waited for Figma in vain",
                ));
            }
            if !is_opened {
                is_opened = true;
                // Later versions belong beside the first, in the file the user has.
                if is_first {
                    (self.parts.open_page)("https://figma.new/")?;
                }
                let doing =
                    if is_first { "Opening a new Figma file. Sign in if it asks…" } else { "Bring your Figma file to the front…" };
                self.parts.overlay.show_progress(Some(doing), None);
            }
            cancel.sleep(self.with().look_again)?;
        }
    }

    fn app_at(&self, at: PixelPoint, cancel: &Cancel) -> Outcome<DesignApp> {
        Ok(self.parts.reader.read(at, READ_BUDGET, cancel)?.0.app)
    }

    /// The circled part of the screen, or else only the window the user works in. None when there is none.
    fn shown(&self, region: Option<PixelRect>, cancel: &Cancel) -> Outcome<Option<Screenshot>> {
        if let Some(part) = region {
            return self.parts.circled(part.center(), part, cancel).map(Some);
        }
        match (self.parts.active_handle)() {
            0 => Ok(None),
            window => self.parts.capture.capture_window(window, cancel).map(Some),
        }
    }
}

fn goal(page: &PageDesign, placed: u32, is_begun: bool) -> String {
    let (width, height) = (page.width, page.height);
    let again = if is_begun {
        " An earlier try was cut short: if this same page already stands whole on the canvas, do not paste again, click it to select it and \
         go on."
    } else {
        ""
    };
    let where_to = if placed == 0 {
        format!(
            "Leave everything already on the canvas as it is. If there is something, set the new frame's X in the right panel so that it \
             stands {GAP} to the right of it; on an empty canvas set X 0 and Y 0."
        )
    } else {
        format!(
            "This is version {}. Earlier versions stay as they are: set the new frame's X in the right panel to {GAP} more than the right \
             edge of the version before it, and Y the same as that version. If X and Y of that version are not known, click it to read \
             them, then select the new frame again.",
            placed + 1
        )
    };
    format!(
        "Put the finished page Fuse holds on the canvas of this Figma design file and check it.\n\
         1. If Figma shows its start page, a sign-in page or a dialog instead of a design file with a canvas, close a dialog; for the \
         others write stuck and say what to do.\n\
         2. Click an empty part of the canvas, then paste. It arrives as one selected frame, {width} wide and {height} high.{again}\n\
         3. {where_to}\n   \
         If a window lies over the right panel or its fields do not react, press shift+1 to see everything on the canvas, then drag the \
         frame by its name label until it stands just right of the last one with their top edges level. Look again and correct it once if \
         it is higher, lower or on top of something. An exact number is no reason to write stuck.\n\
         4. With the new frame selected press shift+2 so all of it is visible, then compare it with the target. Correct what is clearly \
         off: text cut off, overlapping or on the wrong place. Another font than in the target is fine.\n\
         Never delete, rename or change anything that was there before. Done when the page stands whole on the canvas and looks like the \
         target."
    )
}

// ---- What was said

fn is_question(words: &str) -> bool {
    !ASKS_FUSE_TO.is_match(words) && (words.ends_with('?') || ASKS_ABOUT.is_match(words))
}

macro_rules! words {
    ($($name:ident = $pattern:literal;)+) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());)+
    };
}

words! {
    SLOP = r"\bslop+(py)?\b|\b(look|feel|sound)s? (like )?ai\b|\bai[- ](made|generated|looking)\b";
    REFUSES = r"\b(do ?n'?o?t|don’t|not|no|never|avoid|without|đừng|không|chớ)\b";
    ADDS_FUSE = r"\b(add|put|place|include|feature|show) (yourself|you|fuse|tia|your (own )?(logo|mascot|brand\w*|name))\b|\b(it'?s|this is|it is) your (own )?(web)?(site|page)\b|\b(thêm|cho|đưa) (cả )?(bạn|fuse|mascot|logo của bạn)\b|\b(web|trang)( web)? (này )?(là )?của bạn\b";
    GO_ON = r"^(ok(ay)?,? )?(go on|continue|carry on|resume|finish( it)?|keep going|place it|tiếp( tục)?( đi)?|làm tiếp( đi)?)\W*$";
    NEW_PAGE = r"\b(need|want|make|design|create|build|give|draw|sketch|help|cần|muốn|làm|thiết kế|tạo|vẽ|dựng)\b.{0,50}?\b(landing( ?page)?|home ?page|web ?(site|page)|one-?pager|trang (đích|web|chủ)|web)\b";
    EXISTING = r"\b(this|that|my|our|current|existing|the) (\w+ )?(landing( ?page)?|home ?page|web ?(site|page))\b|\b(landing( page)?|trang( web| chủ| đích)?|web(site)?) (này|đó|hiện tại|của (tôi|mình))\b";
    WANTS_IDEAS = r"\b(design ideas?|inspiration|design directions?|ý tưởng (design|thiết kế)|cảm hứng)\b|\blên ý tưởng\b";
    FOLLOWS = r"\b(follow|recreate|re-create|copy|replicate|reproduce|match|build|make|làm theo|làm giống|dựng theo|dựng lại theo|vẽ lại|giống)\b.{0,30}?\b(this|that|these)( \w+)? (design|layout|page|site|website|mockup|screenshot|picture|image)\b|\b(làm theo|làm giống|dựng( lại)? theo|vẽ lại|giống( như)?)\b.{0,20}?\b(design|thiết kế|mẫu|trang|ảnh|hình|web)\b";
    ASKS_FUSE_TO = r"^(can|could|would|will|please|pls) (you )?\b";
    ASKS_ABOUT = r"^(what|why|how|which|who|where|when|is|are|does|do|did|tại sao|vì sao|sao|cái gì|làm sao|thế nào|bao nhiêu)\b";
}

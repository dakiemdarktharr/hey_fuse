//! One open presentation window. Everything here must run inside a [`com::Apartment`](crate::win::com::Apartment).

use std::collections::{HashMap, HashSet};

use fuse_contracts::Fail;
use windows::Win32::Foundation::RPC_E_DISCONNECTED;
use windows::core::HRESULT;

use crate::PictureShelf;
use crate::actions::{CheckedStep, NONE};
use crate::win::com::{self, Com, ComError};
use crate::win::{self, utf16_length};

pub const PROCESS_NAME: &str = "POWERPNT";
/// Office's own true and false.
const TRUE: i32 = -1;
const FALSE: i32 = 0;
const GROUP_SHAPE: i32 = 6;
const UNDO_CONTROL: i32 = 128;
const MAX_SHAPES: usize = 150;
const MAX_TEXT: usize = 600;

/// What Windows says when the program behind an object has ended.
const GONE: [HRESULT; 3] = [HRESULT(0x800706BA_u32 as i32), RPC_E_DISCONNECTED, HRESULT(0x800706BE_u32 as i32)]; // no server, gone, call failed

pub enum Trouble {
    /// Already said in words for the user.
    Said(Fail),
    /// PowerPoint refused a call.
    Office(ComError),
}

impl From<Fail> for Trouble {
    fn from(fail: Fail) -> Self {
        Self::Said(fail)
    }
}
impl From<ComError> for Trouble {
    fn from(error: ComError) -> Self {
        Self::Office(error)
    }
}

type Done<T = ()> = Result<T, Trouble>;

/// How to reach PowerPoint. Tests put a stand-in here.
pub struct Host {
    pub connect: Box<dyn Fn() -> Done<Option<Com>> + Send + Sync>,
    pub is_running: Box<dyn Fn() -> bool + Send + Sync>,
}

impl Host {
    pub fn real() -> Self {
        Self { connect: Box::new(connect), is_running: Box::new(|| !win::processes_named(PROCESS_NAME).is_empty()) }
    }
}

/// Joins the running PowerPoint. Never starts one, and never accepts WPS, which can answer to PowerPoint's name.
fn connect() -> Done<Option<Com>> {
    let open = win::processes_named(PROCESS_NAME);
    let Some(class) = com::class_of("PowerPoint.Application").filter(|_| !open.is_empty()) else { return Ok(None) };
    // PowerPoint only announces itself after losing focus once. It is single-instance, so creating joins it.
    let running = Com::running(&class);
    let is_joined = running.is_some();
    let app = running.map_or_else(|| Com::create(&class), Ok)?;
    if app.text("Name")? != "Microsoft PowerPoint" {
        return Ok(None);
    }
    // If the user closed PowerPoint just now, creating started a new one without a window. Nobody else can be using that one yet.
    let is_new = || !win::processes_named(PROCESS_NAME).iter().any(|id| open.contains(id));
    if !is_joined && is_new() && app.int("Presentations.Count")? == 0 {
        app.call("Quit", [])?;
        return Ok(None);
    }
    Ok(Some(app))
}

pub fn is_open(host: &Host) -> Done<bool> {
    Ok(match (host.connect)()? {
        Some(app) => app.int("Windows.Count")? > 0,
        None => false,
    })
}

pub struct Session<'a> {
    host: &'a Host,
    pictures: &'a PictureShelf,
    app: Com,
    window: Com,
    presentation: Com,
    slide: Com,
    /// What the plan added and named, by slide. Another shape there may have had that name before.
    named: HashMap<(i32, String), i32>,
    /// The full path, or a name like "Presentation1" before the first save. Changes when the user saves elsewhere.
    pub file: String,
}

impl<'a> Session<'a> {
    pub fn open_active(host: &'a Host, pictures: &'a PictureShelf) -> Done<Self> {
        let app = match (host.connect)()? {
            Some(app) if app.int("Windows.Count")? > 0 => app,
            _ => {
                return Err(Fail::new(
                    "No presentation is open for editing. If yours is in Protected View, choose Enable Editing.",
                    "PowerPoint has no document window.",
                )
                .into());
            }
        };
        let window = app.object("ActiveWindow")?;
        Self::new(host, pictures, app, window, None)
    }

    pub fn find(host: &'a Host, file: &str, slide: Option<i32>, pictures: &'a PictureShelf) -> Done<Option<Self>> {
        let Some(app) = (host.connect)()? else { return Ok(None) };
        match window_of(&app, file)? {
            Some(window) => Self::new(host, pictures, app, window, slide).map(Some),
            None => Ok(None),
        }
    }

    fn new(host: &'a Host, pictures: &'a PictureShelf, app: Com, window: Com, slide: Option<i32>) -> Done<Self> {
        let presentation = window.object("Presentation")?;
        let file = presentation.text("FullName")?;
        if presentation.is("Final")? {
            return Err(Fail::new(
                "This presentation is marked as final. Choose Edit Anyway in PowerPoint, then try again.",
                "Presentation.Final is set.",
            )
            .into());
        }
        if presentation.int("Slides.Count")? == 0 {
            return Err(Fail::new("This presentation has no slides. Add one, then try again.", "No slides.").into());
        }
        let slide = match slide {
            Some(id) => slide_with_id(&presentation, id)?,
            None => window
                .object("View.Slide")
                .map_err(|e| Fail::new("Fuse can't tell which slide to change. Open it in Normal view, then try again.", e.to_string()))?,
        };
        Ok(Self { host, pictures, app, window, presentation, slide, named: HashMap::new(), file })
    }

    pub fn slide_id(&self) -> Done<i32> {
        Ok(self.slide.int("SlideID")?)
    }

    /// The user closed this presentation, or PowerPoint is gone. Never starts PowerPoint.
    pub fn is_closed(&self) -> bool {
        if !(self.host.is_running)() {
            return true;
        }
        match window_of(&self.app, &self.file) {
            Ok(window) => window.is_none(),
            // Anything else means it is busy, such as with a dialog.
            Err(e) => GONE.contains(&e.code),
        }
    }

    // Undo

    /// Starts a new entry in PowerPoint's undo list. Everything until the next call becomes one Ctrl+Z.
    pub fn cut_undo_entry(&self) -> Done {
        self.app.call("StartNewUndoEntry", [])?;
        Ok(())
    }

    /// Makes this presentation the active one inside PowerPoint, because the undo list shown belongs to that one.
    pub fn activate(&self) -> Done {
        if self.app.text("ActiveWindow.Presentation.FullName")? != self.file {
            self.window.call("Activate", [])?;
        }
        Ok(())
    }

    /// The labels in PowerPoint's undo list, newest first.
    pub fn undo_list(&self) -> Done<Vec<String>> {
        let bars = self.app.object("CommandBars")?;
        if !bars.call("GetEnabledMso", ["Undo".into()])?.bool()? {
            return Ok(vec![]);
        }
        let control = bars.call("FindControl", [com::missing(), UNDO_CONTROL.into()])?.object()?;
        (1..=control.int("ListCount")?).map(|i| Ok(control.call("List", [i.into()])?.text()?)).collect()
    }

    pub fn press_undo(&self) -> Done {
        self.app.call("CommandBars.ExecuteMso", ["Undo".into()])?;
        Ok(())
    }

    pub fn slide_ids(&self) -> Done<Vec<i32>> {
        let count = self.presentation.int("Slides.Count")?;
        (1..=count).map(|i| Ok(self.presentation.item("Slides", i)?.int("SlideID")?)).collect()
    }

    /// Everything Fuse can change on a slide, to notice later changes and to prove that an undo worked.
    pub fn fingerprint(&self, slide_id: i32) -> Done<String> {
        let slide = slide_with_id(&self.presentation, slide_id)?;
        let mut look = Look(String::new());
        look.add(&slide, &["CustomLayout.Name", "FollowMasterBackground", "Background.Fill.ForeColor.RGB"])?;
        for shape in shapes(&slide)? {
            look.0.push('\n');
            look.add(&shape, &["Id", "Name"])?;
            for side in ["Left", "Top", "Width", "Height"] {
                look.0 += &format!("|{:.2}", shape.float(side)?);
            }
            look.0 += &format!("|{:.1}", shape.float("Rotation")?);
            look.add(&shape, &["ZOrderPosition"])?;
            if has_fill(&shape)? {
                look.add(&shape, &["Fill.Visible", "Fill.ForeColor.RGB", "Line.Visible", "Line.ForeColor.RGB"])?;
                look.0 += &format!("|{:.2}", shape.float("Line.Weight")?);
            }
            for range in text_ranges(&shape)? {
                for r in 1..=range.int("Runs.Count")? {
                    let run = range.call("Runs", [r.into(), 1.into()])?.object()?;
                    look.add(&run, &["Text", "ParagraphFormat.Alignment"])?;
                    let font = run.object("Font")?;
                    look.add(&font, &["Name", "Size", "Bold", "Italic", "Underline", "Color.RGB"])?;
                }
            }
        }
        Ok(look.0)
    }

    // Reading

    pub fn describe(&self) -> Done<String> {
        let page = self.presentation.object("PageSetup")?;
        let mut text = format!(
            "Slide {} of {}, {} x {} points, layout \"{}\", background {}\n",
            self.slide.int("SlideIndex")?,
            self.presentation.int("Slides.Count")?,
            short(page.float("SlideWidth")?),
            short(page.float("SlideHeight")?),
            self.slide.text("CustomLayout.Name")?,
            hex(self.slide.int("Background.Fill.ForeColor.RGB")?),
        );
        let layouts: Vec<_> = self.layouts()?.iter().map(|(name, _)| quote(name, 80)).collect();
        text += &format!("Layouts: {}\nPictures: {}\n", layouts.join(", "), self.pictures.list());
        text += "Shapes from back to front (#id name x,y,width,height):";
        let selected = self.selected_ids()?;
        let shapes = shapes(&self.slide)?;
        for shape in shapes.iter().take(MAX_SHAPES) {
            text.push('\n');
            describe_shape(&mut text, shape, &selected)?;
        }
        if shapes.len() > MAX_SHAPES {
            text += &format!("\n{} more shapes are not listed.", shapes.len() - MAX_SHAPES);
        }
        Ok(text)
    }

    fn selected_ids(&self) -> Done<HashSet<i32>> {
        let selection = self.window.object("Selection")?;
        if !matches!(selection.int("Type")?, 2 | 3) {
            return Ok(HashSet::new()); // no shapes, and no text inside one
        }
        let count = selection.int("ShapeRange.Count")?;
        (1..=count).map(|i| Ok(selection.item("ShapeRange", i)?.int("Id")?)).collect()
    }

    // Changing

    /// Fails when a plan cannot work on this presentation, before anything changes.
    pub fn check_targets(&mut self, steps: &[CheckedStep]) -> Done {
        // A plan name shadows the slide even after deletion, until the name is given to a new shape.
        let mut added = HashMap::<String, bool>::new();
        let mut deleted = HashSet::new();
        let mut is_same_slide = true;
        for step in steps {
            if let Some(font) = step.text("font") {
                self.check_font(font)?;
            }
            if let Some(picture) = step.text("picture") {
                self.pictures.find(picture)?;
            }
            if let Some(layout) = step.text("layout") {
                self.find_layout(layout)?;
            }
            is_same_slide &= !matches!(step.action, "go_to_slide" | "add_slide" | "set_layout");
            if let Some(shape) = step.text("shape").filter(|_| is_same_slide) {
                let gone = || Fail::new("The plan uses a shape after deleting it. Ask again.", format!("Already deleted: {shape}."));
                if let Some(exists) = added.get_mut(&shape.to_lowercase()) {
                    if !*exists {
                        return Err(gone().into());
                    }
                    // No creation action in this plan can produce a table.
                    check_non_table(step)?;
                    *exists = step.action != "delete";
                    continue;
                }
                let found = self.find_shape(shape)?;
                let id = found.int("Id")?;
                // The plan may replace this text or give it to a neighbour. Keep the id we validated.
                self.named.insert((self.slide_id()?, shape.to_lowercase()), id);
                if deleted.contains(&id) {
                    return Err(gone().into());
                }
                if step.action == "delete" {
                    deleted.insert(id);
                    if found.int("Type")? == GROUP_SHAPE {
                        for g in 1..=found.int("GroupItems.Count")? {
                            deleted.insert(found.item("GroupItems", g)?.int("Id")?);
                        }
                    }
                }
                check_shape(step.action, &found)?;
                if step.action == "set_text" {
                    text_target(&found, step)?;
                }
            }
            if let Some(name) = step.text("name") {
                added.insert(name.to_lowercase(), true);
            }
        }
        Ok(())
    }

    /// Turns PowerPoint to the slide being changed.
    pub fn show(&self) -> Done {
        if self.window.int("View.Slide.SlideID")? != self.slide_id()? {
            self.window.call("View.GotoSlide", [self.slide.int("SlideIndex")?.into()])?;
        }
        Ok(())
    }

    pub fn apply(&mut self, step: &CheckedStep) -> Done {
        match step.text("shape") {
            Some(wanted) => change(&self.find_shape(wanted)?, step)?,
            None => self.change_slide(step)?,
        }
        self.show()
    }

    /// Steps that name no shape.
    fn change_slide(&mut self, step: &CheckedStep) -> Done {
        match step.action {
            "add_text" => {
                let size = [number(step, "x"), number(step, "y"), number(step, "width"), 30.0];
                let made = self.add("AddTextbox", 1, size)?;
                made.set("TextFrame.WordWrap", TRUE)?;
                made.set("TextFrame.TextRange.Text", &*paragraphs(text(step, "text")))?;
                style(&made.object("TextFrame.TextRange")?, step)?;
                self.set_name(&made, step)
            }
            "add_shape" => {
                let kind = match text(step, "kind") {
                    "rectangle" => 1,
                    "rounded_rectangle" => 5,
                    "ellipse" => 9,
                    "triangle" => 7,
                    _ => 33, // right_arrow
                };
                let size = [number(step, "x"), number(step, "y"), number(step, "width"), number(step, "height")];
                let made = self.add("AddShape", kind, size)?;
                if let Some(color) = step.text("color") {
                    paint(&made.object("Fill")?, color)?;
                    if color != NONE {
                        made.set("Line.Visible", FALSE)?;
                    }
                }
                self.set_name(&made, step)
            }
            "add_image" => {
                let file = self.pictures.find(text(step, "picture"))?;
                let file = file.to_string_lossy();
                let (x, y) = (number(step, "x"), number(step, "y"));
                // Kept in the presentation, not linked, and at its own size until `place` says otherwise.
                let arguments = [(&*file).into(), FALSE.into(), TRUE.into(), x.into(), y.into(), (-1f32).into(), (-1f32).into()];
                let made = self.slide.call("Shapes.AddPicture", arguments)?.object()?;
                place(&made, step)?;
                self.set_name(&made, step)
            }
            "set_background" => {
                self.slide.set("FollowMasterBackground", FALSE)?;
                self.slide.call("Background.Fill.Solid", [])?;
                self.slide.set("Background.Fill.ForeColor.RGB", bgr(text(step, "color")))?;
                Ok(())
            }
            "set_layout" => {
                self.slide.set("CustomLayout", &self.find_layout(text(step, "layout"))?)?;
                Ok(())
            }
            "add_slide" => {
                let layout = self.find_layout(text(step, "layout"))?;
                let next = self.slide.int("SlideIndex")? + 1;
                self.slide = self.presentation.call("Slides.AddSlide", [next.into(), (&layout).into()])?.object()?;
                Ok(())
            }
            "go_to_slide" => {
                let wanted = number(step, "number") as i32;
                let count = self.presentation.int("Slides.Count")?;
                if wanted > count {
                    let message = format!("There is no slide {wanted}, so Fuse stopped there. Ask again.");
                    return Err(Fail::new(message, format!("Slide {wanted} of {count}.")).into());
                }
                self.slide = self.presentation.item("Slides", wanted)?;
                Ok(())
            }
            other => unreachable!("{other} is an action this editor does not list"),
        }
    }

    fn add(&self, method: &str, kind: i32, [x, y, width, height]: [f32; 4]) -> Done<Com> {
        let arguments = [kind.into(), x.into(), y.into(), width.into(), height.into()];
        Ok(self.slide.call(&format!("Shapes.{method}"), arguments)?.object()?)
    }

    fn set_name(&mut self, shape: &Com, step: &CheckedStep) -> Done {
        let Some(name) = step.text("name") else { return Ok(()) };
        self.named.insert((self.slide_id()?, name.to_lowercase()), shape.int("Id")?);
        // Two of one name could not be told apart in a later request.
        if filter(shapes(&self.slide)?, |s| Ok(is_same_text(&s.text("Name")?, name)))?.is_empty() {
            shape.set("Name", name)?;
        }
        Ok(())
    }

    // Finding

    fn find_shape(&self, wanted: &str) -> Done<Com> {
        let mut found = shapes(&self.slide)?;
        let added = self.named.get(&(self.slide_id()?, wanted.to_lowercase())).copied();
        if let Some(id) = added.or_else(|| id_of(wanted)) {
            found = filter(found, |s| Ok(s.int("Id")? == id))?;
        } else {
            let named = filter(found.clone(), |s| Ok(is_same_text(&s.text("Name")?, wanted)))?;
            found = if named.is_empty() { filter(found, |s| has_text(s, wanted))? } else { named };
        }
        match (found.pop(), found.len()) {
            (Some(only), 0) => Ok(only),
            (None, _) => Err(Fail::new(
                format!("\"{wanted}\" isn't on this slide, so Fuse stopped. Open the right slide and ask again."),
                format!("No shape matches {wanted}."),
            )
            .into()),
            (Some(_), others) => Err(Fail::new(
                format!("{} shapes on this slide match \"{wanted}\". Select the one you mean and ask again.", others + 1),
                format!("{} shapes match {wanted}.", others + 1),
            )
            .into()),
        }
    }

    fn layouts(&self) -> Done<Vec<(String, Com)>> {
        let master = self.slide.object("Master")?;
        let named = |i| {
            let layout = master.item("CustomLayouts", i)?;
            Ok((layout.text("Name")?, layout))
        };
        (1..=master.int("CustomLayouts.Count")?).map(named).collect()
    }

    fn find_layout(&self, name: &str) -> Done<Com> {
        let found = self.layouts()?.into_iter().find(|(n, _)| is_same_text(n, name));
        found.map(|(_, layout)| layout).ok_or_else(|| {
            Fail::new(format!("This presentation has no layout \"{name}\". Ask again with another layout."), format!("No layout {name}."))
                .into()
        })
    }

    fn check_font(&self, name: &str) -> Done {
        for i in 1..=self.presentation.int("Fonts.Count")? {
            if is_same_text(&self.presentation.item("Fonts", i)?.text("Name")?, name) {
                return Ok(());
            }
        }
        if win::has_font(name) {
            return Ok(());
        }
        let message = format!("The font \"{name}\" isn't installed, so Fuse changed nothing. Install it or pick another font.");
        Err(Fail::new(message, format!("Font {name} is missing.")).into())
    }
}

/// Collects how something looks, as text to compare.
struct Look(String);

impl Look {
    fn add(&mut self, of: &Com, properties: &[&str]) -> Done {
        for property in properties {
            self.0.push('|');
            self.0 += &of.text(property)?;
        }
        Ok(())
    }
}

/// What a checked step must have. The action's own list says so.
fn text<'s>(step: &'s CheckedStep, name: &str) -> &'s str {
    step.text(name).unwrap_or_else(|| unreachable!("{} needs {name}", step.action))
}
fn number(step: &CheckedStep, name: &str) -> f32 {
    step.number(name).unwrap_or_else(|| unreachable!("{} needs {name}", step.action)) as f32
}

fn window_of(app: &Com, file: &str) -> Result<Option<Com>, ComError> {
    for i in 1..=app.int("Windows.Count")? {
        let window = app.item("Windows", i)?;
        if window.text("Presentation.FullName")? == file {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

fn slide_with_id(presentation: &Com, id: i32) -> Done<Com> {
    for i in 1..=presentation.int("Slides.Count")? {
        let slide = presentation.item("Slides", i)?;
        if slide.int("SlideID")? == id {
            return Ok(slide);
        }
    }
    Err(Fail::new("The slide to change is gone. Ask again on the slide you have open.", format!("No slide with id {id}.")).into())
}

/// A group is followed by the shapes inside it.
fn shapes(slide: &Com) -> Done<Vec<Com>> {
    let mut all = vec![];
    for i in 1..=slide.int("Shapes.Count")? {
        let shape = slide.item("Shapes", i)?;
        all.push(shape.clone());
        if shape.int("Type")? == GROUP_SHAPE {
            for g in 1..=shape.int("GroupItems.Count")? {
                all.push(shape.item("GroupItems", g)?);
            }
        }
    }
    Ok(all)
}

fn has_table(shape: &Com) -> Done<bool> {
    Ok(shape.int("HasTable")? == TRUE)
}

/// The shape's own text, or every cell of a table. Empty for pictures, charts and groups.
fn text_ranges(shape: &Com) -> Done<Vec<Com>> {
    if shape.int("Type")? == GROUP_SHAPE {
        return Ok(vec![]);
    }
    if has_table(shape)? {
        let table = shape.object("Table")?;
        let (rows, columns) = (table.int("Rows.Count")?, table.int("Columns.Count")?);
        return (1..=rows).flat_map(|r| (1..=columns).map(move |c| (r, c))).map(|(r, c)| cell(&table, r, c)).collect();
    }
    if shape.int("HasTextFrame")? == TRUE {
        return Ok(vec![shape.object("TextFrame.TextRange")?]);
    }
    Ok(vec![])
}

fn cell(table: &Com, row: i32, column: i32) -> Done<Com> {
    Ok(table.call("Cell", [row.into(), column.into()])?.object()?.object("Shape.TextFrame.TextRange")?)
}

/// PowerPoint raises an error when asked for the fill or outline of a table or group.
fn has_fill(shape: &Com) -> Done<bool> {
    Ok(shape.int("Type")? != GROUP_SHAPE && !has_table(shape)?)
}

fn has_text(shape: &Com, wanted: &str) -> Done<bool> {
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    if has_table(shape)? {
        return Ok(false);
    }
    match &text_ranges(shape)?[..] {
        [only] => Ok(is_same_text(&plain(&only.text("Text")?), &plain(wanted))),
        _ => Ok(false),
    }
}

fn filter(shapes: Vec<Com>, wanted: impl Fn(&Com) -> Done<bool>) -> Done<Vec<Com>> {
    let mut found = vec![];
    for shape in shapes {
        if wanted(&shape)? {
            found.push(shape);
        }
    }
    Ok(found)
}

/// "#12" is the shape with id 12.
fn id_of(wanted: &str) -> Option<i32> {
    let digits = wanted.strip_prefix('#')?;
    digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok()).flatten()
}

fn is_same_text(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn describe_shape(text: &mut String, shape: &Com, selected: &HashSet<i32>) -> Done {
    let id = shape.int("Id")?;
    let kind = shape.int("Type")?;
    let side = |name: &str| shape.float(name).map(short);
    *text +=
        &format!("#{id} {} {},{},{},{}", quote(&shape.text("Name")?, 80), side("Left")?, side("Top")?, side("Width")?, side("Height")?);
    let notes = [
        (selected.contains(&id), " selected"),
        (shape.int("Visible")? == FALSE, " hidden"),
        (matches!(kind, 11 | 13), " picture"),
        (kind == GROUP_SHAPE, " group of the shapes that follow"),
    ];
    text.extend(notes.iter().filter(|(is_so, _)| *is_so).map(|(_, note)| *note));
    if has_fill(shape)? && shape.int("Fill.Visible")? == TRUE {
        *text += &format!(" fill {}", hex(shape.int("Fill.ForeColor.RGB")?));
    }
    if has_table(shape)? {
        return describe_table(text, &shape.object("Table")?);
    }
    let ranges = text_ranges(shape)?;
    let Some(range) = ranges.first() else { return Ok(()) };
    if range.int("Length")? == 0 {
        return Ok(());
    }
    let font = range.object("Font")?;
    let size = font.float("Size")?;
    *text += &format!(" text {} font {}", quote(&range.text("Text")?, MAX_TEXT), font.text("Name")?);
    *text += &if size > 0.0 { format!(" {}", short(size)) } else { " in mixed sizes".into() };
    *text += if font.int("Bold")? == TRUE { " bold " } else { " " };
    *text += &hex(font.int("Color.RGB")?);
    Ok(())
}

fn describe_table(text: &mut String, table: &Com) -> Done {
    const MOST: i32 = 20;
    let (rows, columns) = (table.int("Rows.Count")?, table.int("Columns.Count")?);
    *text += &format!(" table of {rows} rows and {columns} columns");
    for r in 1..=rows.min(MOST) {
        let cells: Done<Vec<_>> = (1..=columns.min(MOST)).map(|c| Ok(quote(&cell(table, r, c)?.text("Text")?, 80))).collect();
        *text += &format!("\n  row {r}: {}", cells?.join(" | "));
    }
    Ok(())
}

/// At most one decimal, as in 12 or 12.5.
fn short(number: f64) -> String {
    let text = format!("{:.1}", (number * 10.0).round() / 10.0);
    let text = text.strip_suffix(".0").unwrap_or(&text);
    if text == "-0" { "0".into() } else { text.into() }
}

fn quote(text: &str, max: usize) -> String {
    let line = text.replace(['\r', '\u{b}', '\n'], "\\n").replace('"', "'");
    let length = utf16_length(&line);
    if length <= max {
        return format!("\"{line}\"");
    }
    let mut used = 0;
    let kept: String = line
        .chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= max
        })
        .collect();
    format!("\"{kept}\" (cut, {length} characters)")
}

/// Whether the step can work on this kind of shape at all.
fn check_shape(action: &str, shape: &Com) -> Done {
    if matches!(action, "set_fill" | "set_line") && !has_fill(shape)? {
        return Err(no_fill(shape)?.into());
    }
    if matches!(action, "set_text" | "set_font") && text_ranges(shape)?.is_empty() {
        return Err(no_text(shape)?.into());
    }
    Ok(())
}

fn change(shape: &Com, step: &CheckedStep) -> Done {
    check_shape(step.action, shape)?;
    match step.action {
        "set_text" => set_text(shape, step)?,
        "set_font" => {
            for range in text_ranges(shape)? {
                style(&range, step)?;
            }
        }
        "set_fill" => paint(&shape.object("Fill")?, text(step, "color"))?,
        "set_line" => {
            let line = shape.object("Line")?;
            paint(&line, text(step, "color"))?;
            if let Some(weight) = step.number("width") {
                line.set("Weight", weight as f32)?;
            }
        }
        "place" => place(shape, step)?,
        "set_order" => _ = shape.call("ZOrder", [i32::from(text(step, "to") != "front").into()])?,
        "delete" => _ = shape.call("Delete", [])?,
        other => unreachable!("{other} is an action this editor does not list"),
    }
    Ok(())
}

fn set_text(shape: &Com, step: &CheckedStep) -> Done {
    let range = text_target(shape, step)?;
    let new = paragraphs(text(step, "text"));
    let old = range.text("Text")?;
    let (lines, old): (Vec<_>, Vec<_>) = (new.split('\r').collect(), old.split('\r').collect());
    // Assigning the whole text gives everything the first letter's look. Line by line keeps a bold first line bold.
    let is_alike = lines.len() > 1 && lines.len() == old.len() && lines.iter().chain(&old).all(|line| !line.is_empty());
    if !is_alike {
        range.set("Text", &*new)?;
        return Ok(());
    }
    for (i, (line, old)) in (1..).zip(lines.iter().zip(old)) {
        let paragraph = range.call("Paragraphs", [i.into(), 1.into()])?.object()?;
        paragraph.call("Characters", [1.into(), (utf16_length(old) as i32).into()])?.object()?.set("Text", *line)?;
    }
    Ok(())
}

fn no_cell() -> Fail {
    Fail::new("The plan doesn't name an existing table cell. Say which cell to change and try again.", "No such table cell.")
}

fn check_non_table(step: &CheckedStep) -> Done {
    if step.action == "set_text" && (step.number("row").is_some() || step.number("column").is_some()) {
        return Err(no_cell().into());
    }
    Ok(())
}

fn text_target(shape: &Com, step: &CheckedStep) -> Done<Com> {
    if !has_table(shape)? {
        check_non_table(step)?;
        return Ok(shape.object("TextFrame.TextRange")?);
    }
    let table = shape.object("Table")?;
    let place = step.number("row").zip(step.number("column")).map(|(r, c)| (r as i32, c as i32));
    let (rows, columns) = (table.int("Rows.Count")?, table.int("Columns.Count")?);
    match place {
        Some((row, column)) if row <= rows && column <= columns => cell(&table, row, column),
        _ => Err(no_cell().into()),
    }
}

fn style(range: &Com, step: &CheckedStep) -> Done {
    let office = |flag: bool| if flag { TRUE } else { FALSE };
    let font = range.object("Font")?;
    if let Some(name) = step.text("font") {
        font.set("Name", name)?;
    }
    if let Some(size) = step.number("size") {
        font.set("Size", size as f32)?;
    }
    for (name, property) in [("bold", "Bold"), ("italic", "Italic"), ("underline", "Underline")] {
        if let Some(flag) = step.flag(name) {
            font.set(property, office(flag))?;
        }
    }
    if let Some(color) = step.text("color") {
        font.set("Color.RGB", bgr(color))?;
    }
    if let Some(align) = step.text("align") {
        let align = match align {
            "left" => 1,
            "center" => 2,
            "right" => 3,
            _ => 4, // justify
        };
        range.set("ParagraphFormat.Alignment", align)?;
    }
    Ok(())
}

fn paint(fill_or_line: &Com, color: &str) -> Done {
    if color == NONE {
        fill_or_line.set("Visible", FALSE)?;
    } else {
        fill_or_line.set("Visible", TRUE)?;
        fill_or_line.set("ForeColor.RGB", bgr(color))?;
    }
    Ok(())
}

fn place(shape: &Com, step: &CheckedStep) -> Done {
    let side = |name: &str| step.number(name).map(|n| n as f32);
    let locked = shape.int("LockAspectRatio")?;
    // Both sides are given, so the shape must not keep its proportions meanwhile.
    let is_unlocked = side("width").is_some() && side("height").is_some() && locked == TRUE;
    if is_unlocked {
        shape.set("LockAspectRatio", FALSE)?;
    }
    for (name, property) in [("width", "Width"), ("height", "Height")] {
        if let Some(size) = side(name) {
            shape.set(property, size)?;
        }
    }
    if is_unlocked {
        shape.set("LockAspectRatio", locked)?;
    }
    for (name, property) in [("x", "Left"), ("y", "Top")] {
        if let Some(at) = side(name) {
            shape.set(property, at)?;
        }
    }
    Ok(())
}

fn no_text(shape: &Com) -> Done<Fail> {
    let name = shape.text("Name")?;
    let message = format!("\"{name}\" has no text to change. Fuse can't edit text inside charts, SmartArt or pictures yet.");
    Ok(Fail::new(message, "The shape has no text."))
}

fn no_fill(shape: &Com) -> Done<Fail> {
    let name = shape.text("Name")?;
    let message =
        format!("Fuse can't recolor \"{name}\" because it is a table or a group. For a group, select a part inside it and ask again.");
    Ok(Fail::new(message, "Tables and groups have no fill."))
}

/// PowerPoint starts a paragraph at a carriage return, whatever line break the model sent.
fn paragraphs(text: &str) -> String {
    text.replace("\r\n", "\r").replace(['\n', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], "\r")
}

/// Office stores colors as blue, green, red. Takes a checked #RRGGBB.
fn bgr(hex: &str) -> i32 {
    let rgb = i32::from_str_radix(&hex[1..], 16).unwrap_or_else(|_| unreachable!("{hex} was checked"));
    (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF
}

fn hex(bgr: i32) -> String {
    format!("#{:02X}{:02X}{:02X}", bgr & 0xFF, bgr >> 8 & 0xFF, bgr >> 16 & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_convert_to_the_order_office_uses_and_back() {
        for (text, office) in [("#FF8000", 0x0080FF), ("#0000FF", 0xFF0000)] {
            assert_eq!(bgr(text), office);
            assert_eq!(hex(office), text);
        }
    }

    #[test]
    fn texts_are_quoted_cut_and_split_as_powerpoint_counts() {
        assert_eq!(quote("a\r\"b\"\u{b}c", 80), "\"a\\n'b'\\nc\"");
        assert_eq!(quote("😀😀😀", 5), "\"😀😀\" (cut, 6 characters)");
        assert_eq!(paragraphs("a\r\nb\nc\rd\u{2028}e"), "a\rb\rc\rd\re");
        assert_eq!([12.0, 12.54, -0.04, 0.05, 100.0].map(short), ["12", "12.5", "0", "0.1", "100"]);
        assert_eq!([id_of("#4"), id_of("#"), id_of("#+4"), id_of("4"), id_of("#4a")], [Some(4), None, None, None, None]);
    }
}

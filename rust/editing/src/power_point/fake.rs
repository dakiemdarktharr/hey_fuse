//! A stand-in for PowerPoint with one open presentation: slides, shapes, text by paragraph, and its undo list. It answers by the
//! names the real one has, so these tests prove Fuse's own rules, not how the real PowerPoint reacts.

use std::sync::{Arc, Mutex};

use windows::Win32::System::Variant::VARIANT;

use super::session::Host;
use crate::win::com::Answer;
use crate::win::com::served::{Object, Served, serve};

const NAME: &str = r"C:\deck.pptx";
const LAYOUTS: [&str; 3] = ["Title and Content", "Title Only", "Two Content"];

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub text: String,
    pub font: String,
    pub size: f32,
    pub bold: i32,
    pub italic: i32,
    pub underline: i32,
    pub color: i32,
    pub align: i32,
}

fn paragraph(text: &str) -> Paragraph {
    Paragraph { text: text.into(), font: "Aptos".into(), size: 18.0, bold: 0, italic: 0, underline: 0, color: 0, align: 1 }
}

type Text = Vec<Paragraph>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub visible: i32,
    pub color: i32,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub id: i32,
    pub name: String,
    pub kind: i32,
    /// Left, top, width and height.
    pub place: [f32; 4],
    pub fill: Paint,
    pub line: Paint,
    pub text: Option<Text>,
    pub cells: Vec<Vec<Text>>,
    pub members: Vec<Shape>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    pub id: i32,
    pub layout: usize,
    pub follows_master: i32,
    pub background: i32,
    pub shapes: Vec<Shape>,
}

pub struct Model {
    pub slides: Vec<Slide>,
    /// The place of the slide on screen.
    pub shown: usize,
    pub is_open: bool,
    pub is_final: bool,
    pub is_running: bool,
    pub selected: Vec<i32>,
    /// Newest first: the label, and the slides as they were before.
    pub undo: Vec<(String, Vec<Slide>)>,
    /// The next change starts a new entry.
    is_cut: bool,
    /// Every change is refused, as with an open dialog.
    pub is_busy: bool,
    next_id: i32,
}

impl Model {
    /// The deck of the C# live tests.
    fn new() -> Self {
        let mut model = Self {
            slides: vec![],
            shown: 0,
            is_open: true,
            is_final: false,
            is_running: true,
            selected: vec![],
            undo: vec![],
            is_cut: true,
            is_busy: false,
            next_id: 2,
        };
        let title = model.shape("Title 1", 17, [40.0, 30.0, 880.0, 80.0], Some(vec![paragraph("Doanh thu quý 3")]));
        let mut lines = vec![paragraph("Tổng quan"), paragraph("Tăng 12% so với quý trước")];
        (lines[0].bold, lines[0].size) = (-1, 40.0);
        let body = model.shape("Content 2", 17, [40.0, 130.0, 500.5, 200.0], Some(lines));
        let mut table = model.shape("Table 3", 19, [600.0, 300.0, 300.0, 80.0], None);
        table.cells = vec![vec![vec![paragraph("Tháng")], vec![paragraph("")]], vec![vec![paragraph("")], vec![paragraph("")]]];
        let mut group = model.shape("Group 4", 6, [50.0, 400.0, 160.0, 60.0], None);
        group.members = vec![
            model.shape("Left", 1, [50.0, 400.0, 60.0, 60.0], Some(vec![paragraph("")])),
            model.shape("Right", 1, [150.0, 400.0, 60.0, 60.0], Some(vec![paragraph("B")])),
        ];
        let second = model.shape("Title 1", 17, [40.0, 30.0, 880.0, 80.0], Some(vec![paragraph("Slide hai")]));
        let slide = |id, layout, shapes| Slide { id, layout, follows_master: -1, background: 0xFFFFFF, shapes };
        model.slides = vec![slide(256, 0, vec![title, body, table, group]), slide(257, 1, vec![second])];
        model
    }

    fn shape(&mut self, name: &str, kind: i32, place: [f32; 4], text: Option<Text>) -> Shape {
        self.next_id += 1;
        let fill = Paint { visible: 0, color: 0xFFFFFF, weight: 0.0 };
        let line = Paint { visible: -1, color: 0, weight: 1.0 };
        Shape { id: self.next_id, name: name.into(), kind, place, fill, line, text, cells: vec![], members: vec![] }
    }

    /// Before each change, as PowerPoint keeps what it can take back.
    fn change(&mut self, label: &str) -> Result<(), String> {
        if self.is_busy {
            return Err("PowerPoint is showing a dialog".into());
        }
        if std::mem::take(&mut self.is_cut) {
            self.undo.insert(0, (label.into(), self.slides.clone()));
        }
        Ok(())
    }

    /// Changes something as the user would.
    pub fn user(&mut self, change: impl FnOnce(&mut Self)) {
        self.is_cut = true;
        self.change("Typing").unwrap();
        change(self);
        self.is_cut = true;
    }

    fn slide(&mut self, id: i32) -> Result<&mut Slide, String> {
        self.slides.iter_mut().find(|s| s.id == id).ok_or("Object does not exist.".into())
    }

    fn shape_at(&mut self, slide: i32, id: i32) -> Result<&mut Shape, String> {
        let shapes = &mut self.slide(slide)?.shapes;
        let all = shapes.iter_mut().flat_map(|s| if s.id == id { vec![s] } else { s.members.iter_mut().collect() });
        all.into_iter().find(|s| s.id == id).ok_or("Object does not exist.".into())
    }

    fn text(&mut self, at: TextAt) -> Result<&mut [Paragraph], String> {
        let shape = self.shape_at(at.slide, at.shape)?;
        let text = match at.cell {
            Some((row, column)) => &mut shape.cells[row][column],
            None => shape.text.as_mut().ok_or("This shape has no text.")?,
        };
        Ok(match at.line {
            Some(line) => &mut text[line..=line],
            None => text,
        })
    }

    /// Everything takes the look of the first letter.
    fn write(&mut self, at: TextAt, new: &str) -> Result<(), String> {
        let shape = self.shape_at(at.slide, at.shape)?;
        let text = match at.cell {
            Some((row, column)) => &mut shape.cells[row][column],
            None => shape.text.as_mut().ok_or("This shape has no text.")?,
        };
        match at.line {
            Some(line) => text[line].text = new.into(),
            None => *text = new.split('\r').map(|line| Paragraph { text: line.into(), ..text[0].clone() }).collect(),
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct TextAt {
    slide: i32,
    shape: i32,
    cell: Option<(usize, usize)>,
    line: Option<usize>,
}

#[derive(Clone, Copy)]
enum Side {
    Fill,
    Line,
}

/// Which part of PowerPoint an object is.
#[derive(Clone, Copy)]
enum Part {
    App,
    Bars,
    UndoControl,
    Windows,
    Window,
    View,
    Selection,
    Presentations,
    Deck,
    Page,
    Fonts,
    Slides,
    Slide(i32),
    Background(i32),
    Master,
    Layouts,
    Layout(usize),
    Shapes(i32),
    Selected,
    Members(i32, i32),
    Shape(i32, i32),
    Paint(i32, i32, Side),
    PaintColor(i32, i32, Side),
    Table(i32, i32),
    Count(usize),
    Cell(TextAt),
    Text(TextAt),
    Font(TextAt),
    FontColor(TextAt),
    Frame(TextAt),
}

/// PowerPoint as a test sees it. Clones are the same one.
#[derive(Clone)]
pub struct FakePowerPoint(Arc<Mutex<Model>>);

struct Live(FakePowerPoint, Part);

impl FakePowerPoint {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Model::new())))
    }

    pub fn host(&self) -> Host {
        let (app, program) = (self.clone(), self.clone());
        Host {
            connect: Box::new(move || Ok(Some(app.at(Part::App).into_com()))),
            is_running: Box::new(move || program.model(|m| m.is_running)),
        }
    }

    pub fn model<T>(&self, look: impl FnOnce(&mut Model) -> T) -> T {
        look(&mut self.0.lock().unwrap())
    }

    /// Objects somebody still holds. The test and the host it made hold three of the clones.
    pub fn objects_held(&self) -> usize {
        Arc::strong_count(&self.0) - 3
    }

    fn at(&self, part: Part) -> Live {
        Live(self.clone(), part)
    }
}

impl Live {
    fn into_com(self) -> crate::win::com::Com {
        serve(self)
    }
}

fn number(argument: Option<&Answer>) -> Result<f32, String> {
    argument.and_then(|a| a.float().ok()).map(|n| n as f32).ok_or("Bad argument type. Expected a number.".into())
}
fn whole(argument: Option<&Answer>) -> Result<i32, String> {
    argument.and_then(|a| a.int().ok()).ok_or("Bad argument type. Expected a whole number.".into())
}
fn words(argument: Option<&Answer>) -> Result<String, String> {
    argument.and_then(|a| a.text().ok()).ok_or("Bad argument type. Expected a text.".into())
}
/// Counted from 1, as in Office.
fn place(argument: Option<&Answer>, count: usize) -> Result<usize, String> {
    let number = whole(argument)?;
    (1..=count as i32)
        .contains(&number)
        .then_some(number as usize - 1)
        .ok_or(format!("Integer out of range. {number} is not in 1 to {count}."))
}

impl Object for Live {
    fn invoke(&self, name: &str, arguments: &[Answer], is_put: bool) -> Served {
        // Asked before the lock: the layout is one of these objects too.
        let layout = arguments.last().and_then(Answer::object_or_none).and_then(|l| l.text("Name").ok());
        let layout = layout.and_then(|name| LAYOUTS.iter().position(|l| *l == name));
        let mut model = self.0.0.lock().unwrap();
        if is_put { self.put(&mut model, name, arguments, layout) } else { self.get(&mut model, name, arguments, layout) }
    }
}

impl Live {
    fn put(&self, model: &mut Model, name: &str, arguments: &[Answer], layout: Option<usize>) -> Served {
        let first = arguments.first();
        model.change("Fill")?;
        match (self.1, name) {
            (Part::Slide(id), "FollowMasterBackground") => model.slide(id)?.follows_master = whole(first)?,
            (Part::Slide(id), "CustomLayout") => model.slide(id)?.layout = layout.ok_or("Bad argument type. Expected a layout.")?,
            (Part::Background(id), "RGB") => model.slide(id)?.background = whole(first)?,
            (Part::Shape(s, id), "Name") => model.shape_at(s, id)?.name = words(first)?,
            (Part::Shape(..), "LockAspectRatio") => {}
            (Part::Shape(s, id), "Left" | "Top" | "Width" | "Height") => {
                let side = ["Left", "Top", "Width", "Height"].iter().position(|n| *n == name).unwrap();
                model.shape_at(s, id)?.place[side] = number(first)?;
            }
            (Part::Paint(s, id, side), "Visible") => paint_of(model.shape_at(s, id)?, side).visible = whole(first)?,
            (Part::Paint(s, id, side), "Weight") => paint_of(model.shape_at(s, id)?, side).weight = number(first)?,
            (Part::PaintColor(s, id, side), "RGB") => paint_of(model.shape_at(s, id)?, side).color = whole(first)?,
            (Part::Frame(_), "WordWrap") => {}
            (Part::Text(at), "Text") => model.write(at, &words(first)?)?,
            (Part::Text(at), "Alignment") => model.text(at)?.iter_mut().try_for_each(|p| whole(first).map(|a| p.align = a))?,
            (Part::Font(at) | Part::FontColor(at), _) => {
                for p in model.text(at)? {
                    match name {
                        "Name" => p.font = words(first)?,
                        "Size" => p.size = number(first)?,
                        "Bold" => p.bold = whole(first)?,
                        "Italic" => p.italic = whole(first)?,
                        "Underline" => p.underline = whole(first)?,
                        "RGB" => p.color = whole(first)?,
                        _ => return Err(format!("{name} cannot be set.")),
                    }
                }
            }
            _ => return Err(format!("{name} cannot be set.")),
        }
        Ok(VARIANT::default())
    }

    fn get(&self, model: &mut Model, name: &str, arguments: &[Answer], layout: Option<usize>) -> Served {
        let first = arguments.first();
        let part = |part| Ok((&self.0.at(part).into_com()).into());
        let int = |n: i32| Ok(n.into());
        let count = |n: usize| Ok((n as i32).into());
        let text = |t: &str| Ok(t.into());
        let done = Ok(VARIANT::default());
        let is_open = model.is_open;
        match (self.1, name) {
            (Part::App, "Windows") => part(Part::Windows),
            (Part::App, "ActiveWindow") if is_open => part(Part::Window),
            (Part::App, "Presentations") => part(Part::Presentations),
            (Part::App, "CommandBars") => part(Part::Bars),
            (Part::App, "StartNewUndoEntry") => {
                model.is_cut = true;
                done
            }
            (Part::Bars, "GetEnabledMso") => Ok((words(first)? == "Undo" && !model.undo.is_empty()).into()),
            (Part::Bars, "FindControl") if whole(arguments.get(1))? == 128 => part(Part::UndoControl),
            (Part::Bars, "ExecuteMso") if words(first)? == "Undo" => {
                let (_, before) = if model.undo.is_empty() { return Err("Not enabled.".into()) } else { model.undo.remove(0) };
                model.slides = before;
                model.is_cut = true;
                done
            }
            (Part::UndoControl, "ListCount") => count(model.undo.len()),
            (Part::UndoControl, "List") => text(&model.undo[place(first, model.undo.len())?].0),
            (Part::Windows | Part::Presentations, "Count") => count(usize::from(is_open)),
            (Part::Windows, "Item") => place(first, usize::from(is_open)).and_then(|_| part(Part::Window)),
            _ if !is_open => Err("Object does not exist.".into()),
            (Part::Window, "Presentation") => part(Part::Deck),
            (Part::Window, "View") => part(Part::View),
            (Part::Window, "Selection") => part(Part::Selection),
            (Part::View, "Slide") => part(Part::Slide(model.slides[model.shown].id)),
            (Part::View, "GotoSlide") => {
                model.shown = place(first, model.slides.len())?;
                done
            }
            (Part::Selection, "Type") => int(if model.selected.is_empty() { 0 } else { 2 }),
            (Part::Selection, "ShapeRange") => part(Part::Selected),
            (Part::Selected, "Count") => count(model.selected.len()),
            (Part::Selected, "Item") => {
                let id = model.selected[place(first, model.selected.len())?];
                part(Part::Shape(model.slides[model.shown].id, id))
            }
            (Part::Deck, "FullName") => text(NAME),
            (Part::Deck, "Final") => Ok(model.is_final.into()),
            (Part::Deck, "PageSetup") => part(Part::Page),
            (Part::Page, "SlideWidth") => Ok(960f32.into()),
            (Part::Page, "SlideHeight") => Ok(540f32.into()),
            (Part::Deck, "Fonts") => part(Part::Fonts),
            (Part::Fonts, "Count") => int(1),
            (Part::Fonts, "Item") => part(Part::Layout(LAYOUTS.len())),
            (Part::Deck, "Slides") => part(Part::Slides),
            (Part::Slides, "Count") => count(model.slides.len()),
            (Part::Slides, "Item") => part(Part::Slide(model.slides[place(first, model.slides.len())?].id)),
            (Part::Slides, "AddSlide") => {
                let (at, layout) = (place(first, model.slides.len() + 1)?, layout.ok_or("Bad argument type. Expected a layout.")?);
                model.change("New Slide")?;
                model.next_id += 1;
                let id = 256 + model.next_id;
                let title = model.shape("Title 1", 17, [40.0, 30.0, 880.0, 80.0], Some(vec![paragraph("")]));
                model.slides.insert(at, Slide { id, layout, follows_master: -1, background: 0xFFFFFF, shapes: vec![title] });
                part(Part::Slide(id))
            }
            (Part::Master, "CustomLayouts") => part(Part::Layouts),
            (Part::Layouts, "Count") => count(LAYOUTS.len()),
            (Part::Layouts, "Item") => part(Part::Layout(place(first, LAYOUTS.len())?)),
            (Part::Layout(i), "Name") => text(LAYOUTS.get(i).copied().unwrap_or("Aptos")),
            (Part::Slide(id), _) => {
                let at = model.slides.iter().position(|s| s.id == id).ok_or("Object does not exist.")?;
                let slide = &model.slides[at];
                match name {
                    "SlideID" => int(id),
                    "SlideIndex" => count(at + 1),
                    "FollowMasterBackground" => int(slide.follows_master),
                    "CustomLayout" => part(Part::Layout(slide.layout)),
                    "Master" => part(Part::Master),
                    "Background" => part(Part::Background(id)),
                    "Shapes" => part(Part::Shapes(id)),
                    _ => Err(format!("A slide has no {name}.")),
                }
            }
            (Part::Background(_), "Fill" | "ForeColor") => part(self.1),
            (Part::Background(id), "RGB") => int(model.slide(id)?.background),
            (Part::Background(_), "Solid") => done,
            (Part::Shapes(s), "Count") => count(model.slide(s)?.shapes.len()),
            (Part::Shapes(s), "Item") => {
                let shapes = &model.slide(s)?.shapes;
                part(Part::Shape(s, shapes[place(first, shapes.len())?].id))
            }
            (Part::Shapes(s), "AddTextbox" | "AddShape" | "AddPicture") => {
                model.change("Insert")?;
                let is_picture = name == "AddPicture";
                let side = |i: usize| number(arguments.get(if is_picture { i + 3 } else { i + 1 }));
                let mut place = [side(0)?, side(1)?, side(2)?, side(3)?];
                if is_picture {
                    std::fs::metadata(words(first)?).map_err(|e| e.to_string())?;
                    (place[2], place[3]) = (75.0, 75.0);
                }
                let text = (!is_picture).then(|| vec![paragraph("")]);
                let made = model.shape(name, if is_picture { 13 } else { 1 }, place, text);
                let id = made.id;
                model.slide(s)?.shapes.push(made);
                part(Part::Shape(s, id))
            }
            (Part::Members(s, id), "Count") => count(model.shape_at(s, id)?.members.len()),
            (Part::Members(s, id), "Item") => {
                let members = &model.shape_at(s, id)?.members;
                part(Part::Shape(s, members[place(first, members.len())?].id))
            }
            (Part::Shape(s, id), "Delete") => {
                model.change("Clear")?;
                model.shape_at(s, id)?;
                model.slide(s)?.shapes.retain(|shape| shape.id != id);
                done
            }
            (Part::Shape(s, id), "ZOrder") => {
                model.change("Order")?;
                let shapes = &mut model.slide(s)?.shapes;
                let at = shapes.iter().position(|shape| shape.id == id).ok_or("Only whole groups move.")?;
                let shape = shapes.remove(at);
                shapes.insert(if whole(first)? == 0 { shapes.len() } else { 0 }, shape);
                done
            }
            (Part::Shape(s, id), "ZOrderPosition") => count(model.slide(s)?.shapes.iter().position(|x| x.id == id).unwrap_or(99) + 1),
            (Part::Shape(s, id), _) => {
                let shape = model.shape_at(s, id)?;
                let can_be_painted = shape.kind != 6 && shape.cells.is_empty();
                let office = |flag: bool| int(if flag { -1 } else { 0 });
                match name {
                    "Id" => int(id),
                    "Name" => text(&shape.name),
                    "Type" => int(shape.kind),
                    "Left" => Ok(shape.place[0].into()),
                    "Top" => Ok(shape.place[1].into()),
                    "Width" => Ok(shape.place[2].into()),
                    "Height" => Ok(shape.place[3].into()),
                    "Rotation" => Ok(0f32.into()),
                    "Visible" => int(-1),
                    "LockAspectRatio" => office(shape.kind == 13),
                    "HasTable" => office(!shape.cells.is_empty()),
                    "HasTextFrame" => office(shape.text.is_some()),
                    "Table" if !shape.cells.is_empty() => part(Part::Table(s, id)),
                    "GroupItems" if shape.kind == 6 => part(Part::Members(s, id)),
                    "Fill" if can_be_painted => part(Part::Paint(s, id, Side::Fill)),
                    "Line" if can_be_painted => part(Part::Paint(s, id, Side::Line)),
                    "TextFrame" if shape.text.is_some() => part(Part::Frame(TextAt { slide: s, shape: id, cell: None, line: None })),
                    _ => Err(format!("This member can only be accessed for another kind of shape: {name}.")),
                }
            }
            (Part::Paint(s, id, side), "Visible") => int(paint_of(model.shape_at(s, id)?, side).visible),
            (Part::Paint(s, id, side), "Weight") => Ok(paint_of(model.shape_at(s, id)?, side).weight.into()),
            (Part::Paint(s, id, side), "ForeColor") => part(Part::PaintColor(s, id, side)),
            (Part::PaintColor(s, id, side), "RGB") => int(paint_of(model.shape_at(s, id)?, side).color),
            (Part::Table(s, id), "Rows") => part(Part::Count(model.shape_at(s, id)?.cells.len())),
            (Part::Table(s, id), "Columns") => part(Part::Count(model.shape_at(s, id)?.cells[0].len())),
            (Part::Table(slide, shape), "Cell") => {
                let cells = &model.shape_at(slide, shape)?.cells;
                let cell = (place(first, cells.len())?, place(arguments.get(1), cells[0].len())?);
                part(Part::Cell(TextAt { slide, shape, cell: Some(cell), line: None }))
            }
            (Part::Count(n), "Count") => count(n),
            (Part::Cell(at), "Shape") => part(Part::Cell(at)),
            (Part::Cell(at), "TextFrame") => part(Part::Frame(at)),
            (Part::Frame(at), "TextRange") => part(Part::Text(at)),
            (Part::Text(at), "Runs") if arguments.is_empty() => part(Part::Count(model.text(at)?.len())),
            (Part::Text(at), "Runs" | "Paragraphs") => {
                let line = place(first, model.text(at)?.len())?;
                part(Part::Text(TextAt { line: Some(line), ..at }))
            }
            (Part::Text(at), "Characters") => {
                let length = model.text(at)?[0].text.encode_utf16().count() as i32;
                if (whole(first)?, whole(arguments.get(1))?) != (1, length) {
                    return Err("Only whole paragraphs are played here.".into());
                }
                part(Part::Text(at))
            }
            (Part::Text(at), "Text") => text(&joined(model.text(at)?)),
            (Part::Text(at), "Length") => count(joined(model.text(at)?).encode_utf16().count()),
            (Part::Text(at), "ParagraphFormat") => part(Part::Text(at)),
            (Part::Text(at), "Alignment") => int(model.text(at)?[0].align),
            (Part::Text(at), "Font") => part(Part::Font(at)),
            (Part::Font(at), "Color") => part(Part::FontColor(at)),
            (Part::Font(at) | Part::FontColor(at), _) => {
                let all = model.text(at)?;
                let p = all[0].clone();
                match name {
                    "Name" => text(&p.font),
                    // Nothing in particular when the letters differ.
                    "Size" => Ok(if all.iter().all(|q| q.size == p.size) { p.size } else { 0.0 }.into()),
                    "Bold" => int(if all.iter().all(|q| q.bold == p.bold) { p.bold } else { -2 }),
                    "Italic" => int(p.italic),
                    "Underline" => int(p.underline),
                    "RGB" => int(p.color),
                    _ => Err(format!("A font has no {name}.")),
                }
            }
            _ => Err(format!("Method or data member not found: {name}.")),
        }
    }
}

fn joined(text: &[Paragraph]) -> String {
    text.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\r")
}

fn paint_of(shape: &mut Shape, side: Side) -> &mut Paint {
    match side {
        Side::Fill => &mut shape.fill,
        Side::Line => &mut shape.line,
    }
}

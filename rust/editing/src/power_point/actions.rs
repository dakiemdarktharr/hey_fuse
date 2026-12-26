use std::sync::LazyLock;

use fuse_contracts::DesignApp;

use crate::actions::{ActionSet, Arg, action};

const FAR: f64 = 5000.0;
const SHAPE: Arg = Arg::text("shape", 5000).required();
const NAME: Arg = Arg::text("name", 60);
const X: Arg = Arg::number("x", -FAR, FAR);
const Y: Arg = Arg::number("y", -FAR, FAR);
const WIDTH: Arg = Arg::number("width", 1.0, FAR);
const HEIGHT: Arg = Arg::number("height", 1.0, FAR);
const FONT: Arg = Arg::text("font", 31);
const SIZE: Arg = Arg::number("size", 1.0, 800.0);
const BOLD: Arg = Arg::flag("bold");
const COLOR: Arg = Arg::color("color");
const PAINT: Arg = Arg::color_or_none("color");
const ALIGN: Arg = Arg::choice("align", &["left", "center", "right", "justify"]);
const CONTENT: Arg = Arg::text("text", 5000).required();
const LAYOUT: Arg = Arg::text("layout", 200).required();

const INTRODUCTION: &str = "\
Steps run on the slide the user is looking at. Positions and sizes are in points from the slide's top-left corner; a widescreen slide is usually 960 x 540.
shape is the #id from the slide's shape list, such as #4. Without a list, give the shape's exact full text. To change something a step added, give that step a name and use it as shape.";

pub static ACTIONS: LazyLock<ActionSet> = LazyLock::new(|| {
    ActionSet::new(
        DesignApp::PowerPoint,
        INTRODUCTION,
        [
            action(
                "set_text",
                "replace the text; a line break starts a new paragraph. Use row and column, counted from 1, for a table cell.",
                [SHAPE, CONTENT, Arg::whole("row", 1.0, 75.0), Arg::whole("column", 1.0, 75.0)],
            ),
            action(
                "set_font",
                "change how all text in the shape looks. size is in points.",
                [SHAPE, FONT, SIZE, BOLD, Arg::flag("italic"), Arg::flag("underline"), COLOR, ALIGN],
            )
            .needs_optional(),
            action("set_fill", "change the shape's fill.", [SHAPE, PAINT.required()]),
            action(
                "set_line",
                "change the shape's outline. width is in points.",
                [SHAPE, PAINT.required(), Arg::number("width", 0.25, 100.0)],
            ),
            action("place", "move or resize the shape.", [SHAPE, X, Y, WIDTH, HEIGHT]).needs_optional(),
            action(
                "set_order",
                "bring the shape in front of everything or send it behind everything.",
                [SHAPE, Arg::choice("to", &["front", "back"]).required()],
            ),
            action("delete", "remove the shape.", [SHAPE]),
            action(
                "add_text",
                "add a text box.",
                [CONTENT, X.required(), Y.required(), WIDTH.required(), NAME, FONT, SIZE, BOLD, COLOR, ALIGN],
            ),
            action(
                "add_shape",
                "add a shape.",
                [
                    Arg::choice("kind", &["rectangle", "rounded_rectangle", "ellipse", "triangle", "right_arrow"]).required(),
                    X.required(),
                    Y.required(),
                    WIDTH.required(),
                    HEIGHT.required(),
                    NAME,
                    PAINT,
                ],
            ),
            action(
                "add_image",
                "insert one of the listed pictures. Give only width or only height to keep its proportions.",
                [Arg::text("picture", 260).required(), X.required(), Y.required(), WIDTH, HEIGHT, NAME],
            ),
            action("set_background", "give this slide a plain background color.", [COLOR.required()]),
            action("set_layout", "switch this slide to one of the listed layouts.", [LAYOUT]),
            action("add_slide", "add a slide after this one; later steps run on it.", [LAYOUT]),
            action("go_to_slide", "run later steps on another slide.", [Arg::whole("number", 1.0, 10000.0).required()]),
        ],
    )
});

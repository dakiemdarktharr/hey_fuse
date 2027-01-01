use std::sync::LazyLock;

use fuse_contracts::DesignApp;

use crate::actions::{ActionSet, Arg, action};

const FAR: f64 = 100_000.0;
const NODE: Arg = Arg::text("node", 200).required();
const PARENT: Arg = Arg::text("parent", 200);
const NAME: Arg = Arg::text("name", 60);
const CONTENT: Arg = Arg::text("text", 5000).required();
const COLOR: Arg = Arg::color("color");
const PAINT: Arg = Arg::color_or_none("color");
const RADIUS: Arg = Arg::number("radius", 0.0, FAR);
const FONT: Arg = Arg::text("font", 80);
const STYLE: Arg = Arg::text("style", 80);
const SIZE: Arg = Arg::number("size", 1.0, 1000.0);
const ALIGN: Arg = Arg::choice("align", &["left", "center", "right", "justify"]);
const X: Arg = Arg::number("x", -FAR, FAR);
const Y: Arg = Arg::number("y", -FAR, FAR);
const WIDTH: Arg = Arg::number("width", 0.01, FAR);
const HEIGHT: Arg = Arg::number("height", 0.01, FAR);

const INTRODUCTION: &str = "\
Steps run on the open Figma page. Positions and sizes are in pixels; x and y count from the top-left corner of the layer it is inside.
node and parent are the #id from the layer list, such as #12:34. To change something a step added, give that step a name and use it as node or parent.
Layers inside an auto layout frame are positioned by that frame: use set_spacing on the frame instead of place.";

pub static ACTIONS: LazyLock<ActionSet> = LazyLock::new(|| {
    ActionSet::new(
        DesignApp::FigmaWeb,
        INTRODUCTION,
        [
            action("set_text", "replace the text; a line break starts a new line.", [NODE, CONTENT]),
            action(
                "set_font",
                "change how all text in the layer looks. font is a family such as Inter, style is its weight such as Bold or Semi Bold.",
                [NODE, FONT, STYLE, SIZE, COLOR, ALIGN],
            )
            .needs_optional(),
            action("set_fill", "change the layer's fill.", [NODE, PAINT.required()]),
            action("set_stroke", "change the layer's outline.", [NODE, PAINT.required(), Arg::number("width", 0.0, 1000.0)]),
            action("place", "move or resize the layer.", [NODE, X, Y, WIDTH, HEIGHT]).needs_optional(),
            action("set_radius", "round the layer's corners.", [NODE, RADIUS.required()]),
            action(
                "set_opacity",
                "change how see-through the layer is; 100 is solid.",
                [NODE, Arg::number("percent", 0.0, 100.0).required()],
            ),
            action(
                "set_spacing",
                "change the gap between children and the padding of an auto layout frame.",
                [NODE, Arg::number("gap", -1000.0, 10000.0), Arg::number("padding", 0.0, 10000.0)],
            )
            .needs_optional(),
            action(
                "set_order",
                "bring the layer in front of its neighbors or send it behind them.",
                [NODE, Arg::choice("to", &["front", "back"]).required()],
            ),
            action("delete", "remove the layer.", [NODE]),
            action(
                "add_text",
                "add a text layer. Without parent it goes on the page itself.",
                [CONTENT, X.required(), Y.required(), WIDTH, PARENT, NAME, FONT, STYLE, SIZE, COLOR, ALIGN],
            ),
            action(
                "add_shape",
                "add a shape or an empty frame.",
                [
                    Arg::choice("kind", &["rectangle", "ellipse", "frame"]).required(),
                    X.required(),
                    Y.required(),
                    WIDTH.required(),
                    HEIGHT.required(),
                    PARENT,
                    NAME,
                    PAINT,
                    RADIUS,
                ],
            ),
            action(
                "add_image",
                "insert one of the listed pictures. Give only width or only height to keep its proportions.",
                [Arg::text("picture", 260).required(), X.required(), Y.required(), WIDTH, HEIGHT, PARENT, NAME],
            ),
        ],
    )
});

#[test]
fn a_color_with_a_trailing_line_feed_stops_the_whole_plan() {
    use crate::testing::{plan, step};
    let first = step("place", &[("node", "#1"), ("x", "99")]);
    let fill = step("set_fill", &[("node", "#1"), ("color", "#FFFFFF\n")]);
    assert!(ACTIONS.check(&plan(DesignApp::FigmaWeb, &[first, fill])).is_err());
}

#[test]
fn optional_layer_details_must_have_text_when_supplied() {
    use crate::testing::{plan, step};
    let check = |steps: &[fuse_contracts::EditStep]| ACTIONS.check(&plan(DesignApp::FigmaWeb, steps));
    let first = step("place", &[("node", "#1"), ("x", "99")]);
    let add = step("add_text", &[("text", "Hello"), ("x", "5"), ("y", "10")]);
    assert_eq!(check(&[first.clone(), add]).unwrap().len(), 2);
    for field in ["name", "font", "style", "parent"] {
        let blank = step("add_text", &[("text", "Hello"), ("x", "5"), ("y", "10"), (field, " ")]);
        assert!(check(&[first.clone(), blank]).is_err());
    }
}

use std::sync::LazyLock;

use fuse_contracts::DesignApp;

use crate::actions::{ActionSet, Arg, action};

const FAR: f64 = 100_000.0;
const OBJECT: Arg = Arg::text("object", 200).required();
const NAME: Arg = Arg::text("name", 60);
const COLOR: Arg = Arg::color("color");
const POWER: Arg = Arg::number("power", 0.0, 1e7);
const WORDS: Arg = Arg::text("text", 2000).required();
const SIZE: Arg = length("size");

const fn length(name: &'static str) -> Arg {
    Arg::number(name, 0.0001, FAR)
}
const fn share(name: &'static str) -> Arg {
    Arg::number(name, 0.0, 1.0)
}
const fn axis(name: &'static str) -> Arg {
    Arg::number(name, -FAR, FAR)
}
const fn angle(name: &'static str) -> Arg {
    Arg::number(name, -3600.0, 3600.0)
}
const X: Arg = axis("x").required();
const Y: Arg = axis("y").required();
const Z: Arg = axis("z").required();

const INTRODUCTION: &str = "\
Steps run on the open scene in Object Mode. Positions and sizes are in meters, Z is up, angles are in degrees.
object is the exact name from the scene's object list. To change something a step added, give that step a name and use it as object.";

pub static ACTIONS: LazyLock<ActionSet> = LazyLock::new(|| {
    ActionSet::new(
        DesignApp::Blender,
        INTRODUCTION,
        [
            action("move", "put the object at this position. Axes left out stay as they are.", [OBJECT, axis("x"), axis("y"), axis("z")])
                .needs_optional(),
            action(
                "rotate",
                "turn the object to these angles. Axes left out stay as they are.",
                [OBJECT, angle("x"), angle("y"), angle("z")],
            )
            .needs_optional(),
            action(
                "resize",
                "set the size along X, Y and Z, or make the whole object factor times as big. Give factor or sizes, not both.",
                [OBJECT, length("width"), length("depth"), length("height"), Arg::number("factor", 0.001, 1000.0)],
            )
            .needs_optional(),
            action("set_material", "change the object's plain material.", [OBJECT, COLOR, share("metallic"), share("roughness")])
                .needs_optional(),
            action(
                "add_object",
                "add a simple shape. size is its width.",
                [Arg::choice("kind", &["cube", "sphere", "cylinder", "cone", "plane"]).required(), X, Y, Z, SIZE, NAME],
            ),
            action("add_text", "add a 3D text lying flat; rotate x to 90 to stand it up.", [WORDS, X, Y, Z, SIZE, NAME]),
            action("set_text", "replace the words of a 3D text.", [OBJECT, WORDS]),
            action(
                "add_light",
                "add a light. power is in watts; a sun uses about 1 to 10, other lights about 100 to 1000.",
                [Arg::choice("kind", &["point", "sun", "spot", "area"]).required(), X, Y, Z, POWER, COLOR, NAME],
            ),
            action("set_light", "change a light.", [OBJECT, POWER, COLOR]).needs_optional(),
            action("aim", "turn a camera or light to face this position.", [OBJECT, X, Y, Z]),
            action("set_lens", "change a camera's focal length.", [OBJECT, Arg::number("millimeters", 1.0, 5000.0).required()]),
            action("smooth", "shade the object smooth or flat.", [OBJECT, Arg::flag("on").required()]),
            action(
                "bevel",
                "round the object's edges.",
                [OBJECT, Arg::number("width", 0.0, FAR).required(), Arg::whole("segments", 1.0, 20.0)],
            ),
            action("subdivide", "make the object's surface finer and rounder.", [OBJECT, Arg::whole("levels", 0.0, 4.0).required()]),
            action("delete", "remove the object.", [OBJECT]),
            action("set_background", "change the world's plain background.", [COLOR, Arg::number("strength", 0.0, 1000.0)])
                .needs_optional(),
        ],
    )
});

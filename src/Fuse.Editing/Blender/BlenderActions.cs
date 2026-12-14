using Fuse.Contracts;

namespace Fuse.Editing.Blender;

internal static class BlenderActions
{
    private const double Far = 100000;
    private static Arg Object => new("object", ArgKind.Text, Required: true);
    private static Arg Name => new("name", ArgKind.Text, MaxLength: 60);
    private static Arg Color => new("color", ArgKind.Color);
    private static Arg Power => new("power", ArgKind.Number, Min: 0, Max: 1e7);
    private static Arg Length(string name) => new(name, ArgKind.Number, Min: 0.0001, Max: Far);
    private static Arg Share(string name) => new(name, ArgKind.Number, Min: 0, Max: 1);
    private static Arg Axis(string name, bool required = false, double limit = Far) => new(name, ArgKind.Number, required, -limit, limit);

    public static readonly ActionSet All = new(DesignApp.Blender, """
        Steps run on the open scene in Object Mode. Positions and sizes are in meters, Z is up, angles are in degrees.
        object is the exact name from the scene's object list. To change something a step added, give that step a name and use it as object.
        """,
        new("move", "put the object at this position. Axes left out stay as they are.", [Object, Axis("x"), Axis("y"), Axis("z")], NeedsOptional: true),
        new("rotate", "turn the object to these angles. Axes left out stay as they are.",
            [Object, Axis("x", limit: 3600), Axis("y", limit: 3600), Axis("z", limit: 3600)], NeedsOptional: true),
        new("resize", "set the size along X, Y and Z, or make the whole object factor times as big. Give factor or sizes, not both.",
            [Object, Length("width"), Length("depth"), Length("height"), new("factor", ArgKind.Number, Min: 0.001, Max: 1000)], NeedsOptional: true),
        new("set_material", "change the object's plain material.", [Object, Color, Share("metallic"), Share("roughness")], NeedsOptional: true),
        new("add_object", "add a simple shape. size is its width.",
            [new("kind", ArgKind.Choice, Required: true, Choices: ["cube", "sphere", "cylinder", "cone", "plane"]), Axis("x", true), Axis("y", true), Axis("z", true), Length("size"), Name]),
        new("add_text", "add a 3D text lying flat; rotate x to 90 to stand it up.",
            [new("text", ArgKind.Text, Required: true, MaxLength: 2000), Axis("x", true), Axis("y", true), Axis("z", true), Length("size"), Name]),
        new("set_text", "replace the words of a 3D text.", [Object, new("text", ArgKind.Text, Required: true, MaxLength: 2000)]),
        new("add_light", "add a light. power is in watts; a sun uses about 1 to 10, other lights about 100 to 1000.",
            [new("kind", ArgKind.Choice, Required: true, Choices: ["point", "sun", "spot", "area"]), Axis("x", true), Axis("y", true), Axis("z", true), Power, Color, Name]),
        new("set_light", "change a light.", [Object, Power, Color], NeedsOptional: true),
        new("aim", "turn a camera or light to face this position.", [Object, Axis("x", true), Axis("y", true), Axis("z", true)]),
        new("set_lens", "change a camera's focal length.", [Object, new("millimeters", ArgKind.Number, Required: true, Min: 1, Max: 5000)]),
        new("smooth", "shade the object smooth or flat.", [Object, new("on", ArgKind.Flag, Required: true)]),
        new("bevel", "round the object's edges.",
            [Object, new("width", ArgKind.Number, Required: true, Min: 0, Max: Far), new("segments", ArgKind.Number, Min: 1, Max: 20, Whole: true)]),
        new("subdivide", "make the object's surface finer and rounder.", [Object, new("levels", ArgKind.Number, Required: true, Min: 0, Max: 4, Whole: true)]),
        new("delete", "remove the object.", [Object]),
        new("set_background", "change the world's plain background.", [Color, new("strength", ArgKind.Number, Min: 0, Max: 1000)], NeedsOptional: true));
}

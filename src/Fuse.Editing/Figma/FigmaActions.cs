using Fuse.Contracts;

namespace Fuse.Editing.Figma;

internal static class FigmaActions
{
    private const double Far = 100000;
    private static Arg Node => new("node", ArgKind.Text, Required: true);
    private static Arg Parent => new("parent", ArgKind.Text);
    private static Arg Name => new("name", ArgKind.Text, MaxLength: 60);
    private static Arg Place(string name, bool required = false) => new(name, ArgKind.Number, required, -Far, Far);
    private static Arg Length(string name, bool required = false) => new(name, ArgKind.Number, required, 0.01, Far);
    private static Arg Radius(bool required = false) => new("radius", ArgKind.Number, required, 0, Far);
    private static Arg Content => new("text", ArgKind.Text, Required: true, MaxLength: 5000);
    private static Arg Color => new("color", ArgKind.Color);
    private static Arg Paint(bool required = false) => new("color", ArgKind.ColorOrNone, required);
    private static Arg[] Letters =>
    [
        new("font", ArgKind.Text, MaxLength: 80), new("style", ArgKind.Text, MaxLength: 80), new("size", ArgKind.Number, Min: 1, Max: 1000), Color,
        new("align", ArgKind.Choice, Choices: ["left", "center", "right", "justify"]),
    ];

    public static readonly ActionSet All = new(DesignApp.FigmaWeb, """
        Steps run on the open Figma page. Positions and sizes are in pixels; x and y count from the top-left corner of the layer it is inside.
        node and parent are the #id from the layer list, such as #12:34. To change something a step added, give that step a name and use it as node or parent.
        Layers inside an auto layout frame are positioned by that frame: use set_spacing on the frame instead of place.
        """,
        new("set_text", "replace the text; a line break starts a new line.", [Node, Content]),
        new("set_font", "change how all text in the layer looks. font is a family such as Inter, style is its weight such as Bold or Semi Bold.", [Node, .. Letters], NeedsOptional: true),
        new("set_fill", "change the layer's fill.", [Node, Paint(true)]),
        new("set_stroke", "change the layer's outline.", [Node, Paint(true), new("width", ArgKind.Number, Min: 0, Max: 1000)]),
        new("place", "move or resize the layer.", [Node, Place("x"), Place("y"), Length("width"), Length("height")], NeedsOptional: true),
        new("set_radius", "round the layer's corners.", [Node, Radius(true)]),
        new("set_opacity", "change how see-through the layer is; 100 is solid.", [Node, new("percent", ArgKind.Number, Required: true, Min: 0, Max: 100)]),
        new("set_spacing", "change the gap between children and the padding of an auto layout frame.",
            [Node, new("gap", ArgKind.Number, Min: -1000, Max: 10000), new("padding", ArgKind.Number, Min: 0, Max: 10000)], NeedsOptional: true),
        new("set_order", "bring the layer in front of its neighbors or send it behind them.", [Node, new("to", ArgKind.Choice, Required: true, Choices: ["front", "back"])]),
        new("delete", "remove the layer.", [Node]),
        new("add_text", "add a text layer. Without parent it goes on the page itself.", [Content, Place("x", true), Place("y", true), Length("width"), Parent, Name, .. Letters]),
        new("add_shape", "add a shape or an empty frame.",
            [new("kind", ArgKind.Choice, Required: true, Choices: ["rectangle", "ellipse", "frame"]), Place("x", true), Place("y", true), Length("width", true), Length("height", true),
             Parent, Name, Paint(), Radius()]),
        new("add_image", "insert one of the listed pictures. Give only width or only height to keep its proportions.",
            [new("picture", ArgKind.Text, Required: true, MaxLength: 260), Place("x", true), Place("y", true), Length("width"), Length("height"), Parent, Name]));
}

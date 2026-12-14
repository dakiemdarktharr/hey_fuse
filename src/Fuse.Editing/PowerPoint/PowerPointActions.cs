using Fuse.Contracts;

namespace Fuse.Editing.PowerPoint;

internal static class PowerPointActions
{
    private const double Far = 5000;
    private static Arg Shape => new("shape", ArgKind.Text, Required: true, MaxLength: 5000);
    private static Arg Name => new("name", ArgKind.Text, MaxLength: 60);
    private static Arg X => new("x", ArgKind.Number, Min: -Far, Max: Far);
    private static Arg Y => new("y", ArgKind.Number, Min: -Far, Max: Far);
    private static Arg Width => new("width", ArgKind.Number, Min: 1, Max: Far);
    private static Arg Height => new("height", ArgKind.Number, Min: 1, Max: Far);
    private static Arg Font => new("font", ArgKind.Text, MaxLength: 31);
    private static Arg Size => new("size", ArgKind.Number, Min: 1, Max: 800);
    private static Arg Bold => new("bold", ArgKind.Flag);
    private static Arg Color => new("color", ArgKind.Color);
    private static Arg Align => new("align", ArgKind.Choice, Choices: ["left", "center", "right", "justify"]);
    private static Arg Content => new("text", ArgKind.Text, Required: true, MaxLength: 5000);

    public static readonly ActionSet All = new(DesignApp.PowerPoint, """
        Steps run on the slide the user is looking at. Positions and sizes are in points from the slide's top-left corner; a widescreen slide is usually 960 x 540.
        shape is the #id from the slide's shape list, such as #4. Without a list, give the shape's exact full text. To change something a step added, give that step a name and use it as shape.
        """,
        new("set_text", "replace the text; a line break starts a new paragraph. Use row and column, counted from 1, for a table cell.",
            [Shape, Content, new("row", ArgKind.Number, Min: 1, Max: 75, Whole: true), new("column", ArgKind.Number, Min: 1, Max: 75, Whole: true)]),
        new("set_font", "change how all text in the shape looks. size is in points.",
            [Shape, Font, Size, Bold, new("italic", ArgKind.Flag), new("underline", ArgKind.Flag), Color, Align], NeedsOptional: true),
        new("set_fill", "change the shape's fill.", [Shape, new("color", ArgKind.ColorOrNone, Required: true)]),
        new("set_line", "change the shape's outline. width is in points.",
            [Shape, new("color", ArgKind.ColorOrNone, Required: true), new("width", ArgKind.Number, Min: 0.25, Max: 100)]),
        new("place", "move or resize the shape.", [Shape, X, Y, Width, Height], NeedsOptional: true),
        new("set_order", "bring the shape in front of everything or send it behind everything.",
            [Shape, new("to", ArgKind.Choice, Required: true, Choices: ["front", "back"])]),
        new("delete", "remove the shape.", [Shape]),
        new("add_text", "add a text box.",
            [Content, X with { Required = true }, Y with { Required = true }, Width with { Required = true }, Name, Font, Size, Bold, Color, Align]),
        new("add_shape", "add a shape.",
            [new("kind", ArgKind.Choice, Required: true, Choices: ["rectangle", "rounded_rectangle", "ellipse", "triangle", "right_arrow"]),
             X with { Required = true }, Y with { Required = true }, Width with { Required = true }, Height with { Required = true }, Name, new("color", ArgKind.ColorOrNone)]),
        new("add_image", "insert one of the listed pictures. Give only width or only height to keep its proportions.",
            [new("picture", ArgKind.Text, Required: true, MaxLength: 260), X with { Required = true }, Y with { Required = true }, Width, Height, Name]),
        new("set_background", "give this slide a plain background color.", [new("color", ArgKind.Color, Required: true)]),
        new("set_layout", "switch this slide to one of the listed layouts.", [new("layout", ArgKind.Text, Required: true)]),
        new("add_slide", "add a slide after this one; later steps run on it.", [new("layout", ArgKind.Text, Required: true)]),
        new("go_to_slide", "run later steps on another slide.", [new("number", ArgKind.Number, Required: true, Min: 1, Max: 10000, Whole: true)]));
}

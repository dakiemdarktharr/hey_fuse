using Fuse.Contracts;
using Fuse.Editing.PowerPoint;

namespace Fuse.Editing.Tests;

public class ActionSetTests
{
    private static IReadOnlyList<CheckedStep> Check(params EditStep[] steps) =>
        PowerPointActions.All.Check(new EditPlan("s", DesignApp.PowerPoint, steps));

    internal static EditStep Step(string action, params (string Name, string Value)[] arguments) =>
        new(action, action, arguments.ToDictionary(a => a.Name, a => a.Value));

    [Fact]
    public void A_color_with_a_trailing_line_feed_stops_the_whole_plan()
    {
        var move = Step("place", ("node", "#1"), ("x", "99"));
        var paint = Step("set_fill", ("node", "#1"), ("color", "#FFFFFF\n"));
        Assert.Throws<EditException>(() => Figma.FigmaActions.All.Check(new EditPlan("s", DesignApp.FigmaWeb, [move, paint])));
    }

    [Fact]
    public void Accepts_listed_actions_and_reads_values()
    {
        var steps = Check(Step("place", ("shape", "#4"), ("x", "12.5"), ("width", "200")), Step("set_fill", ("shape", "#4"), ("color", "none")));
        Assert.Equal(12.5, steps[0].NumberOrNull("x"));
        Assert.Null(steps[0].NumberOrNull("y"));
        Assert.Equal("none", steps[1].Text("color"));
    }

    public static TheoryData<string, string, string> BadArguments => new()
    {
        { "run_macro", "shape", "#4" },
        { "set_fill", "colour", "#FFFFFF" },
        { "set_fill", "color", "#FFFFFF\n" },
        { "set_fill", "color", "red" },
        { "set_fill", "color", "#FFFFFF; x" },
        { "place", "x", "NaN" },
        { "place", "x", "1e9" },
        { "place", "x", "12,5" },
        { "place", "width", "0" },
        { "place", "width", "999999" },
        { "set_font", "bold", "yes" },
        { "set_font", "align", "middle" },
        { "set_font", "size", "-4" },
        { "set_font", "font", "a\u0000b" },
        { "set_order", "to", "FRONT" },
    };

    [Theory, MemberData(nameof(BadArguments))]
    public void Rejects_what_the_model_must_not_send(string action, string name, string value)
    {
        var arguments = new Dictionary<string, string> { ["shape"] = "#4", [name] = value };
        var e = Assert.Throws<EditException>(() => Check(new EditStep("d", action, arguments)));
        Assert.Contains("nothing was changed", e.UserMessage);
    }

    [Fact]
    public void Optional_layer_details_must_have_text_when_supplied()
    {
        var first = Step("place", ("node", "#1"), ("x", "99"));
        var add = Step("add_text", ("text", "Hello"), ("x", "5"), ("y", "10"));
        Assert.Equal(2, Figma.FigmaActions.All.Check(new EditPlan("s", DesignApp.FigmaWeb, [first, add])).Count);
        foreach (var field in new[] { "name", "font", "style", "parent" })
        {
            var blank = Step("add_text", ("text", "Hello"), ("x", "5"), ("y", "10"), (field, " "));
            Assert.Throws<EditException>(() => Figma.FigmaActions.All.Check(new EditPlan("s", DesignApp.FigmaWeb, [first, blank])));
        }
    }

    [Fact]
    public void An_explicit_Blender_object_name_cannot_be_blank()
    {
        var add = Step("add_object", ("kind", "cube"), ("x", "0"), ("y", "0"), ("z", "0"), ("name", " "));
        Assert.Throws<EditException>(() => Blender.BlenderActions.All.Check(new EditPlan("s", DesignApp.Blender, [add])));
    }

    [Fact]
    public void A_mixed_Blender_resize_rejects_the_whole_plan()
    {
        var move = Step("move", ("object", "Cube"), ("x", "1"));
        foreach (var axis in new[] { "width", "depth", "height" })
        {
            var resize = Step("resize", ("object", "Cube"), (axis, "3"), ("factor", "2"));
            Assert.Throws<EditException>(() => Blender.BlenderActions.All.Check(new EditPlan("s", DesignApp.Blender, [move, resize])));
        }
        var by = Step("resize", ("object", "Cube"), ("factor", "2"));
        var to = Step("resize", ("object", "Cube"), ("width", "3"), ("height", "4"));
        Assert.Equal(2, Blender.BlenderActions.All.Check(new EditPlan("s", DesignApp.Blender, [by, to])).Count);
    }

    [Fact]
    public void Rejects_steps_that_lack_something()
    {
        Assert.Throws<EditException>(() => Check(Step("set_fill", ("color", "#FFFFFF"))));
        Assert.Throws<EditException>(() => Check(Step("place", ("shape", "#4"))));
        Assert.Throws<EditException>(() => Check(Step("set_text", ("shape", "#4"), ("text", "  "))));
    }

    [Fact]
    public void Rejects_plans_for_another_app_and_plans_of_the_wrong_length()
    {
        var step = Step("delete", ("shape", "#4"));
        Assert.Throws<EditException>(() => PowerPointActions.All.Check(new EditPlan("s", DesignApp.Blender, [step])));
        Assert.Throws<EditException>(() => Check());
        Assert.Throws<EditException>(() => Check([.. Enumerable.Repeat(step, ActionSet.MaxSteps + 1)]));
    }

    [Fact]
    public void Guide_names_every_action_and_marks_optional_arguments()
    {
        var guide = PowerPointActions.All.Guide;
        Assert.Contains("- set_text(shape, text, row?, column?):", guide);
        Assert.Contains("to=front|back", guide);
        Assert.Contains("color=color|none", guide);
    }

    [Theory]
    [InlineData("#FF8000", 0x0080FF)]
    [InlineData("#0000FF", 0xFF0000)]
    public void Colors_convert_to_the_order_office_uses_and_back(string hex, int office)
    {
        Assert.Equal(office, PowerPointSession.Bgr(hex));
        Assert.Equal(hex, PowerPointSession.Hex(office));
    }

    [Fact]
    public void Knows_which_fonts_are_installed()
    {
        Assert.True(InstalledFonts.Has("Arial"));
        Assert.False(InstalledFonts.Has("Fuse No Such Font"));
    }

    [Theory]
    [InlineData("", "", 0)]
    [InlineData("", "Fill", 1)]
    [InlineData("Typing", "Fill,Typing", 1)]
    [InlineData("Typing", "Typing,Expand,Fill,Typing", 3)]
    [InlineData("C,B,A", "E,D,C", 2)]
    [InlineData("C,B,A", "F,E,D", 3)]
    public void Counts_the_undo_entries_a_plan_added(string before, string after, int added)
    {
        static string[] List(string s) => s.Split(',', StringSplitOptions.RemoveEmptyEntries);
        Assert.Equal(added, PowerPointEditor.AddedEntries(List(before), List(after)));
    }
}

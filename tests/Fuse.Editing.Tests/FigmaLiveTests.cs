using Fuse.Contracts;
using Fuse.Editing.Figma;
using static Fuse.Editing.Tests.ActionSetTests;

namespace Fuse.Editing.Tests;

/// <summary>
/// The real Figma. Needs a person: open a new empty design file, run the plugin from plugins/figma, and enter the code
/// from .tools/tmp/figma-code-to-type.txt. Only touches layers it added itself.
/// </summary>
public sealed class FigmaLiveTests
{
    [LiveFact("figma")]
    public async Task Edits_and_undoes_in_the_real_figma()
    {
        using var editor = new FigmaEditor(() => UiLanguage.English, new PictureShelf(), codeFile: @"D:\heyfuse\.tools\tmp\figma-code.txt");
        editor.Start();
        File.WriteAllText(@"D:\heyfuse\.tools\tmp\figma-code-to-type.txt", editor.ConnectionCode); // the other file is protected
        for (var i = 0; !await editor.IsAvailableAsync(); i++)
        {
            Assert.True(i < 1800, "Nobody connected the plugin in 15 minutes.");
            await Task.Delay(500);
        }
        var before = await editor.DescribeAsync();
        Assert.Contains("Nothing is in view.", before); // never somebody's design

        EditStep[] steps =
        [
            Step("add_shape", ("kind", "frame"), ("x", "0"), ("y", "0"), ("width", "400"), ("height", "300"), ("name", "Card"), ("color", "#F6E58D"), ("radius", "12")),
            Step("add_text", ("text", "Xin chào\nFuse"), ("x", "24"), ("y", "24"), ("parent", "Card"), ("name", "Title"), ("font", "Inter"), ("style", "Bold"), ("size", "32")),
            Step("add_shape", ("kind", "ellipse"), ("x", "24"), ("y", "160"), ("width", "80"), ("height", "80"), ("parent", "Card"), ("name", "Dot"), ("color", "#0A3D62")),
            Step("set_text", ("node", "Title"), ("text", "Chào bạn\nFigma")),
            Step("place", ("node", "Dot"), ("x", "200")),
            Step("set_opacity", ("node", "Dot"), ("percent", "60")),
            Step("set_order", ("node", "Dot"), ("to", "back")),
        ];
        var done = new List<EditStep>();
        await foreach (var step in editor.ApplyAsync(new EditPlan("s", DesignApp.FigmaWeb, steps))) done.Add(step);
        Assert.Equal(steps, done);
        var after = await editor.DescribeAsync();
        Assert.Contains("Chào bạn\\nFigma\" font Inter Bold 32", after);
        Assert.Contains("\"Dot\" 200,160,80,80 fill #0A3D62", after);

        await editor.UndoLastPlanAsync();
        Assert.Equal(before, await editor.DescribeAsync());
    }
}

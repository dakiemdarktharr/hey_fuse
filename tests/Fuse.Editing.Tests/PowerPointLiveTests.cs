using System.Diagnostics;
using Fuse.Contracts;
using Fuse.Editing.PowerPoint;
using static Fuse.Editing.Tests.ActionSetTests;

namespace Fuse.Editing.Tests;

/// <summary>Runs in the real Microsoft PowerPoint, on a presentation made here. Refuses to start while PowerPoint is already open.</summary>
public sealed class PowerPointLiveTests : IAsyncLifetime
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-ppt-").FullName;
    private readonly PictureShelf _pictures = new();
    private readonly PowerPointEditor _editor;
    private string _file = "";
    private int _process;

    public PowerPointLiveTests() => _editor = new PowerPointEditor(() => UiLanguage.English, _pictures, TimeSpan.FromMilliseconds(50));

    public async Task InitializeAsync()
    {
        if (Process.GetProcessesByName("POWERPNT").Length > 0) throw new InvalidOperationException("PowerPoint is open. Close it yourself before running these tests.");
        _file = Path.Combine(_folder, "deck.pptx");
        await OfficeThread.Once(() =>
        {
            dynamic app = Activator.CreateInstance(Type.GetTypeFromProgID("PowerPoint.Application")!)!;
            dynamic deck = app.Presentations.Add(-1);
            dynamic slide = deck.Slides.AddSlide(1, deck.SlideMaster.CustomLayouts.Item(2));
            slide.Shapes.Item(1).TextFrame.TextRange.Text = "Doanh thu quý 3";
            dynamic body = slide.Shapes.Item(2);
            body.TextFrame.TextRange.Text = "Tổng quan\rTăng 12% so với quý trước";
            body.TextFrame.TextRange.Paragraphs(1, 1).Font.Bold = -1;
            body.TextFrame.TextRange.Paragraphs(1, 1).Font.Size = 40;
            body.TextFrame.TextRange.Paragraphs(2, 1).Characters(1, 8).Font.Color.RGB = 255;
            dynamic table = slide.Shapes.AddTable(2, 2, 600, 300, 300, 80);
            table.Table.Cell(1, 1).Shape.TextFrame.TextRange.Text = "Tháng";
            dynamic a = slide.Shapes.AddShape(1, 50, 400, 60, 60);
            dynamic b = slide.Shapes.AddShape(9, 150, 400, 60, 60);
            b.TextFrame.TextRange.Text = "B";
            a.Name = "Left";
            b.Name = "Right";
            slide.Shapes.Range(new[] { "Left", "Right" }).Group();
            deck.Slides.AddSlide(2, deck.SlideMaster.CustomLayouts.Item(6)).Shapes.Item(1).TextFrame.TextRange.Text = "Slide hai";
            deck.Windows.Item(1).View.GotoSlide(1);
            deck.SaveAs(_file);
            return true;
        });
        _process = Process.GetProcessesByName("POWERPNT").Single().Id;
    }

    public async Task DisposeAsync()
    {
        if (_process == 0) return;
        await WithDeck((app, deck) =>
        {
            deck.Saved = -1;
            deck.Close();
            if ((int)app.Presentations.Count == 0) app.Quit();
            return true;
        });
        using (var process = Process.GetProcesses().FirstOrDefault(p => p.Id == _process))
            Assert.True(process is null || process.WaitForExit(20_000), "PowerPoint stayed open, so something still holds on to it.");
        Directory.Delete(_folder, true);
    }

    private Task<T> WithDeck<T>(Func<dynamic, dynamic, T> work) => OfficeThread.Once<T>(() =>
    {
        dynamic app = Activator.CreateInstance(Type.GetTypeFromProgID("PowerPoint.Application")!)!;
        for (var i = 1; i <= (int)app.Presentations.Count; i++)
            if ((string)app.Presentations.Item(i).FullName == _file) return (T)work(app, app.Presentations.Item(i));
        throw new InvalidOperationException("The test presentation is gone.");
    });

    /// <summary>What PowerPoint draws, which does not depend on Fuse's own comparison.</summary>
    private async Task<byte[][]> Picture(string keepAs)
    {
        var count = await WithDeck((_, deck) =>
        {
            for (var i = 1; i <= (int)deck.Slides.Count; i++) deck.Slides.Item(i).Export(Path.Combine(_folder, $"{keepAs}{i}.png"), "PNG", 960, 540);
            return (int)deck.Slides.Count;
        });
        if (Environment.GetEnvironmentVariable("FUSE_LIVE_PICTURES") is { Length: > 0 } keep)
            for (var i = 1; i <= count; i++) File.Copy(Path.Combine(_folder, $"{keepAs}{i}.png"), Path.Combine(keep, $"ppt-{keepAs}{i}.png"), true);
        return [.. Enumerable.Range(1, count).Select(i => File.ReadAllBytes(Path.Combine(_folder, $"{keepAs}{i}.png")))];
    }

    private async Task<List<EditStep>> Apply(params EditStep[] steps)
    {
        var done = new List<EditStep>();
        await foreach (var step in _editor.ApplyAsync(new EditPlan("s", DesignApp.PowerPoint, steps))) done.Add(step);
        return done;
    }

    private Task<string> Title() => WithDeck((_, deck) => (string)deck.Slides.Item(1).Shapes.Item(1).TextFrame.TextRange.Text);

    private static string Id(string description, string contains) =>
        description.Split('\n').Single(l => l.StartsWith('#') && l.Contains(contains)).Split(' ')[0];

    [LiveFact("powerpoint")]
    public async Task Every_action_shows_up_and_one_undo_restores_the_slides()
    {
        Assert.True(await _editor.IsAvailableAsync());
        var picture = Path.Combine(_folder, "dot.png");
        File.WriteAllBytes(picture, PictureShelfTests.Png);
        _pictures.Add(picture);
        var before = await Picture("before");
        var text = await _editor.DescribeAsync();
        Assert.Contains("Slide 1 of 2, 960 x 540 points", text);
        var (title, body, table, right) = (Id(text, "Doanh thu"), Id(text, "Tổng quan"), Id(text, "table of"), Id(text, "\"Right\""));

        EditStep[] steps =
        [
            Step("set_text", ("shape", title), ("text", "Doanh thu tăng 12%")),
            Step("set_font", ("shape", title), ("font", "Arial"), ("size", "48"), ("bold", "true"), ("italic", "true"), ("underline", "true"), ("color", "#0A3D62"), ("align", "center")),
            Step("set_text", ("shape", body), ("text", "Tóm tắt\nMạnh nhất ở miền Nam")),
            Step("set_text", ("shape", table), ("text", "Vùng"), ("row", "2"), ("column", "2")),
            Step("place", ("shape", body), ("x", "60"), ("y", "130"), ("width", "420"), ("height", "160")),
            Step("set_fill", ("shape", right), ("color", "#E58E26")),
            Step("set_line", ("shape", right), ("color", "#0A3D62"), ("width", "3")),
            Step("set_background", ("color", "#F6E58D")),
            Step("add_shape", ("kind", "rounded_rectangle"), ("x", "500"), ("y", "120"), ("width", "400"), ("height", "150"), ("name", "card"), ("color", "#FFFFFF")),
            Step("add_text", ("text", "Ghi chú"), ("x", "520"), ("y", "140"), ("width", "300"), ("name", "note"), ("size", "28"), ("color", "#333333")),
            Step("set_order", ("shape", "card"), ("to", "back")),
            Step("add_image", ("picture", "dot.png"), ("x", "520"), ("y", "200"), ("width", "40"), ("height", "40"), ("name", "dot")),
            Step("add_slide", ("layout", "Title Only")),
            Step("go_to_slide", ("number", "3")),
            Step("set_text", ("shape", "Slide hai"), ("text", "Slide ba")),
            Step("set_layout", ("layout", "Two Content")),
            Step("delete", ("shape", "Slide ba")),
        ];
        Assert.Equal(steps, await Apply(steps));

        var changed = await _editor.DescribeAsync();
        Assert.Contains("Slide 3 of 3", changed);
        Assert.DoesNotContain("Slide hai", changed);
        var bold = await WithDeck((_, deck) =>
        {
            dynamic lines = deck.Slides.Item(1).Shapes.Item(3).TextFrame.TextRange;
            return $"{lines.Text}|{lines.Paragraphs(1, 1).Font.Bold}|{lines.Paragraphs(2, 1).Font.Bold}|{lines.Paragraphs(1, 1).Font.Size}";
        });
        Assert.Equal("Tóm tắt\rMạnh nhất ở miền Nam|-1|0|40", bold);
        var after = await Picture("after");
        Assert.Equal(3, after.Length);
        Assert.NotEqual(before[0], after[0]);

        await _editor.UndoLastPlanAsync();
        var restored = await Picture("restored");
        Assert.Equal(before.Length, restored.Length);
        for (var i = 0; i < before.Length; i++) Assert.Equal(before[i], restored[i]);
        await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync());
    }

    [LiveFact("powerpoint")]
    public async Task Undo_leaves_the_users_later_changes_alone()
    {
        await Apply(Step("set_text", ("shape", "Doanh thu quý 3"), ("text", "Fuse")));
        await WithDeck((app, deck) =>
        {
            deck.Slides.Item(2).Shapes.Item(1).TextFrame.TextRange.Text = "User";
            app.StartNewUndoEntry();
            return true;
        });
        var e = await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync());
        Assert.Contains("Ctrl+Z", e.UserMessage);
        Assert.Equal("Fuse", await Title());
        Assert.Equal("User", await WithDeck((_, deck) => (string)deck.Slides.Item(2).Shapes.Item(1).TextFrame.TextRange.Text));
    }

    [LiveFact("powerpoint")]
    public async Task Cancelling_keeps_finished_steps_undoable()
    {
        using var stop = new CancellationTokenSource();
        var seen = 0;
        var id = Id(await _editor.DescribeAsync(), "Doanh thu");
        var plan = new EditPlan("s", DesignApp.PowerPoint,
            [Step("set_text", ("shape", id), ("text", "One")), Step("set_text", ("shape", id), ("text", "Two"))]);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var _ in _editor.ApplyAsync(plan, stop.Token)) { seen++; stop.Cancel(); }
        });
        Assert.Equal(1, seen);
        Assert.Equal("One", await Title());
        await _editor.UndoLastPlanAsync();
        Assert.Equal("Doanh thu quý 3", await Title());
    }

    [LiveFact("powerpoint")]
    public async Task Plans_that_cannot_work_change_nothing()
    {
        var first = Step("set_text", ("shape", "Doanh thu quý 3"), ("text", "Changed"));
        (EditStep Step, string Says)[] bad =
        [
            (Step("delete", ("shape", "#999")), "isn't on this slide"),
            (Step("set_font", ("shape", "Doanh thu quý 3"), ("font", "Fuse No Such Font")), "isn't installed"),
            (Step("add_image", ("picture", @"C:\Windows\win.ini"), ("x", "0"), ("y", "0")), "no picture"),
            (Step("set_layout", ("layout", "No such layout")), "no layout"),
        ];
        foreach (var (step, says) in bad) Assert.Contains(says, (await Assert.ThrowsAsync<EditException>(() => Apply(first, step))).UserMessage);
        Assert.Equal("Doanh thu quý 3", await Title());
    }

    [LiveFact("powerpoint")]
    public async Task Plan_runs_on_the_described_slide_after_the_user_moves_on()
    {
        var id = Id(await _editor.DescribeAsync(), "Doanh thu");
        await WithDeck((_, deck) => { deck.Windows.Item(1).View.GotoSlide(2); return true; });
        await Apply(Step("set_text", ("shape", id), ("text", "Right slide")));
        Assert.Equal("Right slide", await Title());
    }

    [LiveFact("powerpoint")]
    public async Task Closing_the_presentation_partway_is_said_plainly()
    {
        var id = Id(await _editor.DescribeAsync(), "Doanh thu");
        var plan = new EditPlan("s", DesignApp.PowerPoint,
            [Step("set_text", ("shape", id), ("text", "One")), Step("set_text", ("shape", id), ("text", "Two"))]);
        var e = await Assert.ThrowsAsync<EditException>(async () =>
        {
            await foreach (var _ in _editor.ApplyAsync(plan))
                await WithDeck((_, deck) => { deck.Saved = -1; deck.Close(); return true; });
        });
        Assert.Contains("closed partway", e.UserMessage);
        await OfficeThread.Once(() =>
        {
            dynamic app = Activator.CreateInstance(Type.GetTypeFromProgID("PowerPoint.Application")!)!;
            app.Presentations.Open(_file);
            return true;
        });
        _process = Process.GetProcessesByName("POWERPNT").Single().Id;
        Assert.Equal("Doanh thu quý 3", await Title());
    }

    [LiveFact("powerpoint")]
    public async Task A_failed_step_keeps_its_own_message_and_the_finished_steps_can_be_undone()
    {
        var id = Id(await _editor.DescribeAsync(), "table of");
        var plan = new EditPlan("s", DesignApp.PowerPoint,
            [Step("place", ("shape", id), ("x", "10")), Step("place", ("shape", id), ("x", "20"))]);
        var e = await Assert.ThrowsAsync<EditException>(async () =>
        {
            await foreach (var _ in _editor.ApplyAsync(plan))
                await WithDeck((app, deck) => { deck.Slides.Item(1).Shapes.Item(3).Delete(); app.StartNewUndoEntry(); return true; });
        });
        Assert.Contains("isn't on this slide", e.UserMessage);
        await _editor.UndoLastPlanAsync();
        Assert.Equal(600, await WithDeck((_, deck) => (double)deck.Slides.Item(1).Shapes.Item(3).Left), 1);
    }
}

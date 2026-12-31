using System.IO;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Tests;

/// <summary>What leaves the PC is seen first, damaged pictures do not lock a box, and a command typed by its name is run.</summary>
public partial class OverlayTests
{
    private static Screenshot Shot => Samples.Slide(false);

    private static T ById<T>(Desk desk, string id) where T : System.Windows.FrameworkElement => All<T>(desk.Panel!).Single(e => AutomationProperties.GetAutomationId(e) == id);

    [Fact]
    public Task A_screen_picture_is_shown_with_every_word_before_it_goes_to_another_company() => OnUi(async desk =>
    {
        // A long prompt with formatting marks, a hidden character and a line break: nothing of it may be left out or drawn as formatting.
        var prompt = "Poster **tối giản** `x`\nẩn\u200bở đây " + string.Join(' ', Enumerable.Repeat("thêm chữ", 300)) + " HẾT";
        var answer = desk.Overlay.ConfirmPictureAsync(Shot, prompt);
        await Ui.Settle();
        Assert.Contains("ChatGPT", desk.Words);
        Assert.Contains("Codex", desk.Words);
        var shown = (BitmapSource)ById<Image>(desk, "PictureToSend").Source;
        Assert.Equal((Shot.Width, Shot.Height), (shown.PixelWidth, shown.PixelHeight));
        Assert.Equal(Ui.Pixels(PanelFactory.ReadImage(Shot.Png)), Ui.Pixels(shown));
        var words = ById<TextBlock>(desk, "PromptToSend");
        var said = new TextRange(words.ContentStart, words.ContentEnd).Text;
        Assert.Equal(prompt.Replace("\n", "\u21B5").Replace('\u200b', '\uFFFD'), said.TrimEnd('\r', '\n'));
        // However long, the answers stay on the screen.
        foreach (var id in new[] { "SendPicture", "No" })
        {
            var button = ById<PaperButton>(desk, id);
            var at = button.TransformToAncestor(desk.Panel!).TransformBounds(new System.Windows.Rect(button.RenderSize));
            Assert.InRange(at.Bottom, 0, desk.Panel!.ActualHeight);
            Assert.True(at.Height > 10);
        }
        desk.Press("Send");
        Assert.True(await answer);

        answer = desk.Overlay.ConfirmPictureAsync(Shot, "lời");
        await Ui.Settle();
        desk.Press("No");
        Assert.False(await answer);
        await Ui.Settle();
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task A_screen_picture_that_cannot_be_shown_cannot_be_sent() => OnUi(async desk =>
    {
        var answer = desk.Overlay.ConfirmPictureAsync(Shot with { Png = [1, 2, 3] }, "lời");
        await Ui.Settle();
        Assert.DoesNotContain(All<PaperButton>(desk.Panel!), b => b.Text == "Send");
        Assert.Contains(Words.Get("PictureNotShown"), desk.Words);
        desk.Key(Key.Escape);
        Assert.False(await answer);
    });

    // ---- Damaged pictures

    /// <summary>Files that Windows' decoders fail on in the ways the audit met: a PNG and a TIFF cut off, and a PNG with nothing in it yet.</summary>
    private static string[] Damaged(string folder)
    {
        Directory.CreateDirectory(folder);
        var png = Shot.Png;
        string cutPng = Path.Combine(folder, "cut.png"), cutTiff = Path.Combine(folder, "cut.tiff"), empty = Path.Combine(folder, "empty.png");
        File.WriteAllBytes(cutPng, png[..40]);
        var encoder = new TiffBitmapEncoder { Compression = TiffCompressOption.None };
        encoder.Frames.Add(BitmapFrame.Create(PanelFactory.ReadImage(png)));
        using var whole = new MemoryStream();
        encoder.Save(whole);
        File.WriteAllBytes(cutTiff, whole.ToArray()[..60]);
        File.WriteAllBytes(empty, []);
        return [cutPng, empty, cutTiff];
    }

    [Fact]
    public Task A_damaged_picture_is_left_out_with_the_reason_and_the_box_still_opens() => OnUi(async desk =>
    {
        var files = Damaged(desk.PasteFolder);
        // Which of the two depends on the version of Windows.
        foreach (var file in files) Assert.True(Record.Exception(() => PanelFactory.ReadImage(File.ReadAllBytes(file))) is FileFormatException or NotSupportedException);
        var good = Path.Combine(desk.PasteFolder, "good.png");
        File.WriteAllBytes(good, Shot.Png);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        desk.Clip = new(null, [.. files, good]);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        await Ui.Settle();
        Assert.Contains(Words.Get("PictureDamaged", "cut.tiff"), desk.Words);
        Assert.Contains("good.png", desk.Words);
        Assert.Single(All<DockPanel>(desk.Panel!), d => d.Children.OfType<PaperButton>().Any());
        // Closed and opened again, nothing of them is left.
        desk.Press("Close");
        await Ui.Settle();
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.DoesNotContain("cut", desk.Words);
        Assert.DoesNotContain("empty.png", desk.Words);
        Type(desk, "dùng ảnh này", Key.Enter);
        Assert.Equal([good], (await answer)!.Files);
    });

    [Fact]
    public void A_damaged_picture_does_not_lock_a_note_on_the_mockup() => Ui.Run(() =>
    {
        var folder = Path.Combine(Path.GetTempPath(), "FuseTests", Guid.NewGuid().ToString("N"));
        try
        {
            var files = Damaged(folder);
            var box = new NoteBox(new(() => new(null, [files[0]]), folder), moves: false);
            ApplicationCommands.Paste.Execute(null, box.Box);
            Assert.Empty(box.References);
            Assert.Contains(Words.Get("PictureDamaged", "cut.png"), Texts(box));
        }
        finally
        {
            Directory.Delete(folder, true);
        }
    });

    [Fact]
    public Task Copied_pictures_are_cleared_from_their_folder() => OnUi(desk =>
    {
        var folder = Path.Combine(desk.PasteFolder, "export");
        Directory.CreateDirectory(folder);
        File.WriteAllText(Path.Combine(folder, "fuse-1.png"), "x");
        var overlay = new FuseOverlay(desk.Settings, null, desk.Stage) { ExportFolder = folder };
        var notes = new List<string>();
        overlay.Noted += notes.Add;
        using (File.Open(Path.Combine(folder, "fuse-1.png"), FileMode.Open, FileAccess.Read, FileShare.None)) overlay.EmptyExports();
        Assert.Contains(folder, Assert.Single(notes));
        overlay.EmptyExports();
        Assert.False(Directory.Exists(folder));
        // Nothing there is nothing to say.
        overlay.EmptyExports();
        Assert.Single(notes);
        return Task.CompletedTask;
    });

    // ---- Commands by name

    [Theory]
    [InlineData("undo", "undo")]
    [InlineData("  Hoan   TAC ", "undo")]
    [InlineData("diagnose", "diagnose")]
    [InlineData("settings", "settings")]
    // Four words and more, with and without a slash; with one, a part of the name is enough however long.
    [InlineData("Nhận xét lần trước", "lastReview")]
    [InlineData("/nhan xet lan truoc", "lastReview")]
    [InlineData("/ nhận xét lần tr", "lastReview")]
    [InlineData("/sao chep ma noi fig", "figmaCode")]
    [InlineData("/debug", "diagnose")]
    [InlineData("sao chép mã nối fig", null)]
    [InlineData("nhận xét lần trước thế nào", null)]
    [InlineData("hoàn tác?", null)]
    [InlineData("hoàn tác bước vừa rồi", null)]
    [InlineData("cài", null)]
    public Task A_commands_whole_name_and_Enter_runs_it(string typed, string? command) => OnUi(async desk =>
    {
        desk.Overlay.SetCommands([new("undo", "Undo", ["hoàn tác"], 2), new("settings", "Settings", ["cài đặt"]), new("diagnose", "Diagnostics", ["diagnose", "/debug"]), new("lastReview", "Last review", ["nhận xét lần trước"]), new("figmaCode", "Copy Figma code", ["sao chép mã nối figma"])]);
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Type(desk, typed, Key.Enter);
        Assert.Equal(command is null ? typed.Trim() : null, (await answer)?.Text);
        Assert.Equal(command is null ? [] : ["command " + command], desk.Log);
    });

    [Fact]
    public Task A_commands_name_with_a_file_is_a_question_about_the_file() => OnUi(async desk =>
    {
        desk.Overlay.SetCommands([new("review", "Nhận xét", ["review"], 1)]);
        Directory.CreateDirectory(desk.PasteFolder);
        var file = Path.Combine(desk.PasteFolder, "a.png");
        File.WriteAllBytes(file, Shot.Png);
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        desk.Clip = new(null, [file]);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        Type(desk, "review", Key.Enter);
        Assert.Equal("review", (await answer)!.Text);
        Assert.Empty(desk.Log);
    });

    [Fact]
    public Task Every_command_lies_whole_in_the_list() => OnUi(async desk =>
    {
        // The longest the app has, in each place of the list: each place has its own offset.
        foreach (var label in new[] { "Copy nối Figma", "Nhận xét cửa sổ này", "Delete the skill log" })
        {
            desk.Overlay.SetCommands([.. Enumerable.Range(0, 9).Select(i => new CommandEntry("c" + i, label, []))]);
            _ = desk.Overlay.AskForTextAsync(new(400, 400));
            await Ui.Settle();
            var fan = Fan(desk);
            for (var i = 0; i < 9; i++)
            {
                fan.TurnTo(i);
                var button = All<PaperButton>(fan).ElementAt(i);
                Assert.True(button.IsSelected);
                // As wide as its words need, and not cut by its own edge or the slab's.
                var needed = new PaperButton(ButtonLook.Chip, label, () => { });
                needed.Measure(new(double.PositiveInfinity, double.PositiveInfinity));
                Assert.Equal(needed.DesiredSize.Width, button.ActualWidth, 1);
                Assert.Null(button.Clip);
                Assert.Null(System.Windows.Controls.Primitives.LayoutInformation.GetLayoutClip(button));
            }
            desk.Press("Close");
            await Ui.Settle();
        }
    });

    // ---- What the menu and the layouts draw

    [Fact]
    public Task The_menu_shows_its_keys_only_while_they_work() => OnUi(async desk =>
    {
        var keys = desk.Overlay.Layer.Island.Keys;
        desk.ClickTia();
        await Ui.Settle();
        Assert.All(keys, k => Assert.False(k.ShowsKey));
        Assert.All(keys, k => Assert.Equal("", AutomationProperties.GetAcceleratorKey(k)));
        double Width() { keys[0].InvalidateMeasure(); keys[0].Measure(new(double.PositiveInfinity, double.PositiveInfinity)); return keys[0].DesiredSize.Width; }
        var width = Width();
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.NotNull(desk.Stage.Borrowed(Key.D1));
        Assert.All(keys, k => Assert.True(k.ShowsKey));
        Assert.Equal("1", AutomationProperties.GetAcceleratorKey(keys[0]));
        Assert.Equal(width, Width());
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        desk.ClickTia();
        await Ui.Settle();
        Assert.All(keys, k => Assert.False(k.ShowsKey));
    });

    [Fact]
    public Task What_is_told_and_what_a_plan_will_do_can_be_read_on_the_island() => OnUi(async desk =>
    {
        desk.Overlay.ShowClaudeSetup(new(ClaudeSetupStage.Ready, Version: "2.1"));
        await Ui.Settle();
        Assert.Contains(Words.Get("UsageNotice"), desk.Words);
        AllReadable();
        desk.Overlay.ShowClaudeSetup(null);
        _ = desk.Overlay.ConfirmPlanAsync(Samples.Plan);
        await Ui.Settle();
        AllReadable();
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        await Ui.Settle();
        AllReadable();
        _ = desk.Overlay.ShowImageAsync(new(Samples.Picture(), .04m));
        await Ui.Settle();
        AllReadable();

        void AllReadable() => Assert.All(All<TextBlock>(desk.Panel!).Where(t => t.Visibility == System.Windows.Visibility.Visible), t =>
            Assert.True(Ink.Contrast(((System.Windows.Media.SolidColorBrush)t.Foreground).Color, Ink.IronColor) >= 4.5, new TextRange(t.ContentStart, t.ContentEnd).Text));
    });

    [Fact]
    public Task A_layouts_title_can_be_read_on_the_island() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review with { Flaws = [] }, Samples.Region);
        await Ui.Settle();
        var card = All<LayoutCard>(desk.Panel!).First();
        desk.Stage.Visible(Fuse.Overlay.Windows.SurfaceLayer.Panel)!.Picture(1);
        var picture = new RenderTargetBitmap((int)card.ActualWidth, (int)card.ActualHeight, 96, 96, System.Windows.Media.PixelFormats.Pbgra32);
        var drawing = new System.Windows.Media.DrawingVisual();
        using (var dc = drawing.RenderOpen())
        {
            dc.DrawRectangle(Ink.Iron, null, new(card.RenderSize));
            dc.DrawDrawing(System.Windows.Media.VisualTreeHelper.GetDrawing(card));
        }
        picture.Render(drawing);
        var bright = 0;
        for (var y = (int)Math.Min(card.ActualWidth * .72, 90) + 8; y < picture.PixelHeight; y++)
            for (var x = 0; x < picture.PixelWidth; x++)
                if (Ink.Contrast(Ui.At(picture, x, y), Ink.IronColor) > 7) bright++;
        Assert.True(bright > 20, $"{bright} bright pixels in the title's place");
    });
}

using System.Collections;
using System.Globalization;
using System.IO;
using System.Resources;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

public partial class OverlayTests
{
    private sealed class Desk : IDisposable
    {
        public Desk(UiLanguage? language = null, params MonitorArea[] monitors)
        {
            Stage = new OffscreenStage(monitors);
            Settings = new(new(language));
            Overlay = new(Settings, null, Stage, Sound) { Copy = text => Copied = text, Pasting = new(() => Clip, PasteFolder), CopyForAi = (picture, brief) => (CopiedPicture, CopiedBrief) = (picture, brief), ExportFolder = Path.Combine(PasteFolder, "export") };
            Overlay.MockupRevisionRequested += Revisions.Add;
            Overlay.CancelRequested += () => Log.Add("cancel");
            Overlay.UndoRequested += () => Log.Add("undo");
            Overlay.NextStepRequested += () => Log.Add("next");
            Overlay.NewConversationRequested += () => Log.Add("new");
            Overlay.MenuChosen += choice => Log.Add("menu " + choice);
            Overlay.IdeaChosen += idea => Log.Add("idea " + idea.Title);
            Overlay.FixRequested += flaws => Log.Add("fix " + flaws.Count);
            Overlay.CommandChosen += id => Log.Add("command " + id);
            Overlay.DiagnosticAction += id => Log.Add("diagnostic " + id);
            Overlay.CopyReportRequested += () => Log.Add("copy report");
            Overlay.OpenLogRequested += () => Log.Add("open log");
        }

        public OffscreenStage Stage { get; }
        public FakeSound Sound { get; } = new();
        public Samples.Settings Settings { get; }
        public FuseOverlay Overlay { get; }
        public List<string> Log { get; } = [];
        public string? Copied { get; private set; }
        public BitmapSource? CopiedPicture { get; private set; }
        public string? CopiedBrief { get; private set; }
        public List<MockupRevision> Revisions { get; } = [];
        public PanelView? Panel => Overlay.Host.Current;
        public string Words => Panel is null ? "" : string.Join(" | ", Texts(Panel));

        public void Press(string button) => All<PaperButton>(Panel!).Single(b => b.Text == button && b.Visibility == Visibility.Visible).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));

        public void ClickTia()
        {
            Overlay.Layer.Island.Click();
        }

        public void Key(Key key) => Panel!.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, key) { RoutedEvent = Keyboard.PreviewKeyDownEvent });

        /// <summary>What Ctrl+V finds; null means text, which the box pastes itself.</summary>
        public Pasted? Clip { get; set; }
        public string PasteFolder { get; } = Path.Combine(Path.GetTempPath(), "FuseTests", Guid.NewGuid().ToString("N"));

        public void Dispose()
        {
            Overlay.Dispose();
            if (Directory.Exists(PasteFolder)) Directory.Delete(PasteFolder, true);
        }
    }

    private sealed class NoSource : PresentationSource
    {
        protected override CompositionTarget GetCompositionTargetCore() => null!;
        public override Visual RootVisual { get; set; } = null!;
        public override bool IsDisposed => false;
    }

    internal static IEnumerable<T> All<T>(DependencyObject from) where T : DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(from); i++)
        {
            var child = VisualTreeHelper.GetChild(from, i);
            if (child is T match) yield return match;
            foreach (var deeper in All<T>(child)) yield return deeper;
        }
    }

    internal static IEnumerable<string> Texts(DependencyObject from) =>
        All<FrameworkElement>(from).Where(e => e.Visibility == Visibility.Visible).Select(e => e switch { PaperButton b => b.Text, TextBlock t => new System.Windows.Documents.TextRange(t.ContentStart, t.ContentEnd).Text, _ => "" }).Where(t => t.Length > 0);

    private static Task OnUi(Func<Desk, Task> test, UiLanguage? language = null, params MonitorArea[] monitors) => Ui.RunAsync(async () =>
    {
        using var desk = new Desk(language, monitors);
        await test(desk);
    });

    // ---- Reply

    [Fact]
    public Task Calls_from_other_threads_keep_their_order() => OnUi(async desk =>
    {
        var pieces = Enumerable.Range(0, 200).Select(i => i + " ").ToArray();
        await Task.Run(() =>
        {
            desk.Overlay.BeginReply();
            foreach (var piece in pieces) desk.Overlay.AppendReply(piece);
            for (var i = 0; i < 500; i++) desk.Overlay.AddTrailPoint(new(i, 10));
            desk.Overlay.ClearTrail();
            desk.Overlay.AddTrailPoint(new(5, 5));
        });
        await Ui.Settle();
        Assert.Contains(string.Concat(pieces).Trim(), desk.Words);
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
        Assert.Null(desk.Panel.Cord);
        Assert.Contains(desk.Overlay.Layer.Canvases, c => !c.IsEmpty);
    });

    [Fact]
    public Task A_loop_left_open_fades_with_a_hint_instead_of_vanishing() => OnUi(async desk =>
    {
        desk.Overlay.ShowMissedLoop();
        await Ui.Settle();
        Assert.All(desk.Overlay.Layer.Canvases, c => Assert.True(c.IsEmpty));

        foreach (var i in Enumerable.Range(0, 40)) desk.Overlay.AddTrailPoint(new(600 + i * 8, 500 + (int)(60 * Math.Sin(i / 8.0))));
        desk.Overlay.ShowMissedLoop();
        // The next stroke starts clean, while the missed one is still fading.
        desk.Overlay.AddTrailPoint(new(300, 300));
        await Ui.Settle();
        var canvas = desk.Overlay.Layer.Canvases.Single();
        var (stroke, hint) = canvas.Missed.Single();
        Assert.True(stroke.Children.Count > 0);
        Assert.Equal(1, hint.Opacity);
        Assert.Contains("Khép vòng lại để chọn vùng", Hints(hint));
        Assert.False(Placement.Overlap(hint.ContentBounds is var b ? new PixelRect((int)b.X, (int)b.Y, (int)b.Width, (int)b.Height) : default, desk.Overlay.Layer.TiaBody));

        desk.Overlay.ClearTrail();
        await Task.Delay(CanvasView.HintStays + CanvasView.HintFade + TimeSpan.FromMilliseconds(400));
        await Ui.Settle();
        Assert.Empty(canvas.Missed);
        Assert.True(canvas.IsEmpty);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Canvas));
    });

    private static string Hints(DrawingVisual visual)
    {
        var words = new List<string>();
        void Walk(System.Windows.Media.Drawing? drawing)
        {
            if (drawing is DrawingGroup group) foreach (var child in group.Children) Walk(child);
            else if (drawing is GlyphRunDrawing glyphs) words.Add(new string([.. glyphs.GlyphRun.Characters]));
        }
        Walk(visual.Drawing);
        return string.Join(" ", words);
    }

    [Fact]
    public Task Panels_still_open_beside_Tia_when_Windows_hides_the_cursor() => OnUi(async desk =>
    {
        var notes = new List<string>();
        desk.Overlay.Noted += notes.Add;
        // The lock screen or a UAC prompt, before Tia was ever placed.
        desk.Stage.Cursor = null;
        desk.Overlay.SetMood(MascotMood.Listening);
        desk.Overlay.SetCursorGlow(true);
        desk.Overlay.ShowError("Hỏng.");
        await Ui.Settle();
        var monitor = desk.Stage.Monitors[0];
        Assert.True(monitor.Bounds.Contains(desk.Overlay.Layer.TiaBody.Center));
        Assert.NotNull(desk.Panel);
        // On the island, hanging from the same edge.
        Assert.Equal(desk.Overlay.Layer.TiaBody.Y, desk.Overlay.Host.Placed.Bounds.Y);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Glow));

        var tia = desk.Overlay.Layer.TiaBody;
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Một câu.");
        _ = desk.Overlay.ConfirmSearchAsync("q");
        await Ui.Settle();
        Assert.Equal(tia, desk.Overlay.Layer.TiaBody);
        Assert.Single(notes);

        // Back on the user's desktop the glow follows the cursor again.
        desk.Stage.Cursor = new(400, 400);
        desk.Overlay.SetCursorGlow(false);
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal(new PixelPoint(400, 400), desk.Stage.Visible(SurfaceLayer.Glow)!.Bounds.Center);
        desk.Stage.Cursor = null;
        desk.Overlay.ShowError("Hỏng lần nữa.");
        await Ui.Settle();
        Assert.NotNull(desk.Panel);
    });

    [Fact]
    public Task A_growing_reply_never_moves_its_window_or_leaves_the_screen() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Một");
        await Ui.Settle();
        var surface = desk.Stage.Visible(SurfaceLayer.Panel)!;
        var bounds = surface.Bounds;
        for (var i = 0; i < 60; i++)
        {
            desk.Overlay.AppendReply(" chữ tới từng đoạn nhỏ và dài dần ra");
            await Ui.Settle();
            Assert.Equal(bounds, surface.Bounds);
        }
        surface.Picture(1);
        Assert.True(desk.Panel!.ActualHeight <= bounds.Height - 2 * PanelHost.Margin + 1);
        Assert.True(desk.Panel.ActualHeight > 300);
    });

    [Fact]
    public Task Closing_a_reply_cancels_and_drops_the_words_still_coming() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.NotNull(desk.Panel!.Cord);
        desk.Press("Dừng");
        desk.Overlay.AppendReply("muộn");
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Equal(["cancel"], desk.Log);
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("mới");
        await Ui.Settle();
        Assert.Contains("mới", desk.Words);
    });

    [Theory]
    [InlineData("close")]
    [InlineData("esc")]
    [InlineData("fix")]
    public Task Putting_a_review_away_stops_the_work_behind_it_but_acting_on_it_does_not(string how) => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Three);
        Assert.Empty(desk.Log);
        switch (how)
        {
            case "close": desk.Press("Đóng"); break;
            case "esc": desk.Key(Key.Escape); break;
            case "tia": desk.ClickTia(); break;
            default: desk.Press("Sửa 3 lỗi"); break;
        }
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Equal(how == "fix" ? ["fix 3"] : ["cancel"], desk.Log);
        // What still arrives for it stays away.
        await Arrive(desk, Three);
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task Next_step_is_offered_only_while_pointing() => OnUi(async desk =>
    {
        desk.Overlay.SetMood(MascotMood.Talking);
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Bấm Align.");
        await Ui.Settle();
        Assert.DoesNotContain("Tiếp", desk.Words.Split(" | "));
        var target = new PixelRect(700, 500, 90, 30);
        await desk.Overlay.PointAtAsync(target, "Align");
        Assert.Contains("Tiếp", desk.Words.Split(" | "));
        Assert.False(Placement.Overlap(desk.Overlay.Host.Placed.Bounds, target));
        desk.Press("Tiếp");
        Assert.Equal(["next"], desk.Log);
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.False(desk.Overlay.Layer.IsPointing);
    });

    // ---- Questions

    [Fact]
    public Task Every_question_takes_dismissal_as_no() => OnUi(async desk =>
    {
        // The Ask lies on the island, Tia inside it, as the review does: Esc, ✕ and a click elsewhere put it away.
        async Task Check<T>(Func<CancellationToken, Task<T>> ask, T dismissed, bool tia = true)
        {
            foreach (var close in tia ? new Action[] { () => desk.Key(Key.Escape), () => desk.Press("Đóng"), desk.ClickTia } : [() => desk.Key(Key.Escape), () => desk.Press("Đóng")])
            {
                var answer = ask(default);
                await Ui.Settle();
                Assert.False(answer.IsCompleted);
                close();
                Assert.Equal(dismissed, await answer);
                await Ui.Settle();
                Assert.Null(desk.Panel);
            }
            using var cancel = new CancellationTokenSource();
            var cancelled = ask(cancel.Token);
            await Ui.Settle();
            await cancel.CancelAsync();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => cancelled);
            await Ui.Settle();
            Assert.Null(desk.Panel);
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => ask(new(true)));
        }
        // On the island a click on Tia is a click on the question, so it answers nothing.
        await Check(ct => desk.Overlay.ConfirmPlanAsync(Samples.Plan, ct), false, tia: false);
        await Check(ct => desk.Overlay.ConfirmSearchAsync("câu tìm", ct), SearchPermission.Deny, tia: false);
        await Check(ct => desk.Overlay.ShowImageAsync(new(Samples.Picture(), null), ct), ImageChoice.Discard, tia: false);
        await Check(ct => desk.Overlay.ConfirmPictureAsync(Samples.Slide(false), "lời", ct), false, tia: false);
        await Check(ct => desk.Overlay.AskForTextAsync(new(400, 400), ct), null, tia: false);
    });

    [Fact]
    public Task Answers_come_back_and_a_newer_question_dismisses_the_older() => OnUi(async desk =>
    {
        var plan = desk.Overlay.ConfirmPlanAsync(Samples.Plan);
        var search = desk.Overlay.ConfirmSearchAsync("poster **hội** `sách`");
        Assert.False(await plan);
        Assert.Contains("poster **hội** `sách`", desk.Words);
        // Each search is asked about: nothing here allows the next one too.
        Assert.Equal(["Tìm", "Không"], All<PaperButton>(desk.Panel!).Select(b => b.Text).Where(t => t != "Đóng"));
        desk.Press("Tìm");
        Assert.Equal(SearchPermission.Once, await search);
        search = desk.Overlay.ConfirmSearchAsync("poster");
        await Ui.Settle();
        desk.Press("Không");
        Assert.Equal(SearchPermission.Deny, await search);
        var image = desk.Overlay.ShowImageAsync(new(Samples.Picture(), .04m));
        await Ui.Settle();
        Assert.Contains("$0.04", desk.Words);
        desk.Press("Tạo lại");
        Assert.Equal(ImageChoice.TryAgain, await image);
        var broken = desk.Overlay.ShowImageAsync(new([1, 2, 3], null));
        await Ui.Settle();
        Assert.Contains("hỏng", desk.Words);
        Assert.DoesNotContain("Dùng ảnh này", desk.Words);
        desk.Press("Tạo lại");
        Assert.Equal(ImageChoice.TryAgain, await broken);
        var again = desk.Overlay.ConfirmPlanAsync(Samples.Plan);
        await Ui.Settle();
        Assert.All(Samples.Plan.Steps, s => Assert.Contains(s.Description, desk.Words));
        desk.Press("Thực hiện 2 bước");
        Assert.True(await again);
    });

    [Theory]
    [InlineData(UiLanguage.Vietnamese, "Xóa", "Đổi chữ", "chữ")]
    [InlineData(UiLanguage.English, "Delete", "Change text", "text")]
    public Task A_plan_shows_what_each_step_really_does(UiLanguage language, string delete, string change, string text) => OnUi(async desk =>
    {
        EditStep Step(string said, string action, params (string Name, string Value)[] arguments) => new(said, action, arguments.ToDictionary(a => a.Name, a => a.Value));
        _ = desk.Overlay.ConfirmPlanAsync(new("", DesignApp.PowerPoint,
        [
            Step("Chỉnh nhẹ", "delete", ("shape", "#4")),
            Step("Chỉnh nhẹ", "set_text", ("text", "**a**\r\nb\u202Ec`d`"), ("shape", "#5")),
            Step("Chỉnh nhẹ", "brand_new_remove", ("what", "everything")),
        ]));
        await Ui.Settle();
        var lines = All<TextBlock>(desk.Panel!).Where(t => t.FontSize == 11.5).ToArray();
        string[] Read(TextBlock line) => [.. line.Inlines.Cast<System.Windows.Documents.Run>().Select(r => r.Text.Trim())];
        Assert.Equal([delete, "", "#4"], Read(lines[0]));
        Assert.Equal([change, "", "#5", text, "**a**↵b\uFFFDc`d`"], Read(lines[1]));
        // An action this version has no words for is still named.
        Assert.Equal(["brand_new_remove", "what", "everything"], Read(lines[2]));
        // Removal stands out: dark letters on a light patch, on the iron island.
        Assert.Equal([true, false, true], lines.Select(l => l.Inlines.FirstInline.Background == Ink.Paper));
    }, language);

    [Fact]
    public void A_question_never_puts_the_keyboard_on_a_button() => Ui.Run(() =>
    {
        foreach (var panel in new[] { PanelFactory.Plan(Samples.Plan, null, () => { }, () => { }), PanelFactory.Search("q", _ => { }), PanelFactory.Image(new(Samples.Picture(), null), _ => { }) })
            foreach (var onPurpose in new[] { false, true })
            {
                Assert.Same(panel, PanelHost.FocusFor(panel, onPurpose));
                Assert.True(panel.Focusable);
            }
        var ask = PanelFactory.Ask(new(), _ => { }, () => { }, () => [], _ => { }, "Hỏi", new Pasting(() => null, "."));
        Assert.IsType<TextBox>(PanelHost.FocusFor(ask, true));
        Assert.Same(ask, PanelHost.FocusFor(ask, false));
    });

    [Fact]
    public Task The_text_box_sends_text_and_files_and_gives_focus_back() => OnUi(async desk =>
    {
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        var surface = desk.Stage.Visible(SurfaceLayer.Panel)!;
        Assert.True(surface.IsActive);
        var send = All<PaperButton>(desk.Panel!).Single(b => b.Text == "Gửi");
        Assert.False(send.IsEnabled);
        var box = All<TextBox>(desk.Panel!).Single();
        box.Text = "   ";
        Assert.False(send.IsEnabled);
        box.Text = " Làm chữ to hơn ";
        Assert.True(send.IsEnabled);
        desk.Press("Gửi");
        var request = await answer;
        Assert.Equal("Làm chữ to hơn", request!.Text);
        Assert.Empty(request.Files);
        Assert.False(surface.IsActive);
    });

    [Fact]
    public Task Clicking_outside_closes_the_text_box_except_to_fetch_a_file() => OnUi(async desk =>
    {
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        var surface = desk.Stage.Visible(SurfaceLayer.Panel)!;
        desk.Stage.IsExplorerInFront = true;
        surface.Deactivate();
        await Ui.Settle();
        Assert.False(answer.IsCompleted);
        surface.Activate();
        desk.Stage.IsExplorerInFront = false;
        surface.Deactivate();
        Assert.Null(await answer);
    });

    [Fact]
    public Task The_text_box_keeps_its_draft_until_it_is_sent_or_let_go() => OnUi(async desk =>
    {
        async Task<TextBox> Open()
        {
            _ = desk.Overlay.AskForTextAsync(new(400, 400));
            await Ui.Settle();
            return All<TextBox>(desk.Panel!).Single();
        }
        var box = await Open();
        box.Text = "Làm chữ to hơn";
        desk.Stage.Visible(SurfaceLayer.Panel)!.Deactivate();
        await Ui.Settle();
        Assert.Null(desk.Panel);

        box = await Open();
        Assert.Equal(("Làm chữ to hơn", 14), (box.Text, box.CaretIndex));
        Assert.True(All<PaperButton>(desk.Panel!).Single(b => b.Text == "Gửi").IsEnabled);
        // Esc with words in the box closes it, the words stay.
        desk.Key(Key.Escape);
        await Ui.Settle();
        box = await Open();
        Assert.Equal("Làm chữ to hơn", box.Text);
        desk.Press("Gửi");
        await Ui.Settle();
        Assert.Equal("", (await Open()).Text);

        // Esc on an empty box lets the dropped files go too.
        var draft = new AskDraft { Text = "" };
        draft.Files.Add(@"D:\work\logo.svg");
        var panel = PanelFactory.Ask(draft, _ => { }, () => { }, () => [], _ => { }, "Hỏi", new Pasting(() => null, "."));
        panel.Measure(new Size(400, 400));
        Assert.Contains(All<TextBlock>(panel), t => t.Text == "logo.svg");
        panel.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, Key.Escape) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
        Assert.True(draft.IsEmpty);
    });

    // ---- Commands in the text box

    private static readonly CommandEntry[] SomeCommands =
    [
        new("review", "Nhận xét cửa sổ này", ["nhận xét", "review"], 1),
        new("undo", "Hoàn tác", ["hoàn tác", "undo"], 2),
        new("lastReview", "Nhận xét lần trước", ["nhận xét lần trước", "last review"], 3),
        new("settings", "Cài đặt", ["cài đặt", "settings"]),
        new("figma", "Nối với Figma", ["nối figma", "connect figma"]),
        new("diagnose", "Chẩn đoán", ["chẩn đoán", "diagnose", "debug"]),
    ];

    [Theory]
    [InlineData("hoan", "undo")]
    [InlineData("HOÀN TÁC", "undo")]
    [InlineData("Undo", "undo")]
    [InlineData("fig", "figma")]
    [InlineData("noi fig", "figma")]
    [InlineData("chan", "diagnose")]
    [InlineData("/debug", "diagnose")]
    [InlineData("cài", "settings")]
    [InlineData("nhan xet", "review")]
    [InlineData("nhận xét lần", "lastReview")]
    [InlineData("h", null)]
    [InlineData("hoan tac di nhe", null)]
    [InlineData("tác hoàn", null)]
    [InlineData("làm sao để căn giữa tiêu đề này cho đẹp hơn", null)]
    [InlineData("", null)]
    public void Commands_are_found_from_the_start_of_their_words_whatever_the_accents(string typed, string? id) =>
        Assert.Equal(id, Commands.Match(typed, SomeCommands)?.Id);

    private static TextBox Box(Desk desk) => All<TextBox>(desk.Panel!).Single();

    private static void Type(Desk desk, string text, Key then)
    {
        Box(desk).Text = text;
        Box(desk).RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, then) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
    }

    private static string[] Offered(Desk desk)
    {
        // Shown when it and everything holding it are.
        static bool Shown(DependencyObject? e) => e is null || (e is not UIElement u || u.Visibility == Visibility.Visible) && Shown(VisualTreeHelper.GetParent(e));
        // The paper's own ✕ is not an action.
        return [.. All<PaperButton>(desk.Panel!).Where(Shown).Select(b => AutomationProperties.GetAutomationId(b)).Where(id => id != "Close")];
    }

    [Fact]
    public Task The_empty_box_hangs_every_command_on_the_fan_and_typing_folds_it_to_Send_and_one() => OnUi(async desk =>
    {
        desk.Overlay.SetCommands(SomeCommands);
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Equal(["review", "undo", "lastReview", "settings", "figma", "diagnose"], Fan(desk).Order);
        Assert.Equal(Visibility.Visible, Fan(desk).Visibility);
        Box(desk).Text = "hoan";
        Assert.Equal(Visibility.Collapsed, Fan(desk).Visibility);
        Assert.Equal(["Send", "CommandUndo"], Offered(desk));
        Assert.Contains("Hoàn tác", desk.Words);
        Box(desk).Text = "làm sao để căn giữa tiêu đề này cho đẹp hơn";
        Assert.Equal(["Send"], Offered(desk));
        // Tab takes the command; the words are let go.
        Type(desk, "hoan", Key.Tab);
        Assert.Null(await answer);
        await Ui.Settle();
        Assert.Equal(["command undo"], desk.Log);
        Assert.Null(desk.Panel);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Equal("", Box(desk).Text);
        Assert.Equal("review", Fan(desk).Current!.Id);
    });

    private static AskFan Fan(Desk desk) => All<AskFan>(desk.Panel!).Single();

    [Fact]
    public Task Enter_asks_even_when_the_words_begin_a_command_unless_they_start_with_a_slash() => OnUi(async desk =>
    {
        desk.Overlay.SetCommands(SomeCommands);
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Type(desk, "hoan", Key.Enter);
        Assert.Equal("hoan", (await answer)!.Text);
        Assert.Empty(desk.Log);

        answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Type(desk, "/chan", Key.Enter);
        Assert.Null(await answer);
        Assert.Equal(["command diagnose"], desk.Log);

        // Shift+Enter is a new line, even on a command.
        answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        using (Ui.Hold(ModifierKeys.Shift)) Type(desk, "/chan", Key.Enter);
        Assert.False(answer.IsCompleted);
        Assert.Equal(["command diagnose"], desk.Log);

        // A slash that names nothing is not asked either: the box says so and keeps the text, whether by Enter or by Send.
        answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        foreach (var byEnter in new[] { true, false })
        {
            if (byEnter) Type(desk, "/xyz", Key.Enter);
            else
            {
                Box(desk).Text = "/xyz ";
                desk.Press("Gửi");
            }
            await Ui.Settle();
            Assert.False(answer.IsCompleted);
            Assert.Equal("/xyz", Box(desk).Text.Trim());
            Assert.Contains("Hiện không có lệnh /xyz", desk.Words);
            // Changed, the line no longer speaks of it.
            Box(desk).Text = "xyz" + byEnter;
            await Ui.Settle();
            Assert.DoesNotContain("Hiện không có lệnh", desk.Words);
        }
        Type(desk, "xyz", Key.Enter);
        Assert.Equal("xyz", (await answer)!.Text);
        // With no command named, Tab is left to move on.
        answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Type(desk, "một câu hỏi dài hơn ba chữ", Key.Tab);
        Assert.NotNull(desk.Panel);
        Assert.Equal(["command diagnose"], desk.Log);
    });

    [Fact]
    public Task The_arrows_and_the_wheel_turn_the_fan_round_and_Enter_or_a_click_runs_a_command() => OnUi(async desk =>
    {
        desk.Overlay.SetCommands(SomeCommands);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        using var source = Attach(desk);
        Keyboard.Focus(Box(desk));
        Assert.True(All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == "CommandReview").IsSelected);
        Type(desk, "", Key.Down);
        Assert.Equal("undo", Fan(desk).Current!.Id);
        Type(desk, "", Key.Up);
        Type(desk, "", Key.Right);
        // Round past the first, the last comes in.
        Assert.Equal("diagnose", Fan(desk).Current!.Id);
        Fan(desk).RaiseEvent(new MouseWheelEventArgs(Mouse.PrimaryDevice, 0, -120) { RoutedEvent = UIElement.PreviewMouseWheelEvent });
        Fan(desk).RaiseEvent(new MouseWheelEventArgs(Mouse.PrimaryDevice, 0, -120) { RoutedEvent = UIElement.PreviewMouseWheelEvent });
        Assert.Equal("undo", Fan(desk).Current!.Id);
        Assert.True(All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == "CommandUndo").IsSelected);
        desk.Sound.Played.Clear();
        Type(desk, "", Key.Enter);
        await Ui.Settle();
        Assert.Equal(["command undo"], desk.Log);
        Assert.Contains(Fuse.Overlay.Sounds.SoundId.MenuKey, desk.Sound.Ids);

        // A click runs any command the fan shows, not only the one at the bottom.
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == "CommandUndo").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        await Ui.Settle();
        Assert.Equal(["command undo", "command undo"], desk.Log);
    });

    [Fact]
    public Task The_fan_hangs_below_the_island_which_keeps_the_box_and_without_motion_it_is_open_at_once() => OnUi(async desk =>
    {
        desk.Overlay.SetCommands(SomeCommands);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        var fan = Fan(desk);
        Assert.Equal(1, fan.Spread);
        var island = desk.Overlay.Layer.Island;
        var top = fan.TranslatePoint(new Point(0, 0), desk.Panel!).Y;
        // The island ends just under the fan's flat top: the fan is not inside it, and nothing shows between them.
        Assert.InRange(island.Shape.Height, top, top + 6);
        Assert.True(desk.Panel!.ActualHeight > island.Shape.Height + AskFan.Tall - 10);
        // Typing folds the fan, and the island takes the whole box again.
        Box(desk).Text = "một câu hỏi";
        await Ui.Settle();
        Assert.Equal(desk.Panel!.ActualHeight, island.Shape.Height, 1);
        // Only what is in reach of the pick row shows; the rest of the list is gone.
        Box(desk).Text = "";
        await Ui.Settle();
        var laid = fan.Layout();
        Assert.True(laid.Count < SomeCommands.Length);
        for (var i = 0; i < SomeCommands.Length; i++)
            Assert.Equal(laid.Any(p => p.Index == i), All<PaperButton>(fan).ElementAt(i).Visibility == Visibility.Visible);
    });

    [Fact]
    public Task The_hint_in_the_empty_box_changes_each_time_it_opens() => OnUi(async desk =>
    {
        var hints = new List<string>();
        for (var i = 0; i < 4; i++)
        {
            _ = desk.Overlay.AskForTextAsync(new(400, 400));
            await Ui.Settle();
            hints.Add(desk.Words);
            desk.Key(Key.Escape);
            await Ui.Settle();
        }
        Assert.Contains("Hỏi hoặc yêu cầu chỉnh sửa", hints[0]);
        Assert.Contains("chẩn đoán", hints[1]);
        Assert.Contains("Thả file", hints[2]);
        Assert.Contains("Ctrl Win Alt", hints[3]);
    });

    // ---- Pasting

    [Fact]
    public Task A_pasted_picture_becomes_a_file_beside_the_question() => OnUi(async desk =>
    {
        var answer = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        desk.Clip = new(PanelFactory.ReadImage(Samples.Picture()), []);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        var file = Assert.Single(Directory.GetFiles(desk.PasteFolder));
        Assert.Equal(".png", Path.GetExtension(file));
        var saved = PanelFactory.ReadImage(File.ReadAllBytes(file));
        var pasted = PanelFactory.ReadImage(Samples.Picture());
        Assert.Equal((pasted.PixelWidth, pasted.PixelHeight), (saved.PixelWidth, saved.PixelHeight));
        // Listed with a small picture, removable, and it can be sent on its own.
        Assert.Contains(Path.GetFileName(file), desk.Words);
        Assert.Single(All<Image>(desk.Panel!));
        Assert.Contains("RemoveFile1", Offered(desk));
        Assert.Contains("Send", Offered(desk));
        // Files copied in Explorer come in the same way.
        var copied = Path.Combine(desk.PasteFolder, "brief.txt");
        File.WriteAllText(copied, "brief");
        desk.Clip = new(null, [copied]);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        Box(desk).Text = "Lấy ý từ ảnh này";
        desk.Press("Gửi");
        var request = await answer;
        Assert.Equal([file, copied], request!.Files);
    });

    [Fact]
    public Task A_picture_that_cannot_be_saved_says_so_in_the_box() => OnUi(async desk =>
    {
        var blocker = Path.Combine(Path.GetTempPath(), "FuseTests", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.GetDirectoryName(blocker)!);
        File.WriteAllText(blocker, "a file where the folder should be");
        try
        {
            using var other = new Desk();
            var overlay = new FuseOverlay(other.Settings, null, other.Stage) { Pasting = new(() => new(PanelFactory.ReadImage(Samples.Picture()), []), Path.Combine(blocker, "pasted")) };
            _ = overlay.AskForTextAsync(new(400, 400));
            await Ui.Settle();
            var panel = overlay.Host.Current!;
            ApplicationCommands.Paste.Execute(null, All<TextBox>(panel).Single());
            Assert.Contains(Texts(panel), t => t.StartsWith("Không lưu được ảnh dán", StringComparison.Ordinal));
            Assert.Empty(All<Image>(panel));
            overlay.Dispose();
        }
        finally
        {
            File.Delete(blocker);
        }
    });

    [Theory, InlineData(MascotMood.Idle), InlineData(MascotMood.Confused)]
    public Task A_wait_whose_job_ended_without_a_word_goes_away(MascotMood end) => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.SetMood(MascotMood.Thinking);
        await Ui.Settle();
        Assert.NotNull(desk.Panel);
        desk.Overlay.SetMood(end);
        await Ui.Settle();
        Assert.Null(desk.Panel);

        // An answer that came stays to be read.
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Bấm nút Fill");
        desk.Overlay.SetMood(end);
        await Ui.Settle();
        Assert.Contains("Bấm nút Fill", desk.Words);
    });

    [Fact]
    public Task What_was_said_before_a_plan_does_not_come_back_after_it() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Mình sẽ đổi tiêu đề");
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        desk.Overlay.ShowPlanProgress(Samples.Plan, Samples.Plan.Steps.Count);
        await Ui.Settle();
        desk.Press("Hoàn tác");
        await Ui.Settle();
        Assert.DoesNotContain("Mình sẽ đổi", desk.Words);
    });

    // ---- Diagnostics

    private static readonly DiagnosticRow[] SomeChecks =
    [
        new("version", "Fuse 0.3.0", false),
        new("claude", "Claude Code chưa đăng nhập", true, "openClaude"),
        new("voice", "Giọng nói: đang tải 41%", false),
        new("mic", "Micro: nói thử", false, "testMic"),
    ];

    [Fact]
    public Task Diagnostics_lists_each_check_and_only_lines_with_a_fix_act() => OnUi(async desk =>
    {
        desk.Overlay.ShowDiagnostics(SomeChecks);
        await Ui.Settle();
        var panel = desk.Panel!;
        Assert.Equal(PanelKind.Island, panel.Kind);
        // Two buttons, a way out that can be seen, and no title: the lines are the content.
        Assert.Equal(["CopyReport", "OpenLog", "Close"], All<PaperButton>(panel).Select(b => AutomationProperties.GetAutomationId(b)));
        Assert.Equal("Fuse 0.3.0 | Claude Code chưa đăng nhập | Giọng nói: đang tải 41% | Micro: nói thử | Sao chép báo cáo | Mở nhật ký | Đóng", desk.Words);
        var lines = All<DiagnosticLine>(panel).ToArray();
        Assert.Equal(["DiagnosticVersion", "DiagnosticClaude", "DiagnosticVoice", "DiagnosticMic"], lines.Select(l => AutomationProperties.GetAutomationId(l)));
        Assert.Equal([false, true, false, true], lines.Select(l => l.IsActionable));
        Assert.Equal([false, true, false, false], lines.Select(l => l.Row.IsProblem));
        foreach (var line in lines) line.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        desk.Press("Sao chép báo cáo");
        desk.Press("Mở nhật ký");
        Assert.Equal(["diagnostic openClaude", "diagnostic testMic", "copy report", "open log"], desk.Log);
        // Still open: what was fixed is seen fixed when the app sends the rows again.
        Assert.Same(panel, desk.Panel);
        desk.Overlay.ShowDiagnostics([SomeChecks[0], new("claude", "Claude Code 2.1, đã đăng nhập", false)]);
        await Ui.Settle();
        Assert.Contains("đã đăng nhập", desk.Words);
        Assert.DoesNotContain(All<DiagnosticLine>(desk.Panel!), l => l.IsActionable);
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Equal(4, desk.Log.Count);
    });

    [Fact]
    public Task A_known_share_puts_the_spark_there() => OnUi(async desk =>
    {
        desk.Overlay.ShowProgress("Đang tải giọng nói", .41);
        await Ui.Settle();
        var cord = desk.Panel!.Cord!;
        Assert.True(cord.IsMeasured);
        Assert.Equal(.41, cord.Burnt(), 3);
        desk.Overlay.ShowProgress("Đang tải giọng nói", 1);
        await Ui.Settle();
        Assert.Equal(1, desk.Panel!.Cord!.Burnt(), 3);
        Assert.Throws<ArgumentOutOfRangeException>(() => desk.Overlay.ShowProgress("x", double.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => desk.Overlay.ShowProgress("x", 1.5));
        desk.Overlay.ShowProgress(null);
        await Ui.Settle();
        Assert.Null(desk.Panel);
    });

    // ---- Tia at rest

    [Fact]
    public Task Tia_lives_in_the_island_and_a_click_on_it_opens_the_menu() => OnUi(async desk =>
    {
        var tia = desk.Overlay.Layer.Tia;
        var island = desk.Overlay.Layer.Island;
        desk.Overlay.SetMood(MascotMood.Listening);
        await Ui.Settle();
        Assert.Equal(MascotMood.Listening, tia.Mood);
        desk.Overlay.SetMood(MascotMood.Idle);
        await Ui.Settle();
        Assert.Equal(MascotMood.Idle, tia.Mood);
        Assert.NotNull(desk.Stage.Visible(SurfaceLayer.Tia));
        Assert.Equal(IslandState.Idle, island.State);

        // Nothing open: a click opens the three keycaps, and a click elsewhere puts them away. Esc stays with the user's app.
        desk.ClickTia();
        await Ui.Settle();
        Assert.Equal(IslandState.Menu, island.State);
        Assert.Null(desk.Panel);
        Assert.Null(desk.Stage.Escape);
        desk.Stage.ClickElsewhere();
        Assert.Equal(IslandState.Idle, island.State);
        Assert.Empty(desk.Log);

        desk.Overlay.ShowError("Hỏng.");
        await Ui.Settle();
        Assert.Equal(MascotMood.Idle, tia.Mood);
        Assert.NotNull(desk.Stage.Visible(SurfaceLayer.Tia));
        // The error lies on the island; a click on it puts it away, and she stays home.
        desk.Panel!.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Equal(MascotMood.Idle, tia.Mood);
        Assert.Equal(IslandState.Idle, island.State);

        // Under a panel the island is that panel's shape, and a click on it is a click on the panel.
        desk.Overlay.SetMood(MascotMood.Thinking);
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.Equal(IslandState.Panel, island.State);
        Assert.False(island.Click());
        desk.Press("Dừng");
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Equal(IslandState.Idle, island.State);
        Assert.Equal(MascotMood.Thinking, tia.Mood);
        desk.Overlay.SetMood(MascotMood.Idle);
        await Ui.Settle();
        Assert.Equal(MascotMood.Idle, tia.Mood);
    });

    [Fact]
    public Task The_menu_keys_and_keycaps_each_say_what_was_chosen() => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        Assert.Equal(["Hỏi", "Nhận xét cửa sổ", "Khoanh"], island.Keys.Select(k => k.Word));
        Assert.Equal(["1", "2", "C"], island.Keys.Select(k => k.Key));
        foreach (var (key, choice) in new[] { (Key.D1, "Ask"), (Key.D2, "Review"), (Key.C, "Region") })
        {
            desk.Overlay.SetCursorGlow(true);
            await Ui.Settle();
            desk.Stage.Borrowed(key)!();
            await Ui.Settle();
            Assert.Equal("menu " + choice, desk.Log.Last());
            desk.Overlay.SetCursorGlow(false);
            await Ui.Settle();
            Assert.Equal(IslandState.Idle, island.State);
            Assert.Null(desk.Stage.Borrowed(key));
        }
        desk.ClickTia();
        await Ui.Settle();
        island.Keys[1].RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        await Ui.Settle();
        Assert.Equal("menu Review", desk.Log.Last());

        // Holding the keys shows the same menu while she listens, and letting go puts it away.
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal(IslandState.Menu, island.State);
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Equal(IslandState.Idle, island.State);
        Assert.Null(desk.Stage.Borrowed(Key.D1));

        // Its keys answer with Ctrl+Win+Alt still down, and Esc is left to Windows; the menu stays until they let go.
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal(ModifierKeys.Control | ModifierKeys.Windows | ModifierKeys.Alt, desk.Stage.HeldWith[Key.D2]);
        Assert.Null(desk.Stage.Borrowed(Key.Escape));
        desk.Stage.Borrowed(Key.D2)!();
        await Ui.Settle();
        Assert.Equal("menu Review", desk.Log.Last());
        Assert.Equal(IslandState.Menu, island.State);
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Equal(IslandState.Idle, island.State);

        // One key held alone: Right Alt comes with 1, 2 and C, CapsLock with nothing; the menu still goes when it is let go.
        Assert.Equal(ModifierKeys.Alt, FuseOverlay.Summoned(SummonKey.RightAlt));
        Assert.Equal(ModifierKeys.Control, FuseOverlay.Summoned(SummonKey.RightCtrl));
        await desk.Settings.SaveAsync(desk.Settings.Current with { SummonKey = SummonKey.CapsLock });
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal(ModifierKeys.None, desk.Stage.HeldWith[Key.C]);
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Null(desk.Stage.Borrowed(Key.C));
    });

    // ---- Review

    [Fact]
    public Task The_review_marks_flaws_and_reports_choices() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        desk.Overlay.AppendReply("Còn chữ tới sau.");
        await Ui.Settle();
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
        Assert.Equal(new PixelRect(70, 280, 140, 24), desk.Overlay.Layer.Marks[0].Target);
        Assert.False(Placement.Overlap(desk.Overlay.Host.Placed.Bounds, Samples.Region.ScreenBounds));
        Assert.False(Placement.Overlap(desk.Overlay.Layer.TiaBody, Samples.Region.ScreenBounds));

        desk.Press("Bố cục");
        Assert.Empty(desk.Overlay.Layer.Marks);
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        var cards = All<LayoutCard>(desk.Panel).ToArray();
        Assert.Equal([true, true, false], cards.Select(c => c.HasPreview));
        cards[1].RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));

        desk.Press("Màu");
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        desk.Press("#373D36");
        Assert.Equal("#373D36", desk.Copied);
        Assert.Contains("Đã chép", desk.Words);

        desk.Press("Lỗi");
        Assert.Equal(2, desk.Overlay.Layer.Marks.Count);
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        desk.Press("Sửa 2 lỗi");
        Assert.Equal(["fix 2"], desk.Log);
        Assert.Empty(desk.Overlay.Layer.Marks);
        // The words that came meanwhile were kept behind the review.
        Assert.Contains("Còn chữ tới sau.", desk.Words);
    });

    // ---- Flaw rows

    private static readonly DesignReview Three = Samples.Critique;

    private static FlawRow[] Rows(Desk desk) => [.. All<FlawRow>(desk.Panel!)];
    private static string[] Boxes(Desk desk) => [.. desk.Overlay.Layer.Marks.Select(m => m.Text!)];
    private static void Point(UIElement at, bool enter) => at.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = enter ? Mouse.MouseEnterEvent : Mouse.MouseLeaveEvent });
    private static void Tap(UIElement at) => at.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
    private static void Skip(FlawRow row) => ((IToggleProvider)new CheckBoxAutomationPeer(All<CheckBox>(row).Single()).GetPattern(PatternInterface.Toggle)!).Toggle();

    [Fact]
    public Task Pointing_at_a_flaw_marks_only_its_box_and_says_why() => OnUi(async desk =>
    {
        await Arrive(desk, Three);
        Draw(desk);
        var rows = Rows(desk);
        Assert.Equal(["1", "2", "3"], Boxes(desk));
        Assert.DoesNotContain("Người xem", desk.Words);

        Point(rows[0], enter: true);
        Draw(desk);
        Assert.Equal(["1"], Boxes(desk));
        Assert.Contains("Người xem không đọc được thông điệp chính.", desk.Words);
        Point(rows[0], enter: false);
        Draw(desk);
        Assert.Equal(["1", "2", "3"], Boxes(desk));
        Assert.DoesNotContain("Người xem", desk.Words);

        // A tap keeps it marked after the pointer leaves, until another row is tapped.
        Tap(rows[2]);
        Draw(desk);
        Point(rows[2], enter: false);
        Draw(desk);
        Assert.Equal(["3"], Boxes(desk));
        Assert.Contains("Mắt thấy hai khối thay vì một.", desk.Words);
        Tap(rows[1]);
        Draw(desk);
        Assert.Equal(["2"], Boxes(desk));
        Assert.DoesNotContain("Mắt thấy", desk.Words);
        Tap(rows[1]);
        Draw(desk);
        Assert.Equal(["1", "2", "3"], Boxes(desk));

        // Another tab marks nothing, and a row is still pointed at when the user comes back.
        await Arrive(desk, Three with { Palettes = Samples.Review.Palettes });
        desk.Press("Màu");
        Assert.Empty(Boxes(desk));
        desk.Press("Lỗi");
        Assert.Equal(["1", "2", "3"], Boxes(desk));
    });

    [Fact]
    public Task Fix_sends_only_the_flaws_left_ticked() => OnUi(async desk =>
    {
        IReadOnlyList<DesignFlaw>? sent = null;
        desk.Overlay.FixRequested += flaws => sent = flaws;
        await Arrive(desk, Three);
        Draw(desk);
        var rows = Rows(desk);
        Skip(rows[1]);
        Assert.True(rows[1].IsSkipped);
        Assert.Equal(["1", "3"], Boxes(desk));
        Assert.Contains("Sửa 2 lỗi", desk.Words);
        Skip(rows[0]);
        Assert.Contains("Sửa lỗi này", desk.Words);
        Skip(rows[2]);
        Assert.DoesNotContain(All<PaperButton>(desk.Panel!), b => IsShown(b) && b.Text.StartsWith("Sửa"));
        Assert.Empty(Boxes(desk));
        Skip(rows[2]);
        Skip(rows[0]);
        desk.Press("Sửa 2 lỗi");
        Assert.Equal([Three.Flaws[0], Three.Flaws[2]], sent);
        // Gone with the panel, even when the pointer leaves a row on the way.
        Point(rows[0], enter: false);
        Assert.Empty(Boxes(desk));
        await Task.CompletedTask;
    });

    [Fact]
    public Task A_why_that_arrives_later_joins_its_row_and_keeps_the_marks_and_the_press() => OnUi(async desk =>
    {
        IReadOnlyList<DesignFlaw>? sent = null;
        desk.Overlay.FixRequested += flaws => sent = flaws;
        desk.Overlay.BeginReply();
        await Arrive(desk, Three with { Flaws = [.. Three.Flaws.Select(f => f with { Why = "", Principle = "" })] });
        Draw(desk);
        var rows = Rows(desk);
        Skip(rows[1]);
        Point(rows[0], enter: true);
        Draw(desk);
        Assert.DoesNotContain("Người xem", desk.Words);
        using var source = Attach(desk);
        var fix = All<PaperButton>(desk.Panel!).Single(b => IsShown(b) && b.Text == "Sửa 2 lỗi");
        Assert.Same(fix, Keyboard.Focus(fix));
        Space(fix, down: true);

        var log = Three with { Flaws = [Three.Flaws[0] with { Why = Three.Flaws[0].Why + " Lỗi kiểu này đã gặp 3 lần trước." }, .. Three.Flaws.Skip(1)] };
        await Arrive(desk, log);
        Draw(desk);
        Assert.Equal(rows, Rows(desk));
        Assert.True(rows[1].IsSkipped);
        Assert.Equal(["1"], Boxes(desk));
        Assert.Contains("Người xem không đọc được thông điệp chính. Lỗi kiểu này đã gặp 3 lần trước.", desk.Words);
        Assert.True(fix.IsPressed && fix.IsKeyboardFocused);
        Assert.Equal(1, fix.Opacity);
        Space(fix, down: false);
        Assert.Equal([log.Flaws[0], log.Flaws[2]], sent);
    });

    [Fact]
    public Task Each_severity_has_its_own_number_and_says_so_to_screen_readers() => OnUi(async desk =>
    {
        await Arrive(desk, Three);
        Draw(desk);
        Assert.Equal(["Nghiêm trọng", "Đáng kể", "Nhỏ"], Rows(desk).Select(AutomationProperties.GetItemStatus));
        // A dab is painted at its rim; the minor one is only an outline there.
        Assert.NotEqual(Ui.Pixels(Picture(All<SeverityDab>(desk.Panel!).First())), Ui.Pixels(Picture(All<SeverityDab>(desk.Panel!).ElementAt(1))));
        Assert.True(Ui.At(Picture(All<SeverityDab>(desk.Panel!).Last()), 6, 15).A < 40);
        Assert.True(Ui.At(Picture(All<SeverityDab>(desk.Panel!).ElementAt(1)), 6, 15).A > 200);
        await Task.CompletedTask;

        static BitmapSource Picture(Visual v)
        {
            var image = new RenderTargetBitmap(30, 30, 96, 96, PixelFormats.Pbgra32);
            image.Render(v);
            return image;
        }
    });

    // ---- A review that arrives in two parts

    private static readonly DesignReview Early = Samples.Review with { Ideas = [], Palettes = [] };

    private static BitmapSource Draw(Desk desk) => desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);

    /// <summary>Nothing hides it. IsVisible is always false without a window.</summary>
    private static bool IsShown(DependencyObject? e) => e is null || e is not UIElement { Visibility: not Visibility.Visible } && IsShown(VisualTreeHelper.GetParent(e));

    /// <summary>Where every visible piece of the panel lies, including its slip.</summary>
    private static Dictionary<FrameworkElement, Rect> Places(Desk desk)
    {
        Draw(desk);
        return All<FrameworkElement>(desk.Panel!).Where(e => e is PaperButton or TextBlock or Dab or SeverityDab && IsShown(e)).ToDictionary(e => e, e => e.TransformToAncestor(desk.Panel!).TransformBounds(new Rect(e.RenderSize)));
    }

    private static string[] Tabs(Desk desk) => [.. All<PaperButton>(desk.Panel!).Where(b => b.Visibility == Visibility.Visible && b.Text is "Lỗi" or "Bố cục" or "Màu" && IsShown(b)).Select(b => b.Text)];

    private static async Task Arrive(Desk desk, DesignReview review)
    {
        desk.Overlay.ShowReview(review, Samples.Region);
        await Ui.Settle();
    }

    [Fact]
    public Task The_rest_of_a_review_joins_the_open_panel_and_moves_nothing() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Câu mở đầu.");
        await Arrive(desk, Early);
        Assert.Equal(["Lỗi"], Tabs(desk));
        var (panel, bounds, tia, marks) = (desk.Panel!, desk.Stage.Visible(SurfaceLayer.Panel)!.Bounds, desk.Overlay.Layer.TiaBody, desk.Overlay.Layer.Marks);
        var shown = desk.Stage.Surfaces.Sum(s => s.Shown);
        var before = Places(desk);
        desk.Overlay.AppendReply("Chữ giữa hai lần.");

        await Arrive(desk, Samples.Review with { Flaws = [.. Early.Flaws] });
        Assert.Same(panel, desk.Panel);
        Assert.Equal((bounds, tia), (desk.Stage.Visible(SurfaceLayer.Panel)!.Bounds, desk.Overlay.Layer.TiaBody));
        Assert.Equal(shown, desk.Stage.Surfaces.Sum(s => s.Shown));
        Assert.Same(marks, desk.Overlay.Layer.Marks);
        Assert.Equal(["Lỗi", "Màu", "Bố cục"], Tabs(desk));
        var after = Places(desk);
        Assert.All(before, p => Assert.Equal(p.Value, after[p.Key]));

        // The new tabs work, and what arrived behind the review is there when it is closed.
        desk.Press("Màu");
        Draw(desk);
        desk.Press("#373D36");
        desk.Press("Đóng");
        Assert.Contains("Chữ giữa hai lần.", desk.Words);
    });

    [Fact]
    public Task The_fix_button_means_the_list_on_the_paper() => OnUi(async desk =>
    {
        IReadOnlyList<DesignFlaw>? asked = null;
        desk.Overlay.FixRequested += flaws => asked = flaws;
        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        Draw(desk);
        var fix = All<PaperButton>(desk.Panel!).Single(b => b.Text == "Sửa 2 lỗi");
        var first = All<FlawRow>(desk.Panel!).First();
        DesignFlaw[] final = [Early.Flaws[0], new("Lề quá hẹp", "Nới lề", FlawSeverity.Major, new(10, 10, 50, 50)), new("Ảnh mờ", "Thay ảnh", FlawSeverity.Major, new(90, 90, 50, 50))];
        await Arrive(desk, Samples.Review with { Flaws = final });
        Draw(desk);
        Assert.Contains("Lề quá hẹp. Nới lề.", desk.Words);
        Assert.DoesNotContain("Hai dòng chân trang", desk.Words);
        Assert.Same(first, All<FlawRow>(desk.Panel!).First());
        Assert.Equal(3, desk.Overlay.Layer.Marks.Count);
        // The same button, so it keeps the keyboard.
        Assert.Equal("Sửa 3 lỗi", fix.Text);
        Assert.Equal("Sửa 3 lỗi", System.Windows.Automation.AutomationProperties.GetName(fix));
        // A press meant for the two flaws that were there a moment ago approves nothing.
        desk.Press("Sửa 3 lỗi");
        Assert.Null(asked);
        Assert.True(fix.Opacity < 1);
        await Task.Delay(PaperButton.PauseLength + TimeSpan.FromSeconds(.3));
        Assert.Equal(1, fix.Opacity);
        desk.Press("Sửa 3 lỗi");
        Assert.Equal(final, asked);

        // The usual case: the same flaws again, so there is nothing new to read and no pause.
        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        await Arrive(desk, Samples.Review with { Flaws = [.. Early.Flaws] });
        desk.Press("Sửa 2 lỗi");
        Assert.Equal(Early.Flaws, asked);

        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        await Arrive(desk, Samples.Review with { Flaws = [] });
        Draw(desk);
        Assert.Contains("Không tìm thấy lỗi nào.", desk.Words);
        Assert.Empty(desk.Overlay.Layer.Marks);
        Assert.DoesNotContain(All<PaperButton>(desk.Panel!), b => IsShown(b) && b.Text.StartsWith("Sửa"));
    });

    [Theory]
    [InlineData("Sửa 2 lỗi", "fix 2")]
    [InlineData("Đóng", "cancel")]
    public Task A_press_between_the_two_parts_keeps_the_review_away(string button, string logged) => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        Draw(desk);
        desk.Press(button);
        await Arrive(desk, Samples.Review);
        Assert.Null(desk.Panel);
        Assert.Empty(desk.Overlay.Layer.Marks);
        Assert.Equal([logged], desk.Log);
        // The next reply has its own review.
        desk.Overlay.BeginReply();
        await Arrive(desk, Samples.Review);
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
    });

    [Fact]
    public Task A_press_already_waiting_when_the_rest_arrives_still_counts() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        Draw(desk);
        // The update is on its way to the UI thread while the user clicks.
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        desk.Press("Sửa 2 lỗi");
        await Ui.Settle();
        Assert.Equal(["fix 2"], desk.Log);
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task Stopping_before_the_review_keeps_it_away() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Ui.Settle();
        desk.Press("Dừng");
        await Arrive(desk, Early);
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task Scrolling_the_open_tab_and_a_chosen_layout_survive_the_rest() => OnUi(async desk =>
    {
        DesignFlaw[] many = [.. Enumerable.Range(0, 30).Select(i => new DesignFlaw("Lỗi số " + i, "Sửa chỗ này", FlawSeverity.Minor, new(i, i, 5, 5)))];
        desk.Overlay.BeginReply();
        await Arrive(desk, Early with { Flaws = many });
        Draw(desk);
        var scroll = All<ScrollViewer>(desk.Panel!).Last(s => s.ScrollableHeight > 0);
        scroll.ScrollToVerticalOffset(200);
        Draw(desk);
        Assert.Equal(200, scroll.VerticalOffset);
        await Arrive(desk, Samples.Review with { Flaws = [.. many, new("Thêm một lỗi", "Sửa", FlawSeverity.Minor, new(1, 1, 5, 5))] });
        Draw(desk);
        Assert.Equal(200, scroll.VerticalOffset);
        Assert.True(IsShown(scroll));

        desk.Press("Bố cục");
        Draw(desk);
        All<LayoutCard>(desk.Panel!).ElementAt(1).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        await Arrive(desk, Samples.Review with { Flaws = Early.Flaws, Ideas = [.. Samples.Review.Ideas] });
        Draw(desk);
        Assert.Contains("Tiêu đề là điểm nhìn đầu tiên.", desk.Words);
        Assert.Empty(desk.Overlay.Layer.Marks);
        desk.Press("Áp dụng");
        Assert.Equal(["idea Canh giữa"], desk.Log);
    });

    /// <summary>Gives the panel a window that has the keyboard of this thread but exists only for messages, so nothing shows and the user's own window keeps the focus.</summary>
    private static HwndSource Attach(Desk desk)
    {
        const int onlyMessages = -3;
        var source = new HwndSource(new HwndSourceParameters("test") { ParentWindow = onlyMessages, Width = 900, Height = 900 }) { RootVisual = desk.Stage.Visible(SurfaceLayer.Panel)!.Content };
        desk.Panel!.UpdateLayout();
        return source;
    }

    private static void Space(UIElement on, bool down) => on.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, PresentationSource.FromVisual(on)!, Environment.TickCount, System.Windows.Input.Key.Space) { RoutedEvent = down ? Keyboard.KeyDownEvent : Keyboard.KeyUpEvent });

    private static DesignReview Grown(int palettes, int ideas) => Samples.Review with
    {
        // New lists with equal contents, as they come from the reply.
        Flaws = [.. Samples.Review.Flaws.Select(f => f with { })],
        Palettes = [.. Enumerable.Range(0, palettes).Select(i => new Palette("Bảng " + i, [new("#37" + i + "D36", "Chữ"), new("#EFEEE" + i, "Nền")], "Vì sao"))],
        Ideas = [.. Samples.Review.Ideas.Append(new("Một tên dài hơn hẳn", "Vì sao", Samples.Review.Ideas[0].PreviewSvg)).Take(ideas).Select(i => i with { })],
    };

    [Theory]
    [InlineData("Lỗi", "fix 2")]
    [InlineData("Màu", null)]
    [InlineData("Bố cục", "idea Hai cột")]
    public Task A_press_and_the_keyboard_survive_every_arriving_part(string tab, string? logged) => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, tab == "Lỗi" ? Early : Grown(1, tab == "Bố cục" ? 1 : 0));
        if (tab != "Lỗi") desk.Press(tab);
        using var source = Attach(desk);
        var button = All<PaperButton>(desk.Panel!).Single(b => IsShown(b) && b.Text == tab switch { "Lỗi" => "Sửa 2 lỗi", "Màu" => "#370D36", _ => "Áp dụng" });
        Assert.Same(button, Keyboard.Focus(button));
        Space(button, down: true);
        Assert.True(button.IsPressed);
        var place = button.TransformToAncestor(desk.Panel!).TransformBounds(new Rect(button.RenderSize));

        foreach (var part in new[] { Grown(1, 0), Grown(2, 0), Grown(2, 1), Grown(2, 2), Grown(2, 3), Grown(2, 4), Grown(2, 4) }.Where(p => p.Ideas.Count > 0 || tab != "Bố cục"))
        {
            await Arrive(desk, part);
            desk.Panel!.UpdateLayout();
            Assert.True(button.IsPressed && button.IsKeyboardFocused && button.IsMouseCaptured);
            Assert.Equal(place, button.TransformToAncestor(desk.Panel).TransformBounds(new Rect(button.RenderSize)));
        }
        Assert.Equal(["Lỗi", "Màu", "Bố cục"], Tabs(desk));
        Space(button, down: false);
        Assert.Equal(logged is null ? [] : [logged], desk.Log);
        if (logged is null) Assert.Equal("#370D36", desk.Copied);
    });

    [Fact]
    public Task A_card_being_pressed_is_the_one_chosen_and_used() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Grown(1, 2));
        desk.Press("Bố cục");
        using var source = Attach(desk);
        var cards = All<LayoutCard>(desk.Panel!).ToArray();
        Rect Place(LayoutCard c) => c.TransformToAncestor(desk.Panel!).TransformBounds(new Rect(c.RenderSize));
        var places = cards.Select(Place).ToArray();
        Keyboard.Focus(cards[1]);
        Space(cards[1], down: true);
        await Arrive(desk, Grown(1, 3));
        await Arrive(desk, Grown(1, 4));
        desk.Panel!.UpdateLayout();
        Assert.Equal(cards, All<LayoutCard>(desk.Panel).Take(2));
        Assert.Equal(4, All<LayoutCard>(desk.Panel).Count());
        Assert.Equal(places, cards.Select(Place));
        Assert.True(cards[1].IsPressed && cards[1].IsKeyboardFocused);
        Space(cards[1], down: false);
        Assert.Equal([false, true, false, false], All<LayoutCard>(desk.Panel).Select(c => c.IsChosen));
        // The fourth is below the edge of the list, within reach of the wheel and of Tab.
        var list = All<ScrollViewer>(desk.Panel).Last(s => s.IsAncestorOf(cards[0]));
        Assert.True(list.ScrollableHeight > 50);
        await Arrive(desk, Grown(2, 4));
        desk.Press("Áp dụng");
        Assert.Equal(["idea Canh giữa"], desk.Log);
    });

    [Fact]
    public Task A_new_card_lies_crooked_at_once_and_the_others_do_not_turn() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Grown(1, 1));
        desk.Press("Bố cục");
        Draw(desk);
        var before = new List<System.Windows.Media.Matrix>();
        for (var ideas = 1; ideas <= 4; ideas++)
        {
            await Arrive(desk, Grown(1, ideas));
            Draw(desk);
            var now = All<LayoutCard>(desk.Panel!).Select(c => c.RenderTransform.Value).ToList();
            Assert.Equal(ideas, now.Count);
            Assert.Equal(before, now.Take(before.Count));
            Assert.DoesNotContain(now, m => m.IsIdentity);
            before = now;
        }
    });

    [Fact]
    public Task A_layout_that_is_replaced_is_not_used_by_a_press_meant_for_the_old_one() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Grown(1, 2));
        desk.Press("Bố cục");
        using var source = Attach(desk);
        var use = All<PaperButton>(desk.Panel!).Single(b => b.Text == "Áp dụng");
        Keyboard.Focus(use);
        Space(use, down: true);
        var changed = Grown(1, 2);
        await Arrive(desk, changed with { Ideas = [changed.Ideas[0] with { Title = "Ba cột" }, changed.Ideas[1]] });
        Space(use, down: false);
        desk.Press("Áp dụng");
        Assert.Empty(desk.Log);
        Assert.True(use.IsKeyboardFocused);
        await Task.Delay(PaperButton.PauseLength + TimeSpan.FromSeconds(.3));
        desk.Press("Áp dụng");
        Assert.Equal(["idea Ba cột"], desk.Log);
    });

    [Fact]
    public Task The_keyboard_goes_to_the_paper_when_its_piece_is_gone() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Grown(1, 2));
        desk.Press("Bố cục");
        using var source = Attach(desk);
        Keyboard.Focus(All<LayoutCard>(desk.Panel!).Last());
        await Arrive(desk, Grown(1, 1));
        Assert.True(desk.Panel!.IsKeyboardFocused);
    });

    [Fact]
    public Task A_review_without_flaws_says_so_at_once_and_keeps_the_open_tab() => OnUi(async desk =>
    {
        // Zero flaws in any part means there are none.
        desk.Overlay.BeginReply();
        await Arrive(desk, new([], [], []));
        Assert.Contains("Không tìm thấy lỗi nào.", desk.Words);
        Assert.DoesNotContain(All<PaperButton>(desk.Panel!), b => IsShown(b) && b.Text.StartsWith("Sửa"));
        foreach (var part in new[] { Grown(1, 0), Grown(1, 1), Grown(1, 3) }) await Arrive(desk, part with { Flaws = [] });
        Assert.Equal("Lỗi", All<PaperButton>(desk.Panel!).Single(b => b.IsSelected).Text);

        // With something else to show it opens there, and stays there when the layouts come.
        desk.Overlay.BeginReply();
        await Arrive(desk, Grown(1, 0) with { Flaws = [] });
        Assert.Equal("Màu", All<PaperButton>(desk.Panel!).Single(b => b.IsSelected).Text);
        await Arrive(desk, Grown(1, 2) with { Flaws = [] });
        Assert.Equal("Màu", All<PaperButton>(desk.Panel!).Single(b => b.IsSelected).Text);
        Assert.Equal(["Lỗi", "Màu", "Bố cục"], Tabs(desk));
        desk.Press("Lỗi");
        Draw(desk);
        Assert.Contains("Không tìm thấy lỗi nào.", desk.Words);
    });

    [Fact]
    public Task Flaws_stay_usable_when_the_rest_fails() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Arrive(desk, Early);
        var before = Places(desk);
        desk.Overlay.ShowError("Claude ngắt giữa chừng. Hãy hỏi lại.");
        await Ui.Settle();
        Draw(desk);
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
        Assert.Contains("Claude ngắt giữa chừng. Hãy hỏi lại.", desk.Words);
        Assert.All(before.Keys, e => Assert.True(IsShown(e)));
        Assert.Equal(2, desk.Overlay.Layer.Marks.Count);
        desk.Press("Sửa 2 lỗi");
        Assert.Equal(["fix 2"], desk.Log);

        // With the review put away, the error has its own panel.
        desk.Overlay.ShowError("Hỏng.");
        await Ui.Settle();
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
    });

    [Fact]
    public Task A_chosen_layout_is_the_one_reported() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review with { Flaws = [] }, Samples.Region);
        await Ui.Settle();
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        All<LayoutCard>(desk.Panel!).ElementAt(1).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Contains("Tiêu đề là điểm nhìn đầu tiên.", desk.Words);
        desk.Press("Áp dụng");
        Assert.Equal(["idea Canh giữa"], desk.Log);
    });

    [Fact]
    public Task A_busy_clipboard_is_reported_on_the_color() => Ui.RunAsync(async () =>
    {
        var stage = new OffscreenStage();
        using var overlay = new FuseOverlay(new Samples.Settings(new()), null, stage) { Copy = _ => throw new System.Runtime.InteropServices.COMException() };
        overlay.ShowReview(Samples.Review with { Flaws = [], Ideas = [] }, Samples.Region);
        await Ui.Settle();
        stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        var swatch = All<PaperButton>(overlay.Host.Current!).Single(b => b.Text == "#C7D27B");
        swatch.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal("Chưa chép được", swatch.Text);
    });

    [Fact]
    public async Task A_bad_mark_color_fails_where_it_was_passed() => await OnUi(desk =>
    {
        var error = Assert.Throws<ArgumentException>(() => desk.Overlay.ShowMarks(Samples.Region, [new(MarkKind.Box, new(1, 1, 5, 5), null, "red")]));
        Assert.Contains("red", error.Message);
        return Task.CompletedTask;
    });

    // ---- Plans and errors

    /// <summary>A wait that says Esc is stopped by a real Esc, pressed in whatever app the user is in, and gives the key back.</summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public Task A_wait_that_says_Esc_stops_with_Esc_from_any_app(bool progress) => OnUi(async desk =>
    {
        Assert.Null(desk.Stage.Escape);
        if (progress) desk.Overlay.ShowProgress("Đang tạo ảnh");
        else desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.Contains("Esc", desk.Words);
        Assert.False(desk.Stage.Visible(SurfaceLayer.Panel)!.IsActive);
        desk.Stage.Escape!();
        await Ui.Settle();
        Assert.Equal(["cancel"], desk.Log);
        Assert.Null(desk.Panel);
        Assert.Null(desk.Stage.Escape);
    });

    [Fact]
    public Task Esc_goes_back_to_the_users_app_once_the_answer_is_there_or_a_question_is_asked() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.NotNull(desk.Stage.Escape);
        var search = desk.Overlay.ConfirmSearchAsync("q");
        await Ui.Settle();
        Assert.Null(desk.Stage.Escape);
        desk.Press("Đóng");
        Assert.Equal(SearchPermission.Deny, await search);
        await Ui.Settle();
        Assert.NotNull(desk.Stage.Escape);
        desk.Overlay.AppendReply("Xong.");
        await Ui.Settle();
        Assert.Null(desk.Stage.Escape);
        Assert.Empty(desk.Log);
    });

    [Fact]
    public Task Esc_still_stops_a_plan_that_starts_while_a_wait_has_the_key() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        await Ui.Settle();
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        await Ui.Settle();
        desk.Stage.Escape!();
        await Ui.Settle();
        Assert.Equal(["cancel"], desk.Log);
        Assert.Contains("Đã dừng, xong 0/2", desk.Words);
        Assert.Null(desk.Stage.Escape);
    });

    [Fact]
    public Task A_plan_runs_stops_with_Esc_and_can_be_undone() => OnUi(async desk =>
    {
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        await Ui.Settle();
        Assert.NotNull(desk.Stage.Escape);
        desk.ClickTia();
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);

        desk.Stage.Escape!();
        Assert.Equal(["cancel"], desk.Log);
        Assert.Null(desk.Stage.Escape);
        Assert.Contains("Đã dừng, xong 0/2", desk.Words);
        // The step that was under way still finishes.
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        await Ui.Settle();
        Assert.Contains("Đã dừng, xong 1/2", desk.Words);
        desk.Press("Hoàn tác");
        Assert.Equal(["cancel", "undo"], desk.Log);
        Assert.Null(desk.Panel);

        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        desk.Overlay.ShowPlanProgress(Samples.Plan, 2);
        await Ui.Settle();
        Assert.Null(desk.Stage.Escape);
        Assert.Contains("Đã xong 2 bước", desk.Words);
    });

    // ---- Colours

    [Fact]
    public void Each_colour_says_its_role_and_how_text_reads_on_it() => Ui.Run(() =>
    {
        Assert.Equal(21, Contrast.Ratio(Colors.White, Colors.Black), 3);
        Assert.Equal(1, Contrast.Ratio(Colors.Orange, Colors.Orange), 3);
        Assert.Equal(4.48, Contrast.Ratio(Color.FromRgb(0x77, 0x77, 0x77), Colors.White), 2);

        var strip = new PaintStrip(new("Biển", [new("#1F3A5F", "Chữ và nút chính"), new("#F2C94C", " ")], "Vì sao"), _ => "");
        var swatches = All<PaperButton>(strip).ToArray();
        Assert.Equal("Chữ và nút chính. Chữ trắng 11,5:1. Chữ đen 1,8:1", AutomationProperties.GetHelpText(swatches[0]));
        Assert.Equal("Chữ trắng 1,6:1. Chữ đen 13,2:1", AutomationProperties.GetHelpText(swatches[1]));

        var card = (StackPanel)((ToolTip)swatches[0].ToolTip).Content;
        Assert.Equal("Chữ và nút chính", ((TextBlock)card.Children[0]).Text);
        var samples = All<TextBlock>(card).SelectMany(t => t.Inlines.OfType<System.Windows.Documents.Run>()).Where(r => r.Text.EndsWith(":1")).ToArray();
        Assert.Equal(["11,5:1", "1,8:1"], samples.Select(r => r.Text));
        Assert.Equal([false, true], samples.Select(r => r.TextDecorations == TextDecorations.Strikethrough));
        // No role, no empty line.
        Assert.IsType<StackPanel>(((StackPanel)((ToolTip)swatches[1].ToolTip).Content).Children[0]);
    });

    // ---- Welcome

    [Fact]
    public Task The_welcome_shows_the_keys_and_what_is_not_ready_until_Fuse_is_used() => OnUi(async desk =>
    {
        desk.Overlay.ShowWelcome(["Chưa cài Claude Code. Cài rồi mở lại Fuse.", " "]);
        await Ui.Settle();
        Assert.Equal(["Ctrl", "Win", "Alt", "Menu"], All<KeyLabel>(desk.Panel!).Select(k => k.ToString()));
        Assert.Contains("rồi nói, khoanh một vùng, hoặc chỉ vào thứ bạn muốn hỏi.", desk.Words);
        Assert.Contains("Chưa cài Claude Code. Cài rồi mở lại Fuse.", desk.Words);
        Assert.False(desk.Stage.Visible(SurfaceLayer.Panel)!.IsActive);
        // Holding the keys is using it.
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Null(desk.Panel);

        desk.Overlay.ShowWelcome([]);
        await Ui.Settle();
        Assert.Single(Texts(desk.Panel!), t => t.StartsWith("rồi nói"));
        desk.Panel!.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
        Assert.Null(desk.Panel);

        desk.Overlay.ShowWelcome([]);
        await Ui.Settle();
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Null(desk.Panel);
    });

    // ---- Fresh eyes

    [Fact]
    public void Each_view_keeps_the_size_and_changes_what_it_says() => Ui.Run(() =>
    {
        var source = PanelFactory.ReadImage(Samples.Picture(160, 100));
        var views = Enum.GetValues<FreshView>().ToDictionary(v => v, v => FreshEyes.Apply(source, v));
        Assert.All(views.Values, v => Assert.Equal((160, 100), (v.PixelWidth, v.PixelHeight)));
        var gray = Ui.At(views[FreshView.Gray], 120, 50);
        Assert.True(gray.R == gray.G && gray.G == gray.B);
        Assert.Equal(Ui.At(source, 3, 50), Ui.At(views[FreshView.Mirrored], 156, 50));
        // Blurred: neighbours run into each other where the source has a hard edge.
        Assert.NotEqual(Ui.At(source, 96, 25), Ui.At(views[FreshView.Blurred], 96, 25));
        // Small: the corner is the dark ground, the middle still the picture.
        Assert.Equal(Ink.IronColor, Ui.At(views[FreshView.Small], 2, 2));
        Assert.Equal(FreshView.Normal, FreshEyes.Next(FreshView.Mirrored));
    });

    private static readonly Screenshot Area = new(Samples.Picture(400, 300), 400, 300, new(40, 40, 400, 300));

    [Fact]
    public Task Fresh_eyes_lay_the_area_over_itself_and_hide_the_boxes_meanwhile() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Area);
        await Ui.Settle();
        var eyes = All<FreshEyesButton>(desk.Panel!).Single();
        var canvas = desk.Overlay.Layer.Canvases.Single();
        var seen = new List<string>();
        for (var i = 0; i < 4; i++)
        {
            eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
            seen.Add(AutomationProperties.GetItemStatus(eyes));
            Assert.Empty(desk.Overlay.Layer.Marks);
            Assert.False(canvas.IsEmpty);
        }
        Assert.Equal(["Đen trắng", "Nhòe", "Thu nhỏ", "Lật ngang"], seen);
        eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(2, desk.Overlay.Layer.Marks.Count);
        Assert.True(canvas.IsEmpty is false);

        // Gone with the panel.
        eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        desk.Press("Đóng");
        Assert.True(canvas.IsEmpty);
    });

    [Fact]
    public Task An_area_that_cannot_be_read_says_so_and_stays_as_it_is() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        var eyes = All<FreshEyesButton>(desk.Panel!).Single();
        eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(FreshView.Normal, eyes.View);
        Assert.Contains("Không đọc được ảnh vùng này", desk.Words);
        Assert.Equal(2, desk.Overlay.Layer.Marks.Count);
    });

    // ---- Before and after, and undo later

    private static Screenshot Crop(int width = 200, int height = 120) => new(Samples.Picture(width, height), width, height, new(100, 100, width, height));

    private static async Task Finish(Desk desk)
    {
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        desk.Overlay.ShowPlanProgress(Samples.Plan, 2);
        await Ui.Settle();
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public Task The_done_bubble_offers_a_comparison_whenever_it_arrives(bool isBeforeTheBubble) => OnUi(async desk =>
    {
        if (isBeforeTheBubble)
        {
            desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
            desk.Overlay.OfferComparison(Crop(), Crop());
            desk.Overlay.ShowPlanProgress(Samples.Plan, 2);
            await Ui.Settle();
        }
        else
        {
            await Finish(desk);
            Assert.DoesNotContain("So sánh", desk.Words);
            desk.Overlay.OfferComparison(Crop(), Crop());
            await Ui.Settle();
        }
        Assert.Equal(["Đã xong 2 bước", "So sánh", "Hoàn tác"], Texts(desk.Panel!).Take(3));
        desk.Press("So sánh");
        var picture = All<FlipPicture>(desk.Panel!).Single();
        Assert.Contains("Giữ chuột trên ảnh để xem bản trước", desk.Words);
        Assert.False(picture.IsShowingBefore);
        picture.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonDownEvent });
        Assert.True(picture.IsShowingBefore);
        picture.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
        Assert.False(picture.IsShowingBefore);
        desk.Press("Hoàn tác");
        Assert.Equal(["undo"], desk.Log);
        Assert.Null(desk.Panel);
    });

    [Fact]
    public Task Space_shows_the_area_before_while_it_is_held() => OnUi(async desk =>
    {
        await Finish(desk);
        desk.Overlay.OfferComparison(Crop(), Crop(1200, 400));
        await Ui.Settle();
        desk.Press("So sánh");
        using var source = Attach(desk);
        var picture = All<FlipPicture>(desk.Panel!).Single();
        // A wide crop is made smaller to fit, the same for both.
        Assert.Equal(FlipPicture.MostWidth, picture.DesiredSize.Width, 1);
        Keyboard.Focus(picture);
        Space(picture, down: true);
        Assert.True(picture.IsShowingBefore);
        Space(picture, down: false);
        Assert.False(picture.IsShowingBefore);
    });

    [Fact]
    public Task A_comparison_that_cannot_be_read_says_so_and_still_undoes() => OnUi(async desk =>
    {
        await Finish(desk);
        desk.Overlay.OfferComparison(Crop() with { Png = [1, 2, 3] }, Crop());
        await Ui.Settle();
        desk.Press("So sánh");
        Assert.Contains("Không đọc được ảnh trước và sau", desk.Words);
        Assert.Empty(All<FlipPicture>(desk.Panel!));
        desk.Press("Hoàn tác");
        Assert.Equal(["undo"], desk.Log);
    });

    [Fact]
    public Task A_new_plan_forgets_the_last_comparison() => OnUi(async desk =>
    {
        await Finish(desk);
        desk.Overlay.OfferComparison(Crop(), Crop());
        await Finish(desk);
        Assert.DoesNotContain("So sánh", desk.Words);
    });

    [Fact]
    public Task An_error_during_a_plan_offers_undo_and_frees_Esc() => OnUi(async desk =>
    {
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        desk.Overlay.ShowError("PowerPoint đã đóng. Mở lại rồi thử lại.");
        await Ui.Settle();
        Assert.Null(desk.Stage.Escape);
        desk.Press("Hoàn tác");
        Assert.Equal(["undo"], desk.Log);
        desk.Overlay.ShowError("Mất mạng.");
        await Ui.Settle();
        Assert.DoesNotContain("Hoàn tác", desk.Words);
    });

    [Fact]
    public Task Progress_covers_the_reply_and_gives_it_back() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Đang làm.");
        desk.Overlay.ShowProgress("Đang tạo ảnh");
        await Ui.Settle();
        Assert.Contains("Đang tạo ảnh", desk.Words);
        desk.Overlay.ShowProgress(null);
        await Ui.Settle();
        Assert.Contains("Đang làm.", desk.Words);
    });

    // ---- Text and layout in both languages

    [Fact]
    public void Both_languages_have_the_same_texts_and_blanks()
    {
        var source = new ResourceManager("Fuse.Overlay.Strings", typeof(Words).Assembly);
        Dictionary<string, string> Read(CultureInfo culture) => source.GetResourceSet(culture, true, false)!.Cast<DictionaryEntry>().ToDictionary(e => (string)e.Key, e => (string)e.Value!);
        Dictionary<string, string> en = Read(CultureInfo.InvariantCulture), vi = Read(Words.Vietnamese);
        Assert.Equal(en.Keys.Order(), vi.Keys.Order());
        foreach (var (key, text) in en)
        {
            Assert.False(string.IsNullOrWhiteSpace(vi[key]), key);
            static IEnumerable<string> Blanks(string t) => System.Text.RegularExpressions.Regex.Matches(t, @"\{\d\}").Select(m => m.Value).Distinct().Order();
            Assert.Equal(Blanks(text), Blanks(vi[key]));
        }
    }

    [Theory]
    [InlineData(UiLanguage.Vietnamese)]
    [InlineData(UiLanguage.English)]
    public Task Long_text_wraps_and_scrolls_inside_the_paper(UiLanguage language) => OnUi(async desk =>
    {
        var sentence = string.Concat(Enumerable.Repeat("Căn thẳng toàn bộ các dòng chữ ở chân trang theo mép trái của tiêu đề. ", 6)) + new string('w', 200);
        var plan = Samples.Plan with { Steps = [.. Enumerable.Repeat(new EditStep(sentence, "a", new Dictionary<string, string>()), 12)] };
        var review = Samples.Review with { Flaws = [.. Enumerable.Repeat(new DesignFlaw(sentence, sentence, FlawSeverity.Major, new(1, 1, 5, 5)), 12)] };
        foreach (var show in new Action[] { () => _ = desk.Overlay.ConfirmPlanAsync(plan), () => desk.Overlay.ShowError(sentence), () => desk.Overlay.ShowReview(review, Samples.Region), () => desk.Overlay.ShowProgress(sentence), () => _ = desk.Overlay.ConfirmSearchAsync(sentence) })
        {
            show();
            await Ui.Settle();
            var surface = desk.Stage.Visible(SurfaceLayer.Panel)!;
            surface.Picture(1.5);
            var panel = desk.Panel!;
            var work = desk.Stage.Monitors[0].Work;
            Assert.True(panel.ActualHeight * 1.5 <= work.Height);
            foreach (var button in All<PaperButton>(panel).Where(b => b.Visibility == Visibility.Visible))
            {
                var place = button.TransformToAncestor(panel).TransformBounds(new Rect(button.RenderSize));
                Assert.True(place.Left >= -1 && place.Right <= panel.ActualWidth + 1, $"{panel.Kind}: \"{button.Text}\" at {place} of {panel.ActualWidth}");
            }
            desk.Overlay.ShowProgress(null);
        }
    }, language, OffscreenStage.Screen(1366, 768, 1.5));

    [Theory]
    [InlineData("poster hội sách 2026", "poster hội sách 2026")]
    [InlineData("a\r\nb\u2028c", "a↵b↵c")]
    [InlineData("a\tb\0c\u001Bd", "a\uFFFDb\uFFFDc\uFFFDd")]
    // Zero-width space, right-to-left override, a tag letter, a variation selector, a Hangul filler and an empty Braille cell.
    [InlineData("a\u200Bb\u202Ec\U000E0041d\U000E0100e\u3164f\u2800g", "a\uFFFDb\uFFFDc\uFFFDd\uFFFDe\uFFFDf\uFFFDg")]
    [InlineData(" a  b\u00A0c\u3000d ", "␣a ␣b␣c␣d␣")]
    public Task A_search_shows_everything_that_will_be_sent(string query, string shown) => OnUi(async desk =>
    {
        _ = desk.Overlay.ConfirmSearchAsync(query);
        await Ui.Settle();
        Assert.Contains(shown, Texts(desk.Panel!));
    });

    [Fact]
    public Task A_long_search_can_be_read_to_its_end() => OnUi(async desk =>
    {
        _ = desk.Overlay.ConfirmSearchAsync(string.Concat(Enumerable.Repeat("poster hội sách ", 400)) + new string('w', 500) + " cuối");
        await Ui.Settle();
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        var query = All<TextBlock>(desk.Panel!).Single(t => new System.Windows.Documents.TextRange(t.ContentStart, t.ContentEnd).Text.EndsWith("cuối"));
        Assert.Equal((TextWrapping.Wrap, TextTrimming.None), (query.TextWrapping, query.TextTrimming));
        var scroll = All<ScrollViewer>(desk.Panel!).First(s => s.IsAncestorOf(query));
        Assert.True(scroll.ScrollableHeight > 0);
        // The whole text lies inside what can be scrolled to, and the buttons come after it.
        var content = (FrameworkElement)scroll.Content;
        var place = query.TransformToAncestor(content).TransformBounds(new Rect(query.RenderSize));
        Assert.InRange(query.ContentEnd.GetCharacterRect(System.Windows.Documents.LogicalDirection.Backward).Bottom, 1, query.ActualHeight + 1);
        Assert.True(place.Left >= 0 && place.Right <= content.ActualWidth && place.Bottom <= content.ActualHeight);
        Assert.All(All<PaperButton>(content), b => Assert.True(b.TranslatePoint(default, content).Y >= place.Bottom));
    });

    [Theory]
    [InlineData(1)]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(1.75)]
    public Task No_paper_is_cut_off_by_its_window(double scale) => OnUi(async desk =>
    {
        foreach (var show in new Func<Task>[] { () => desk.Overlay.ConfirmPlanAsync(Samples.Plan), () => desk.Overlay.ShowImageAsync(new(Samples.Picture(), null)), () => desk.Overlay.ConfirmSearchAsync("q"), () => desk.Overlay.AskForTextAsync(new(500, 500)) })
        {
            var asked = show();
            await Ui.Settle();
            Assert.False(asked.IsCompleted);
            desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(scale);
            // WPF clips an element to its slot when that is even a fraction of a unit too small.
            var slot = System.Windows.Controls.Primitives.LayoutInformation.GetLayoutSlot(desk.Panel!);
            var margin = desk.Panel!.Margin;
            Assert.True(slot.Width - margin.Left - margin.Right >= desk.Panel.ActualWidth, $"{desk.Panel.Kind}: {desk.Panel.ActualWidth} in {slot.Width}");
            Assert.True(slot.Height - margin.Top - margin.Bottom >= desk.Panel.ActualHeight, $"{desk.Panel.Kind}: {desk.Panel.ActualHeight} in {slot.Height}");
        }
    }, null, OffscreenStage.Screen(1920, 1200, scale));

    [Fact]
    public Task Slips_stay_small_and_do_not_change_when_drawn_again() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        var surface = desk.Stage.Visible(SurfaceLayer.Panel)!;
        var first = Ui.Pixels(surface.Picture(1));
        Assert.True(desk.Panel!.Slips.Count >= 4);
        Assert.InRange(desk.Panel.Slips.Average(s => s.Percent), .0499, .0501);
        Assert.All(desk.Panel.Slips, s => Assert.True(s.Percent <= .08));
        Assert.Equal(first, Ui.Pixels(surface.Picture(1)));
    });

    // ---- Automation

    /// <summary>Every control a user can act on, named by its id and the ids of the controls around it that have one.</summary>
    private static List<string> AutomationIds(DependencyObject root)
    {
        var found = new List<string>();
        void Walk(DependencyObject at, string path)
        {
            for (var i = 0; i < VisualTreeHelper.GetChildrenCount(at); i++)
            {
                var child = VisualTreeHelper.GetChild(at, i);
                var id = AutomationProperties.GetAutomationId(child);
                var here = id.Length > 0 ? path + "/" + id : path;
                if (child is System.Windows.Controls.Primitives.ButtonBase or System.Windows.Controls.Primitives.TextBoxBase or FlipPicture or FlawRow or TiaView)
                    found.Add(id.Length > 0 ? here : "<no id> " + child.GetType().Name + " " + AutomationProperties.GetName(child));
                Walk(child, here);
            }
        }
        Walk(root, "");
        return found;
    }

    /// <summary>Each panel as it looks, one list of ids per view.</summary>
    private static async Task<List<List<string>>> EveryPanelsIds(UiLanguage language)
    {
        var views = new List<List<string>>();
        using var desk = new Desk(language);
        void Look()
        {
            desk.Panel!.UpdateLayout();
            views.Add([.. AutomationIds(desk.Panel).Select(id => desk.Panel.Kind + id)]);
        }
        async Task Take(Action show)
        {
            show();
            await Ui.Settle();
            Look();
            for (var i = 0; i < 3 && desk.Panel is { } open; i++) open.Closed?.Invoke();
            await Ui.Settle();
        }
        views.Add([AutomationProperties.GetAutomationId(desk.Overlay.Layer.Tia)]);
        desk.Overlay.SetCommands(SomeCommands);
        await Take(() => _ = desk.Overlay.AskForTextAsync(new(400, 400)));
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        await Take(() => Box(desk).Text = "hoan");
        await Take(() => desk.Overlay.ShowDiagnostics(SomeChecks));
        await Take(desk.Overlay.BeginReply);
        await Take(() =>
        {
            desk.Overlay.BeginReply();
            desk.Overlay.AppendReply("Một câu.");
        });
        await Take(() => _ = desk.Overlay.ConfirmPlanAsync(Samples.Plan));
        await Take(() => _ = desk.Overlay.ConfirmSearchAsync("q"));
        await Take(() => _ = desk.Overlay.ShowImageAsync(new(Samples.Picture(), null)));
        desk.Overlay.BeginReply();
        await Arrive(desk, Samples.Review with { Flaws = Three.Flaws });
        void Press(string id) => All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == id).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        foreach (var tab in new[] { "TabColors", "TabLayouts" })
        {
            Press(tab);
            Look();
        }
        await Take(() => Press("TabFlaws"));
        await Take(() => desk.Overlay.ShowError("Hỏng."));
        return views;
    }

    [Fact]
    public Task Every_control_has_an_automation_id_that_is_the_same_in_both_languages() => Ui.RunAsync(async () =>
    {
        var vietnamese = await EveryPanelsIds(UiLanguage.Vietnamese);
        var english = await EveryPanelsIds(UiLanguage.English);
        var all = vietnamese.SelectMany(v => v).ToArray();
        Assert.DoesNotContain(all, id => id.Contains("<no id>"));
        Assert.Equal(all, english.SelectMany(v => v));
        Assert.Contains("Tia", all);
        Assert.Contains("Island/Palette1/Color1", all);
        Assert.Contains("Island/Flaw2/Flaw2Include", all);
        Assert.Contains("Island/Fix", all);
        Assert.Contains("Island/AskFan/CommandUndo", all);
        Assert.Contains("Island/DiagnosticClaude", all);
        Assert.Contains("Island/CopyReport", all);
        // Never twice in one view.
        Assert.All(vietnamese, view => Assert.Equal(view.Distinct(), view));
    });

    // ---- The fuse cord

    private static FuseCord LitAt(TimeSpan[] now, bool moves = true, FuseCord? after = null)
    {
        var cord = new FuseCord(moves, after);
        cord.Clock = () => now[0];
        return cord;
    }

    [Fact]
    public void Unmeasured_work_burns_ever_slower_and_never_reaches_the_bomb() => Ui.Run(() =>
    {
        var now = new[] { TimeSpan.Zero };
        var cord = LitAt(now);
        var burnt = new List<double>();
        foreach (var seconds in new[] { 0, 3, 6, 9, 12, 60, 3600 })
        {
            now[0] = TimeSpan.FromSeconds(seconds);
            burnt.Add(cord.Burnt());
        }
        Assert.Equal(0, burnt[0]);
        Assert.Equal(burnt.Order(), burnt);
        // The same three seconds burn less each time.
        Assert.True(burnt[1] - burnt[0] > burnt[2] - burnt[1] && burnt[2] - burnt[1] > burnt[3] - burnt[2]);
        Assert.InRange(burnt[^1], FuseCord.MostUnmeasured - .01, FuseCord.MostUnmeasured);
        Assert.False(cord.IsMeasured);
    });

    [Fact]
    public void Measured_work_never_burns_past_the_step_under_way_and_never_goes_back() => Ui.Run(() =>
    {
        var now = new[] { TimeSpan.Zero };
        var cord = LitAt(now);
        cord.Measure(1 / 3.0, 1 / 3.0);
        Assert.Equal(1 / 3.0, cord.Burnt(), 3);
        now[0] = TimeSpan.FromHours(1);
        Assert.InRange(cord.Burnt(), 1 / 3.0, 1 / 3.0 + FuseCord.IntoStep / 3 + 1e-9);
        var before = cord.Burnt();
        cord.Measure(.2, .1);
        Assert.True(cord.Burnt() >= before);
        cord.Measure(2 / 3.0, 1 / 3.0);
        Assert.True(cord.Burnt() >= 2 / 3.0 && cord.Burnt() < 1);
        // A rebuilt panel's cord carries on from the same place.
        var next = LitAt(now, after: cord);
        Assert.Equal(cord.Burnt(), next.Burnt(), 6);
        Assert.True(next.IsMeasured);
    });

    [Fact]
    public Task A_plan_shows_its_steps_on_the_cord() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        await Ui.Settle();
        var first = desk.Panel!.Cord!;
        Assert.True(first.IsMeasured);
        Assert.Contains(first, All<FuseCord>(desk.Panel));
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        await Ui.Settle();
        var second = desk.Panel!.Cord!;
        Assert.NotSame(first, second);
        Assert.True(second.Burnt() >= 1.0 / Samples.Plan.Steps.Count);
        // The last step done sets it off, and the result is already there under the smoke.
        desk.Overlay.ShowPlanProgress(Samples.Plan, Samples.Plan.Steps.Count);
        // The pop lasts 400 ms; a busy machine can take longer than that to settle, so it is watched for as it plays.
        CordEnd? seen = null;
        for (var waited = 0; seen is null && waited < 2000; waited += 10)
        {
            await Task.Delay(10);
            seen = desk.Overlay.Host.Ending?.End;
        }
        await Ui.Settle();
        Assert.Null(desk.Panel!.Cord);
        Assert.Equal(CordEnd.Pop, seen);
    });

    [Fact]
    public Task An_answer_sets_the_cord_off_over_it_and_the_smoke_clears_by_itself() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.NotNull(desk.Panel!.Cord);
        Assert.Null(desk.Overlay.Host.Ending);
        desk.Overlay.AppendReply("Câu trả lời.");
        await Ui.Settle();
        var ending = desk.Overlay.Host.Ending!;
        Assert.Equal(CordEnd.Pop, ending.End);
        // The answer is in place at once; the pop only plays over it.
        Assert.Contains("Câu trả lời.", desk.Words);
        Assert.False(ending.IsHitTestVisible);
        // More of the answer does not set off another.
        desk.Overlay.AppendReply(" Thêm.");
        await Ui.Settle();
        Assert.Same(ending, desk.Overlay.Host.Ending);
        // It goes by itself once played; a busy machine may run its timer a little late.
        await Task.Delay(CordEnding.Length);
        for (var waited = 0; desk.Overlay.Host.Ending is not null && waited < 1500; waited += 50) await Task.Delay(50);
        await Ui.Settle();
        Assert.Null(desk.Overlay.Host.Ending);
        Assert.Empty(OverlayTests.All<CordEnding>((DependencyObject)desk.Panel!.Parent));
    });

    [Fact]
    public Task A_review_sets_the_cord_off_too() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        desk.Overlay.BeginReply();
        await Arrive(desk, Samples.Review);
        Assert.Equal(PanelKind.Island, desk.Panel!.Kind);
        Assert.Equal(CordEnd.Pop, desk.Overlay.Host.Ending?.End);
    });

    [Fact]
    public Task A_failure_puts_the_spark_out_instead() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        desk.Overlay.ShowProgress("Đang tải giọng nói");
        await Ui.Settle();
        desk.Overlay.ShowError("Không tải được.");
        await Ui.Settle();
        Assert.Contains("Không tải được.", desk.Words);
        Assert.Equal(CordEnd.Fizzle, desk.Overlay.Host.Ending?.End);
    });

    [Fact]
    public Task Stopping_the_wait_just_puts_it_away() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        desk.Overlay.ShowProgress("Đang tải giọng nói");
        await Ui.Settle();
        var cord = desk.Panel!.Cord!;
        var now = new[] { TimeSpan.FromSeconds(7) };
        cord.Clock = () => now[0];
        // A new line for the same download keeps the spark where it was.
        desk.Overlay.ShowProgress("Đang tải giọng nói, 40%");
        await Ui.Settle();
        Assert.NotSame(cord, desk.Panel!.Cord);
        Assert.Equal(cord.Burnt(), desk.Panel.Cord!.Burnt(), 6);
        Assert.True(cord.Burnt() > .2);
        desk.Press("Dừng");
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Null(desk.Overlay.Host.Ending);
        Assert.Equal(["cancel"], desk.Log);
    });

    [Fact]
    public Task Without_animations_the_cord_stands_still_and_the_result_comes_straight() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Overlay.BeginReply();
        await Ui.Settle();
        var cord = desk.Panel!.Cord!;
        var now = new[] { TimeSpan.Zero };
        cord.Clock = () => now[0];
        var still = cord.Burnt();
        now[0] = TimeSpan.FromMinutes(5);
        Assert.Equal(still, cord.Burnt());
        Assert.InRange(still, .1, .9);
        desk.Overlay.AppendReply("Câu trả lời.");
        await Ui.Settle();
        Assert.Null(desk.Overlay.Host.Ending);
        Assert.Contains("Câu trả lời.", desk.Words);
        var plan = LitAt(now, moves: false);
        plan.Measure(.5, .25);
        now[0] += TimeSpan.FromMinutes(5);
        Assert.Equal(.5, plan.Burnt());
    });

    /// <summary>The pop is laid over the answer while it is placed, so the answer is not seen later than before.</summary>
    [Fact]
    public Task The_pop_costs_the_answer_less_than_fifty_milliseconds() => Ui.RunAsync(async () =>
    {
        async Task<double> Median(bool motion)
        {
            var times = new List<double>();
            for (var i = 0; i < 9; i++)
            {
                using var desk = new Desk();
                desk.Stage.MotionEnabled = motion;
                desk.Overlay.BeginReply();
                await Ui.Settle();
                var watch = System.Diagnostics.Stopwatch.StartNew();
                desk.Overlay.AppendReply("Câu trả lời.");
                await Ui.Settle();
                desk.Panel!.UpdateLayout();
                times.Add(watch.Elapsed.TotalMilliseconds);
                Assert.Equal(motion, desk.Overlay.Host.Ending is not null);
            }
            return times.Order().ElementAt(times.Count / 2);
        }
        await Median(true);
        var still = await Median(false);
        var popping = await Median(true);
        Assert.True(popping - still < 50, $"{popping:0.0} ms with the pop, {still:0.0} ms without");
    });

    [Fact]
    public void Each_frame_of_the_cord_draws() => Ui.Run(() =>
    {
        var now = new[] { TimeSpan.FromSeconds(4) };
        foreach (var look in new FrameworkElement[] { LitAt(now), LitAt(now, moves: false), new CordEnding(CordEnd.Pop, .6) { Clock = () => TimeSpan.FromMilliseconds(200) }, new CordEnding(CordEnd.Fizzle, .6) { Clock = () => TimeSpan.FromMilliseconds(200) } })
        {
            look.Measure(new Size(look.Width, look.Height));
            look.Arrange(new Rect(0, 0, look.Width, look.Height));
            var image = new RenderTargetBitmap((int)look.Width, (int)look.Height, 96, 96, PixelFormats.Pbgra32);
            image.Render(look);
            var pixels = new byte[image.PixelWidth * image.PixelHeight * 4];
            image.CopyPixels(pixels, image.PixelWidth * 4, 0);
            // Something orange or iron is on the paper: the spark, the rope or the smoke.
            Assert.Contains(Enumerable.Range(0, pixels.Length / 4), i => pixels[i * 4 + 3] > 200);
        }
    });

    // ---- Settings

    [Fact]
    public void Settings_save_each_change_and_say_when_they_cannot() => Ui.Run(() =>
    {
        var settings = new Samples.Settings(new(UiLanguage.English));
        var window = new SettingsWindow(settings);
        UIElement Content()
        {
            var content = (UIElement)window.Content;
            content.Measure(new(500, 900));
            content.Arrange(new(content.DesiredSize));
            return content;
        }
        var checks = All<PaperCheck>(Content()).ToArray();
        Assert.Equal(8, checks.Length);
        foreach (var check in checks) check.IsChecked = !check.IsChecked;
        Assert.Equal(new FuseSettings(UiLanguage.English, true, true, null, false, false, true, KeepBrand: false, ShareUsage: false, SoundEnabled: false), settings.Current);
        Assert.DoesNotContain(All<PaperButton>(Content()), b => b.Text == "Delete");
        Assert.Contains(Texts(Content()), t => t == "Choose folder");

        All<PaperButton>(Content()).Single(b => b.Text == "Tiếng Việt").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(UiLanguage.Vietnamese, settings.Current.Language);
        Assert.Contains(Texts(Content()), t => t == "Chọn thư mục");

        settings.Failure = new IOException("ổ đĩa đầy");
        var voice = All<PaperCheck>(Content()).First();
        voice.IsChecked = false;
        Assert.Contains(Texts(Content()), t => t.Contains("ổ đĩa đầy"));
        Assert.True(All<PaperCheck>(Content()).First().IsChecked);
        window.Close();
    });

    /// <summary>Writes when told to, and only then is a change in <see cref="Current"/>, as a file on a slow disk.</summary>
    private sealed class SlowSettings(FuseSettings current) : ISettingsStore
    {
        public FuseSettings Current { get; private set; } = current;
        public Queue<(FuseSettings Wanted, TaskCompletionSource Done)> Writes { get; } = [];
        public event Action<FuseSettings>? Changed;

        public Task SaveAsync(FuseSettings settings, CancellationToken ct = default)
        {
            var done = new TaskCompletionSource();
            Writes.Enqueue((settings, done));
            return done.Task;
        }

        public void Write(Exception? failure = null)
        {
            var (wanted, done) = Writes.Dequeue();
            if (failure is not null)
            {
                done.SetException(failure);
                return;
            }
            Current = wanted;
            Changed?.Invoke(wanted);
            done.SetResult();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public Task Two_quick_changes_in_settings_both_stay(bool firstFails) => Ui.RunAsync(async () =>
    {
        var settings = new SlowSettings(new(UiLanguage.Vietnamese));
        var window = new SettingsWindow(settings);
        PaperCheck[] Checks()
        {
            var content = (UIElement)window.Content;
            content.Measure(new(500, 900));
            content.Arrange(new(content.DesiredSize));
            return [.. All<PaperCheck>(content)];
        }
        PaperCheck Check(string id) => Checks().Single(c => System.Windows.Automation.AutomationProperties.GetAutomationId(c) == id);
        Assert.True(settings.Current is { ShareUsage: true, SoundEnabled: true });
        // The second comes before the first is on the disk.
        Check("ShareUsage").IsChecked = false;
        Check("SoundEnabled").IsChecked = false;
        settings.Write(firstFails ? new IOException("ổ đĩa đầy") : null);
        await Ui.Settle();
        settings.Write();
        await Ui.Settle();
        Assert.Empty(settings.Writes);
        Assert.False(settings.Current.SoundEnabled);
        Assert.Equal(firstFails, settings.Current.ShareUsage);
        // A failure is still said after the change behind it was saved.
        Checks();
        Assert.Equal(firstFails, Texts(window.Content as UIElement ?? window).Any(t => t.Contains("ổ đĩa đầy")));
        // What the boxes show is what is stored.
        Assert.Equal(settings.Current.ShareUsage, Check("ShareUsage").IsChecked);
        Assert.Equal(settings.Current.SoundEnabled, Check("SoundEnabled").IsChecked);
        window.Close();
    });

    [Fact]
    public Task The_skill_log_can_be_deleted_from_settings_and_says_when_it_cannot() => Ui.RunAsync(async () =>
    {
        var settings = new Samples.Settings(new(UiLanguage.Vietnamese, KeepSkillLog: true));
        var deletes = 0;
        Exception? failure = new UnauthorizedAccessException("tệp đang mở");
        var window = new SettingsWindow(settings)
        {
            DeleteSkillLog = async () =>
            {
                await Task.Yield();
                deletes++;
                if (failure is { } e) throw e;
            },
        };
        UIElement Content()
        {
            var content = (UIElement)window.Content;
            content.Measure(new(500, 900));
            content.Arrange(new(content.DesiredSize));
            return content;
        }
        Assert.True(All<PaperCheck>(Content()).Last().IsChecked);
        void Delete() => All<PaperButton>(Content()).Single(b => b.Text == "Xóa").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Delete();
        await Ui.Settle();
        Assert.Contains(Texts(Content()), t => t == "Không xóa được: tệp đang mở");
        failure = null;
        Delete();
        await Ui.Settle();
        Assert.Equal(2, deletes);
        Assert.Contains(Texts(Content()), t => t == "Đã xóa");
        Assert.DoesNotContain(Texts(Content()), t => t.StartsWith("Không xóa được"));
        // Deleting the log does not change whether one is kept.
        Assert.True(settings.Current.KeepSkillLog);
        window.Close();
    });

    [Fact]
    public void The_windows_have_automation_ids_and_the_language_window_cannot_be_resized() => Ui.Run(() =>
    {
        var language = new LanguageWindow(new Samples.Settings(new()));
        Assert.Equal(ResizeMode.NoResize, language.ResizeMode);
        Assert.Equal(["/Vietnamese", "/English"], AutomationIds((DependencyObject)language.Content));
        language.Close();
        var settings = new SettingsWindow(new Samples.Settings(new(UiLanguage.English, SaveScreenshots: true))) { DeleteSkillLog = () => Task.CompletedTask };
        Assert.Equal(["/LanguageVietnamese", "/LanguageEnglish", "/VoiceEnabled", "/MenuKeyEnabled", "/SummonKeyNone", "/SummonKeyCapsLock", "/SummonKeyRightCtrl", "/SummonKeyRightAlt", "/SummonKeyScrollLock", "/SummonKeyPause", "/StartWithWindows", "/SaveScreenshots", "/ChooseFolder", "/SoundEnabled", "/SoundQuiet", "/SoundNormal", "/SoundLoud", "/KeepBrand", "/KeepSkillLog", "/DeleteSkillLog", "/ShareUsage"], AutomationIds((DependencyObject)settings.Content));
        settings.Close();
    });

    [Fact]
    public void The_first_launch_window_saves_the_language() => Ui.Run(() =>
    {
        var settings = new Samples.Settings(new());
        var window = new LanguageWindow(settings);
        var content = (UIElement)window.Content;
        content.Measure(new(500, 900));
        content.Arrange(new(content.DesiredSize));
        All<PaperButton>(content).Single(b => b.Text == "English").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(UiLanguage.English, settings.Current.Language);
    });
}

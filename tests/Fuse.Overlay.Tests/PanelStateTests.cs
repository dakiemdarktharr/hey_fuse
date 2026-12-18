using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Sounds;
using Fuse.Overlay.Tutorial;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>What an open panel does when something else happens: another error, another language, a failure, a second press.</summary>
public partial class OverlayTests
{
    private static string? Notice(Desk desk) => All<TextBlock>(desk.Panel!).SingleOrDefault(t => AutomationProperties.GetAutomationId(t) == "AskNotice")?.Text;

    // ---- Errors

    [Theory]
    [InlineData(UiLanguage.Vietnamese)]
    [InlineData(UiLanguage.English)]
    public Task An_error_said_as_the_box_opens_is_read_in_the_box_and_does_not_come_back(UiLanguage language) => OnUi(async desk =>
    {
        const string deaf = "Giọng nói chưa sẵn sàng nên Fuse không nghe được. Gõ câu hỏi vào ô này; xem tiến độ tải ở biểu tượng Fuse cạnh đồng hồ.";
        desk.Overlay.SetCommands(SomeCommands);
        desk.Overlay.ShowError(deaf);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Equal(deaf, Notice(desk));
        // Whole, above the box and clear of the close button and of Tia.
        Rect Where(UIElement e) => e.TransformToAncestor(desk.Panel!).TransformBounds(new Rect(e.RenderSize));
        var told = All<TextBlock>(desk.Panel!).Single(t => t.Text == deaf);
        var close = All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == "Close");
        Assert.True(Where(told).Bottom <= Where(Box(desk)).Top && Where(told).Right <= Where(close).Left && Where(told).Left >= 40, $"{Where(told)} {Where(Box(desk))} {Where(close)}");
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Null(desk.Panel);
        // Said once: the next box is an ordinary one.
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Null(Notice(desk));
    }, language);

    [Fact]
    public Task A_review_or_an_undo_behind_the_box_is_still_there_after_it() => OnUi(async desk =>
    {
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        desk.Overlay.ShowError("PowerPoint đã đóng.");
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        Assert.Null(Notice(desk));
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Contains("Hoàn tác", desk.Words);
    });

    [Fact]
    public Task An_error_long_after_a_stopped_plan_offers_no_undo() => OnUi(async desk =>
    {
        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        await Ui.Settle();
        desk.Press("Dừng");
        await Ui.Settle();
        Assert.Contains("Hoàn tác", desk.Words);
        desk.Press("Đóng");
        await Ui.Settle();
        Assert.Null(desk.Panel);
        desk.Overlay.ShowError("Mất mạng.");
        await Ui.Settle();
        Assert.Contains("Mất mạng.", desk.Words);
        Assert.DoesNotContain("Hoàn tác", desk.Words);
    });

    // ---- The mockup

    [Fact]
    public Task A_change_of_the_wrong_size_frees_the_note_and_leaves_the_page() => OnUi(async desk =>
    {
        var noted = new List<string>();
        desk.Overlay.Noted += noted.Add;
        var window = await OpenMockup(desk);
        window.View.OnKey(Key.Enter, ModifierKeys.None);
        var note = window.View.Note!;
        note.Box.Text = "Đổi cả trang sang tối";
        Enter(note.Box);
        Assert.True(window.IsWaiting);
        var before = window.Editor.State;
        var small = Samples.Pricing() with { Source = Samples.Pricing().Source with { Width = 400, Height = 250, Png = Samples.Picture(400, 250) } };
        desk.Overlay.UpdateMockup(new(small, "Xong."));
        await Ui.Settle();
        Assert.False(window.IsWaiting);
        Assert.Equal(before, window.Editor.State);
        Assert.Same(note, window.View.Note);
        Assert.Equal("Đổi cả trang sang tối", note.Box.Text);
        Assert.Contains("Fuse sửa chưa đúng khổ của bản chỉnh nên chưa áp dụng. Hãy dặn lại.", Texts(note));
        Assert.Contains("400 x 250", Assert.Single(noted));
        // And it can be put away.
        note.Box.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, Key.Escape) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
        Assert.Null(window.View.Note);
    });

    // ---- Help over a review

    [Fact]
    public Task Help_asked_for_during_a_review_gives_the_review_back() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        var review = desk.Panel;
        desk.Overlay.ShowWelcome([]);
        await Ui.Settle();
        Assert.NotSame(review, desk.Panel);
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Same(review, desk.Panel);
        // What goes wrong meanwhile is not hidden behind the help.
        desk.Overlay.ShowWelcome([]);
        desk.Overlay.ShowError("Mất mạng.");
        await Ui.Settle();
        Assert.Same(review, desk.Panel);
        Assert.Contains("Mất mạng.", desk.Words);
    });

    [Fact]
    public Task News_takes_the_place_of_the_welcome_for_good() => OnUi(async desk =>
    {
        desk.Overlay.ShowWelcome([]);
        desk.Overlay.ShowError("Mất mạng.");
        await Ui.Settle();
        Assert.Contains("Mất mạng.", desk.Words);
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Null(desk.Panel);
    });

    // ---- Another language

    [Fact]
    public Task A_change_of_language_tells_the_setup_the_practice_and_the_plan_again() => OnUi(async desk =>
    {
        Task Speak(UiLanguage language) => desk.Settings.SaveAsync(desk.Settings.Current with { Language = language });
        desk.Overlay.ShowClaudeSetup(new(ClaudeSetupStage.NotInstalled));
        desk.Overlay.ShowTutorial(TutorialStep.Circle);
        await Ui.Settle();
        Assert.Contains("Cài Claude Code", desk.Words);
        await Speak(UiLanguage.English);
        await Ui.Settle();
        Assert.Contains("Install Claude Code", desk.Words);
        Assert.DoesNotContain("Cài", desk.Words);
        var card = desk.Overlay.TutorialCard!;
        Assert.Equal(TutorialStep.Circle, card.Step);
        Assert.Contains("circle", card.StepText, StringComparison.OrdinalIgnoreCase);
        Assert.Contains(All<PaperButton>(card), b => b.Text == "Skip" && AutomationProperties.GetName(b) == "Skip");
        desk.Overlay.ShowTutorial(null);
        desk.Overlay.ShowClaudeSetup(null);

        desk.Overlay.ShowPlanProgress(Samples.Plan, 0);
        await Ui.Settle();
        Assert.Contains("Stop", desk.Words);
        await Speak(UiLanguage.Vietnamese);
        await Ui.Settle();
        Assert.Contains("Dừng", desk.Words);
        // Still the same run: Stop stops it, and one more step goes on in it.
        desk.Overlay.ShowPlanProgress(Samples.Plan, 1);
        await Ui.Settle();
        desk.Press("Dừng");
        Assert.Equal(["cancel"], desk.Log);
    }, UiLanguage.Vietnamese);

    [Fact]
    public Task The_connected_panel_still_closes_itself_after_a_change_of_language() => OnUi(async desk =>
    {
        desk.Overlay.SetupReadyStays = TimeSpan.FromMilliseconds(300);
        desk.Overlay.ShowClaudeSetup(new(ClaudeSetupStage.Ready));
        await Ui.Settle();
        await desk.Settings.SaveAsync(desk.Settings.Current with { Language = UiLanguage.English });
        await Ui.Settle();
        Assert.Contains("Connected to Claude Code.", desk.Words);
        await Task.Delay(500);
        await Ui.Settle();
        Assert.Null(desk.Panel);
    }, UiLanguage.Vietnamese);

    // ---- How the setup's wait ends

    [Theory]
    [InlineData(ClaudeSetupStage.Installing, ClaudeSetupStage.NotSignedIn, CordEnd.Pop)]
    [InlineData(ClaudeSetupStage.SigningIn, ClaudeSetupStage.Ready, CordEnd.Pop)]
    [InlineData(ClaudeSetupStage.SigningIn, ClaudeSetupStage.NotSignedIn, CordEnd.Fizzle)]
    [InlineData(ClaudeSetupStage.Installing, ClaudeSetupStage.Failed, CordEnd.Fizzle)]
    public Task A_wait_that_worked_goes_off_and_one_that_failed_goes_out(ClaudeSetupStage wait, ClaudeSetupStage then, object end) => OnUi(async desk =>
    {
        desk.Stage.MotionEnabled = true;
        desk.Overlay.ShowClaudeSetup(new(wait));
        await Ui.Settle();
        desk.Overlay.ShowClaudeSetup(new(then));
        await Ui.Settle();
        Assert.Equal(end, desk.Overlay.Host.Ending!.End);
    });

    // ---- The practice on small screens

    [Theory]
    [InlineData(1920, 1080, 1)]
    [InlineData(1366, 768, 1.25)]
    [InlineData(1920, 1080, 1.75)]
    [InlineData(1366, 768, 1.5)]
    public Task The_footer_to_circle_is_above_the_taskbar(int width, int height, double scale) => OnUi(async desk =>
    {
        desk.Overlay.ShowTutorial(TutorialStep.Circle);
        await Ui.Settle();
        var surface = desk.Stage.Visible(SurfaceLayer.Board)!;
        var work = desk.Stage.Monitors[0].Work;
        Assert.True(work.Y + work.Height < height, "The screen of this test has no taskbar.");
        Assert.True(surface.Bounds.Y >= work.Y && surface.Bounds.Y + surface.Bounds.Height <= work.Y + work.Height, $"{surface.Bounds} is not in {work}.");
        var card = desk.Overlay.TutorialCard!;
        var footer = card.Poster.TransformToAncestor(card).TransformBounds(SamplePoster.Footer);
        Assert.True(footer.Bottom * scale < surface.Bounds.Height, $"The footer ends at {footer.Bottom * scale} of {surface.Bounds.Height}.");
        // The way out is not under the island.
        var (island, skip) = (desk.Overlay.Layer.TiaBody, All<PaperButton>(card).Single(b => AutomationProperties.GetAutomationId(b) == "TutorialSkip"));
        var button = skip.TransformToAncestor(card).TransformBounds(new Rect(skip.RenderSize));
        Assert.False(Placement.Overlap(island, new(surface.Bounds.X + (int)(button.X * scale), surface.Bounds.Y + (int)(button.Y * scale), (int)(button.Width * scale), (int)(button.Height * scale))), $"Skip at {button} is under the island at {island}.");
        // Still large enough to circle.
        Assert.True(footer.Width > 150, footer.ToString());
    }, null, OffscreenStage.Screen(width, height, scale));

    [Fact]
    public Task The_practice_opens_on_the_main_screen_and_follows_a_change_of_it() => OnUi(async desk =>
    {
        // Windows lists the second screen first, and gives no cursor, as on the lock screen.
        desk.Stage.Cursor = null;
        desk.Overlay.ShowTutorial(TutorialStep.HoldKeys);
        await Ui.Settle();
        Assert.True(desk.Stage.Visible(SurfaceLayer.Board)!.Bounds.X >= 0);
        desk.Stage.ChangeDisplay(OffscreenStage.Screen(1366, 768, 1.25));
        await Ui.Settle();
        var (bounds, work) = (desk.Stage.Visible(SurfaceLayer.Board)!.Bounds, desk.Stage.Monitors[0].Work);
        Assert.True(bounds.Y >= work.Y && bounds.Y + bounds.Height <= work.Y + work.Height && bounds.X + bounds.Width <= work.X + work.Width, $"{bounds} is not in {work}.");
    }, null, OffscreenStage.Screen(1920, 1080, 1, -1920), OffscreenStage.Screen());

    // ---- Small things in panels

    [Fact]
    public Task A_long_guide_step_takes_a_second_line_and_a_short_one_stays_on_one() => OnUi(async desk =>
    {
        async Task<TextBlock> Step(string words)
        {
            desk.Overlay.BeginReply();
            _ = desk.Overlay.PointAtAsync(new(900, 500, 80, 30), "");
            desk.Overlay.AppendReply(words);
            await Ui.Settle();
            return All<TextBlock>(desk.Panel!).Single(t => new System.Windows.Documents.TextRange(t.ContentStart, t.ContentEnd).Text == words);
        }
        Assert.InRange((await Step("Mở thẻ Thiết kế.")).ActualHeight, 10, 25);
        var line = await Step("Mở thẻ Thiết kế ở hàng trên cùng, rồi bấm vào mũi tên nhỏ bên cạnh ô chọn cỡ trang chiếu.");
        Assert.InRange(line.ActualHeight, 30, 90);
        Assert.Equal(TextWrapping.Wrap, line.TextWrapping);
        // Nothing sticks out of its place, where it would be cut.
        Assert.Null(LayoutInformation.GetLayoutClip(line));
    });

    [Fact]
    public Task A_swatch_copied_twice_says_so_each_time_and_only_that_swatch() => OnUi(async desk =>
    {
        // The same colour in two palettes.
        var palette = new Palette("Một", [new("#1F3A5F", "Nền"), new("#F2C94C", "Nút")], "Vì sao");
        desk.Overlay.ShowReview(new([], [palette, palette with { Name = "Hai" }], []), Samples.Region);
        await Ui.Settle();
        desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
        var same = All<PaperButton>(desk.Panel!).Where(b => b.Text == "#1F3A5F").ToArray();
        Assert.Equal(2, same.Length);
        void Click() => same[1].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        Click();
        Assert.Equal(["#1F3A5F", "Đã chép"], same.Select(b => b.Text));
        await Task.Delay(800);
        Click();
        await Task.Delay(900);
        await Ui.Settle();
        // 1.7 s after the first, 0.9 s after the second.
        Assert.Equal("Đã chép", same[1].Text);
        await Task.Delay(800);
        await Ui.Settle();
        Assert.Equal("#1F3A5F", same[1].Text);
    });

    [Fact]
    public Task A_paste_that_works_takes_back_what_was_said_of_the_one_that_failed() => OnUi(async desk =>
    {
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        // A file where the folder should be.
        Directory.CreateDirectory(Path.GetDirectoryName(desk.PasteFolder)!);
        File.WriteAllText(desk.PasteFolder, "");
        desk.Clip = new(PanelFactory.ReadImage(Samples.Picture()), []);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        Assert.Contains(Texts(desk.Panel!), t => t.StartsWith("Không lưu được ảnh dán", StringComparison.Ordinal));
        File.Delete(desk.PasteFolder);
        ApplicationCommands.Paste.Execute(null, Box(desk));
        Assert.DoesNotContain(Texts(desk.Panel!), t => t.StartsWith("Không lưu được ảnh dán", StringComparison.Ordinal));
        Assert.Single(All<Image>(desk.Panel!));
    });

    [Fact]
    public Task A_check_that_acts_can_be_pressed_by_a_screen_reader_and_one_that_informs_cannot() => OnUi(async desk =>
    {
        desk.Overlay.ShowDiagnostics(SomeChecks);
        await Ui.Settle();
        var lines = All<DiagnosticLine>(desk.Panel!).ToArray();
        var peer = UIElementAutomationPeer.CreatePeerForElement(lines[1]);
        Assert.Equal(AutomationControlType.Button, peer.GetAutomationControlType());
        Assert.Equal("Claude Code chưa đăng nhập", peer.GetName());
        ((IInvokeProvider)peer.GetPattern(PatternInterface.Invoke)).Invoke();
        await Ui.Settle();
        Assert.Equal(["diagnostic openClaude"], desk.Log);
        Assert.Null(UIElementAutomationPeer.CreatePeerForElement(lines[0]));
        // Its words are still read.
        var panel = UIElementAutomationPeer.CreatePeerForElement(desk.Panel!) ?? new FrameworkElementAutomationPeer(desk.Panel!);
        Assert.Contains("Fuse 0.3.0", Names(panel));

        static IEnumerable<string> Names(AutomationPeer from) => (from.GetChildren() ?? []).SelectMany(c => Names(c).Prepend(c.GetName()));
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public Task Choosing_a_command_makes_one_sound(bool byClick) => OnUi(async desk =>
    {
        desk.Overlay.SetCommands(SomeCommands);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        desk.Sound.Played.Clear();
        if (byClick)
        {
            var button = All<PaperButton>(desk.Panel!).Single(b => AutomationProperties.GetAutomationId(b) == "CommandReview");
            button.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.PreviewMouseDownEvent });
            button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        }
        else Type(desk, "", Key.Enter);
        await Ui.Settle();
        Assert.Equal(["command review"], desk.Log);
        Assert.Single(desk.Sound.Ids, SoundId.MenuKey);
    });
}

using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Mockups;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>The editor alone: every point here is an image pixel of the 800 x 500 sample.</summary>
public class MockupEditorTests
{
    private static MockupEditor Editor(double unit = 1) => new(Samples.Pricing()) { Unit = unit };
    private static PixelRect Bounds(MockupEditor editor, string id) => editor.Find(id)!.Bounds;

    private static void DragFrom(MockupEditor editor, PixelPoint from, int dx, int dy)
    {
        editor.Press(from);
        editor.Drag(new(from.X + dx / 2, from.Y + dy / 2));
        editor.Drag(new(from.X + dx, from.Y + dy));
        editor.Release();
    }

    private static void Loop(MockupEditor editor, params PixelPoint[] points) => LoopFrom(editor, false, points);

    private static void LoopFrom(MockupEditor editor, bool asked, params PixelPoint[] points)
    {
        editor.Press(points[0], asked);
        foreach (var p in points.Skip(1)) editor.Drag(p);
        editor.Release();
    }

    [Fact]
    public void A_drag_moves_by_the_image_pixels_it_covers_and_undo_puts_it_back()
    {
        var editor = Editor();
        DragFrom(editor, new(144, 354), 30, 10);
        Assert.Equal(new PixelRect(94, 340, 160, 48), Bounds(editor, "button"));
        Assert.Equal("button", editor.Selected);
        editor.Undo();
        Assert.Equal(new PixelRect(64, 330, 160, 48), Bounds(editor, "button"));
        editor.Redo();
        Assert.Equal(new PixelRect(94, 340, 160, 48), Bounds(editor, "button"));
    }

    [Fact]
    public void What_was_selected_beside_something_gone_does_not_come_back()
    {
        var editor = Editor();
        editor.Select("button");
        editor.Remove();
        editor.Undo();
        editor.Select("button");
        editor.Toggle("title");
        editor.Redo();
        Assert.Empty(editor.Selection);
        editor.Toggle("photo");
        Assert.Equal(["photo"], editor.Selection);
    }

    [Fact]
    public void A_short_wobble_is_a_click_not_a_move()
    {
        var editor = Editor();
        DragFrom(editor, new(144, 354), 1, 1);
        Assert.Equal(new PixelRect(64, 330, 160, 48), Bounds(editor, "button"));
        Assert.False(editor.CanUndo);
    }

    [Fact]
    public void An_edge_near_another_elements_edge_snaps_to_it_and_shows_the_line()
    {
        var editor = Editor();
        editor.Press(new(144, 354));
        editor.Drag(new(144 - 22, 354));
        Assert.Equal(40, Bounds(editor, "button").X);
        Assert.Contains(new Guide(true, 40), editor.Guides);
        editor.Release();
        Assert.Empty(editor.Guides);
        Assert.Equal(new PixelRect(40, 330, 160, 48), Bounds(editor, "button"));
    }

    [Fact]
    public void Handles_resize_in_image_pixels_whatever_the_zoom_and_never_below_the_smallest()
    {
        // Zoomed out to half: a unit on screen is two image pixels, so the handle is easier to reach.
        var editor = Editor(unit: 2);
        editor.Select("button");
        Assert.Equal(Edges.Right | Edges.Bottom, editor.HandleAt(new(224 + 9, 378 - 9)));
        DragFrom(editor, new(224, 378), 40, 12);
        Assert.Equal(new PixelRect(64, 330, 200, 60), Bounds(editor, "button"));
        DragFrom(editor, new(64, 360), 400, 0);
        Assert.Equal(new PixelRect(264 - MockupEditor.Smallest, 330, MockupEditor.Smallest, 60), Bounds(editor, "button"));
        editor.Undo();
        editor.Undo();
        Assert.Equal(new PixelRect(64, 330, 160, 48), Bounds(editor, "button"));
    }

    [Fact]
    public void A_word_wider_than_its_box_is_made_smaller_and_never_split() => Ui.Run(() =>
    {
        var title = new MockupElement("title", MockupKind.Title, new(0, 0, 120, 120), "Adventure", FontSize: 44);
        double Line(double size) => MockupArt.Text(title, "A", 10000, size, Colors.Black).Height;
        // Shrunk until the word fits, on one line.
        var fitted = MockupArt.Text(title, "Adventure", 160, 44, Colors.Black);
        Assert.True(fitted.Height < Line(44), $"{fitted.Height}");
        Assert.True(fitted.Height < Line(44) * MockupArt.SmallestShare * 1.6);
        Assert.True(fitted.WidthIncludingTrailingWhitespace <= 160);
        // Too narrow even at the smallest: one line that runs over the box.
        var over = MockupArt.Text(title, "Adventure", 40, 44, Colors.Black);
        Assert.True(over.Height < Line(44) * MockupArt.SmallestShare * 1.6, $"{over.Height}");
        Assert.True(over.MaxTextWidth > 40);
        // Words that fit wrap between words at the size asked for.
        var lines = MockupArt.Text(title, "Great Wall of China", 120, 20, Colors.Black);
        Assert.True(lines.Height > Line(20) * 1.5);
        Assert.Equal(120, lines.MaxTextWidth);
    });

    [Fact]
    public void Only_the_users_own_changes_are_counted_each_once()
    {
        var editor = Editor();
        // A click without moving changes nothing.
        DragFrom(editor, new(100, 350), 1, 0);
        Assert.Equal(0, editor.Moves);
        DragFrom(editor, new(100, 350), 30, 0);
        Assert.Equal(1, editor.Moves);
        // A held arrow key is one move; another element starts another.
        editor.Select("button");
        for (var i = 0; i < 5; i++) editor.Nudge(1, 0);
        Assert.Equal(2, editor.Moves);
        editor.Select("title");
        editor.Nudge(0, 1);
        Assert.Equal(3, editor.Moves);
        editor.Select("button");
        DragFrom(editor, new(64 + 30 + 5 + 160, 378), 20, 10);
        Assert.Equal(1, editor.Resizes);
        editor.Retype("title", "Giá");
        editor.Retype("title", "Giá");
        editor.SetMotion("card", MockupMotion.Pop);
        editor.SetMotion("card", MockupMotion.Pop);
        Assert.Equal((1, 1), (editor.Retypes, editor.MotionsSet));
        // Undo, redo and Fuse's own change are not the user's.
        editor.Undo();
        editor.Redo();
        editor.Replace(Samples.Pricing());
        Assert.Equal((3, 1, 1, 1), (editor.Moves, editor.Resizes, editor.Retypes, editor.MotionsSet));
    }

    [Fact]
    public void The_background_lets_a_loop_start_and_a_click_on_it_only_puts_the_selection_down()
    {
        var editor = Editor();
        editor.Select("title");
        var circled = 0;
        editor.Circled += () => circled++;
        DragFrom(editor, new(600, 460), 2, 1);
        Assert.Null(editor.Selected);
        Assert.Null(editor.Loop);
        Assert.Equal(0, circled);
        Assert.Equal(Bounds(Editor(), "bg"), Bounds(editor, "bg"));
    }

    [Fact]
    public void A_loop_names_what_is_inside_or_touched_and_never_crops()
    {
        var editor = Editor();
        var circled = 0;
        editor.Circled += () => circled++;
        Loop(editor, new(30, 20), new(460, 20), new(460, 120), new(30, 120), new(32, 24));
        Assert.Equal(1, circled);
        Assert.Equal(new PixelRect(30, 20, 430, 100), editor.Focus);
        // Corners inside: the line and the title, the top of the card and of the photo. The page itself holds the loop.
        Assert.Equal(["line", "title", "card", "photo"], editor.FocusIds());
        // Drawing a loop changes nothing on the page.
        Assert.False(editor.CanUndo);
    }

    [Fact]
    public void A_tight_loop_names_only_what_it_goes_round_and_can_start_on_an_element()
    {
        var editor = Editor();
        // It starts on the card, so it is asked for with the right button or Alt; a plain press there would move the card.
        LoopFrom(editor, true, new(60, 325), new(230, 325), new(230, 382), new(60, 382));
        Assert.Equal(["button"], editor.FocusIds());
        Assert.Equal(Bounds(Editor(), "card"), Bounds(editor, "card"));
        editor.ForgetLoop();
        Assert.Empty(editor.FocusIds());
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void The_circle_of_a_note_closed_or_answered_while_the_next_is_drawn_does_not_come_back(bool isAnswered)
    {
        var editor = Editor();
        Loop(editor, new(30, 20), new(460, 20), new(460, 120), new(30, 120), new(32, 24));
        Assert.NotNull(editor.Focus);
        editor.Press(new(30, 420));
        editor.Drag(new(60, 440));
        editor.ForgetLoop();
        if (isAnswered) editor.Replace(Samples.Pricing());
        editor.Drag(new(90, 450));
        editor.Release();
        Assert.Null(editor.Loop);
        Assert.Null(editor.Focus);
    }

    [Fact]
    public void Words_and_motion_are_changes_that_undo_one_at_a_time()
    {
        var editor = Editor();
        editor.Retype("button", "Đăng ký");
        editor.SetMotion("button", MockupMotion.Pop);
        Assert.Equal(("Đăng ký", MockupMotion.Pop), (editor.Find("button")!.Text, editor.Find("button")!.Motion));
        editor.Undo();
        Assert.Equal(("Đăng ký", MockupMotion.None), (editor.Find("button")!.Text, editor.Find("button")!.Motion));
        editor.Undo();
        Assert.Equal("Mua ngay", editor.Find("button")!.Text);
        Assert.False(editor.CanUndo);
    }

    [Fact]
    public void Holding_an_arrow_is_one_step()
    {
        var editor = Editor();
        editor.Select("title");
        for (var i = 0; i < 5; i++) editor.Nudge(1, 0);
        Assert.Equal(45, Bounds(editor, "title").X);
        editor.Undo();
        Assert.Equal(40, Bounds(editor, "title").X);
        Assert.False(editor.CanUndo);
    }

    [Fact]
    public void Fuses_change_is_one_step_and_a_moved_photo_still_shows_itself()
    {
        var editor = Editor();
        DragFrom(editor, new(144, 354), 30, 10);
        var fuses = editor.State with { Elements = [.. editor.State.Elements.Select(e => e.Id == "photo" ? e with { Bounds = e.Bounds with { X = 300 } } : e)] };
        editor.Replace(fuses);
        Assert.Equal(300, Bounds(editor, "photo").X);
        Assert.Equal(new PixelRect(420, 110, 340, 300), editor.Homes["photo"]);
        editor.Undo();
        Assert.Equal(new PixelRect(94, 340, 160, 48), Bounds(editor, "button"));
        Assert.Equal(420, Bounds(editor, "photo").X);
        editor.Redo();
        Assert.Equal(300, Bounds(editor, "photo").X);
    }

    [Fact]
    public void Colours_that_are_not_colours_are_refused_with_the_element_named()
    {
        var broken = Samples.Pricing() with { Elements = [.. Samples.Pricing().Elements.Select(e => e.Id == "button" ? e with { FillHex = "orange" } : e)] };
        var error = Assert.Throws<ArgumentException>(() => MockupArt.Check(broken));
        Assert.Contains("button", error.Message);
        Assert.Contains("orange", error.Message);
    }
}

public partial class OverlayTests
{
    private static MockupWindow Editor(Desk desk) => desk.Overlay.Mockup!;

    private static async Task<MockupWindow> OpenMockup(Desk desk, Mockup? mockup = null)
    {
        desk.Overlay.ShowMockup(mockup ?? Samples.Pricing());
        await Ui.Settle();
        return Editor(desk);
    }

    private static void Enter(UIElement on) => on.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, new NoSource(), 0, System.Windows.Input.Key.Enter) { RoutedEvent = Keyboard.PreviewKeyDownEvent });

    private static Color PixelAt(BitmapSource picture, int x, int y)
    {
        var pixel = new byte[4];
        new FormatConvertedBitmap(picture, PixelFormats.Bgra32, null, 0).CopyPixels(new Int32Rect(x, y, 1, 1), pixel, 4, 0);
        return Color.FromArgb(pixel[3], pixel[2], pixel[1], pixel[0]);
    }

    [Fact]
    public Task The_mockup_opens_in_its_own_window_fitted_to_the_screen_with_two_buttons() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        Assert.NotNull(desk.Stage.Visible(SurfaceLayer.Board));
        var view = window.View;
        // 1920 x 1200 leaves room for the 800 x 500 page at its own size, and no more than twice it.
        var scale = view.ToUnits.M11;
        Assert.InRange(scale, 1, 2);
        var page = Rect.Transform(new Rect(0, 0, 800, 500), view.ToUnits);
        Assert.True(page.Left >= 0 && page.Right <= view.Width && page.Bottom <= view.Height, $"The page is at {page} on a view of {view.Width} x {view.Height}.");
        Assert.Equal(new PixelPoint(144, 354), view.ToImage(view.ToUnits.Transform(new Point(144.5, 354.5))));
        var shown = All<PaperButton>(view).Where(b => b.Visibility == Visibility.Visible && ((FrameworkElement)VisualTreeHelper.GetParent(b)).Visibility == Visibility.Visible).Select(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b)).ToArray();
        Assert.Equal(["CopyForAi", "Close"], shown);
        // Selecting shows the motion under it.
        window.Editor.Select("button");
        Assert.Contains("Motion", All<PaperButton>(view).Where(b => b.Visibility == Visibility.Visible).Select(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b)));
        All<PaperButton>(view).Single(b => b.Text == "Close" || System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Close").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Null(desk.Overlay.Mockup);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
    });

    [Fact]
    public Task The_motion_chip_steps_through_the_presets_and_plays_each() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        window.Editor.Select("button");
        var chip = All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Motion");
        Assert.Equal("Still", chip.Text);
        chip.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(MockupMotion.Fade, window.Editor.Find("button")!.Motion);
        Assert.Equal("Fade in", chip.Text);
        Assert.True(window.View.IsPlaying);
        // Halfway through a fade the button is half there; at the end it is whole.
        var e = window.Editor.Find("button")!;
        Assert.InRange(MockupArt.Motion(e, MockupArt.MotionLength / 2).Opacity, .5, .95);
        Assert.Equal(1, MockupArt.Motion(e, MockupArt.MotionLength).Opacity);
        Assert.Equal(1, MockupArt.Motion(e with { Motion = MockupMotion.None }, TimeSpan.Zero).Opacity);
        window.Editor.Undo();
        Assert.Equal(MockupMotion.None, window.Editor.Find("button")!.Motion);
    });

    [Fact]
    public Task The_picture_is_the_page_at_its_source_size_with_the_photo_from_the_capture() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        // Moved away from where it was captured, the photo still shows what it showed.
        window.Editor.Select("photo");
        window.Editor.Nudge(-100, 0);
        All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        var picture = desk.CopiedPicture!;
        Assert.Equal((800, 500), (picture.PixelWidth, picture.PixelHeight));
        Assert.Equal(Color.FromRgb(0xFF, 0x5C, 0x00), PixelAt(picture, 80, 340));
        var source = PanelFactory.ReadImage(Samples.Pricing().Source.Png);
        Color expected = PixelAt(source, 600, 250), drawn = PixelAt(picture, 500, 250);
        Assert.True(Math.Abs(expected.R - drawn.R) + Math.Abs(expected.G - drawn.G) + Math.Abs(expected.B - drawn.B) <= 6, $"Expected {expected} from the capture, drew {drawn}.");
        Assert.Equal("Picture and brief copied. Paste them into your AI.", window.View.Told);
    });

    [Fact]
    public Task A_loop_opens_the_note_and_Enter_sends_what_Fuse_needs() => OnUi(async desk =>
    {
        desk.Stage.MotionEnabled = true;
        var window = await OpenMockup(desk);
        window.Editor.Select("button");
        window.Editor.Nudge(10, 0);
        window.Editor.Press(new(60, 325), loop: true);
        foreach (var p in new PixelPoint[] { new(240, 325), new(240, 382), new(60, 382) }) window.Editor.Drag(p);
        window.Editor.Release();
        var note = window.View.Note!;
        Assert.NotNull(note);
        Assert.Equal("", note.Box.Text);
        Assert.Contains("Tell Fuse…", Texts(note));
        // A picture to take ideas from, pasted; a file that is not a picture is left out, and said so.
        desk.Clip = new(PanelFactory.ReadImage(Samples.Picture(64, 48)), []);
        ApplicationCommands.Paste.Execute(null, note.Box);
        var notes = Path.Combine(desk.PasteFolder, "notes.txt");
        Directory.CreateDirectory(desk.PasteFolder);
        File.WriteAllText(notes, "notes");
        desk.Clip = new(null, [notes]);
        ApplicationCommands.Paste.Execute(null, note.Box);
        Assert.Contains(Texts(note), t => t.StartsWith("notes.txt is not a picture", StringComparison.Ordinal));
        Assert.Single(note.References);
        Assert.Single(All<Image>(note));
        note.Box.Text = "Nút này to hơn, giống ảnh mẫu";
        Enter(note.Box);
        var revision = Assert.Single(desk.Revisions);
        Assert.Equal("Nút này to hơn, giống ảnh mẫu", revision.Note);
        Assert.Equal(new PixelRect(60, 325, 180, 57), revision.Focus);
        Assert.Equal(["button"], revision.FocusIds);
        Assert.Equal(note.References, revision.References);
        Assert.Equal(74, revision.Current.Elements.Single(e => e.Id == "button").Bounds.X);
        var sent = PanelFactory.ReadImage(revision.CurrentPng);
        Assert.Equal((800, 500), (sent.PixelWidth, sent.PixelHeight));
        // Waiting: the cord burns, and a second Enter sends nothing.
        Assert.True(window.IsWaiting);
        Assert.NotNull(note.Cord);
        Enter(note.Box);
        Assert.Single(desk.Revisions);

        var fuses = revision.Current with { Elements = [.. revision.Current.Elements.Select(e => e.Id == "button" ? e with { Bounds = e.Bounds with { Width = 240, Height = 60 } } : e)] };
        desk.Overlay.UpdateMockup(new(fuses, "Nút to hơn và cùng màu cam với thương hiệu."));
        await Ui.Settle();
        Assert.NotNull(window.View.Ending);
        Assert.Null(window.View.Note);
        Assert.Null(window.Editor.Loop);
        Assert.Equal("Nút to hơn và cùng màu cam với thương hiệu.", window.View.Told);
        Assert.Equal(240, window.Editor.Find("button")!.Bounds.Width);
        // Undo gives back what the user had before Fuse changed it.
        window.Editor.Undo();
        Assert.Equal(new PixelRect(74, 330, 160, 48), window.Editor.Find("button")!.Bounds);
    });

    [Fact]
    public Task A_circle_drawn_while_Fuse_works_leaves_the_note_it_will_answer() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        LoopIn(window.Editor, new(60, 325), new(240, 325), new(240, 382), new(60, 382));
        var note = window.View.Note!;
        note.Box.Text = "Bigger";
        // Not sent yet, its words go along to the next circle.
        LoopIn(window.Editor, new(300, 100), new(420, 100), new(420, 200), new(300, 200));
        Assert.Same(note, window.View.Note);
        Enter(note.Box);
        Assert.Equal(new PixelRect(300, 100, 120, 100), Assert.Single(desk.Revisions).Focus);
        LoopIn(window.Editor, new(60, 325), new(240, 325), new(240, 382), new(60, 382));
        Assert.Same(note, window.View.Note);
        Assert.True(window.IsWaiting);
        Assert.Equal(new PixelRect(300, 100, 120, 100), window.Editor.Focus);
    });

    private static void LoopIn(MockupEditor editor, params PixelPoint[] points)
    {
        editor.Press(points[0], loop: true);
        foreach (var p in points.Skip(1)) editor.Drag(p);
        editor.Release();
    }

    [Fact]
    public Task A_failed_revision_keeps_the_words_and_says_why() => OnUi(async desk =>
    {
        desk.Stage.MotionEnabled = true;
        var window = await OpenMockup(desk);
        window.View.OnKey(System.Windows.Input.Key.Enter, ModifierKeys.None);
        var note = window.View.Note!;
        note.Box.Text = "Đổi cả trang sang tối";
        Enter(note.Box);
        var revision = Assert.Single(desk.Revisions);
        // Enter on the page: a note about the whole page.
        Assert.Null(revision.Focus);
        Assert.Empty(revision.FocusIds);
        desk.Overlay.ShowMockupProblem("Fuse hết thời gian chờ. Gửi lại sau một phút.");
        await Ui.Settle();
        Assert.Equal(CordEnd.Fizzle, window.View.Ending!.End);
        Assert.False(window.IsWaiting);
        Assert.Same(note, window.View.Note);
        Assert.Equal("Đổi cả trang sang tối", note.Box.Text);
        Assert.Contains("Fuse hết thời gian chờ. Gửi lại sau một phút.", Texts(note));
        Enter(note.Box);
        Assert.Equal(2, desk.Revisions.Count);
    });

    [Fact]
    public Task Shift_Enter_in_the_note_is_a_new_line_not_a_send() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        window.View.OnKey(System.Windows.Input.Key.Enter, ModifierKeys.None);
        var note = window.View.Note!;
        note.Box.Text = "Dòng một";
        using (Ui.Hold(ModifierKeys.Shift)) Enter(note.Box);
        Assert.Empty(desk.Revisions);
        Enter(note.Box);
        Assert.Single(desk.Revisions);
    });

    // ---- From a review

    [Fact]
    public Task A_review_offers_the_rebuild_beside_Fix_only_when_Fuse_can_rebuild() => OnUi(async desk =>
    {
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        Assert.DoesNotContain("Rebuild", Ids(desk.Panel!));

        using var other = new Desk();
        other.Overlay.SetCommands([.. SomeCommands, new("rebuild", "Dựng lại", ["dựng lại", "rebuild"])]);
        await Ui.Settle();
        other.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        // Two actions at most: Fix, and the rebuild beside it.
        Assert.Equal(["Fix", "Rebuild"], Ids(other.Panel!).Where(id => id is "Fix" or "Rebuild" or "UseLayout"));
        var rebuild = All<PaperButton>(other.Panel!).Single(b => b.Text == "Adjust in a rebuild" && IsShown(b));
        Click(rebuild);
        await Ui.Settle();
        Assert.Equal(["rebuild"], other.Log);
        Assert.Null(other.Panel);
    });

    private static string[] Ids(DependencyObject root) => [.. All<PaperButton>(root).Where(IsShown).Select(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b))];

    [Fact]
    public Task Two_pins_on_one_button_are_both_reachable_by_mouse() => OnUi(async desk =>
    {
        var flaw = Samples.PricingFlaws[0];
        desk.Overlay.ShowMockup(Samples.Pricing(), [flaw, flaw with { Title = "Move" }]);
        await Ui.Settle();
        var view = Editor(desk).View;
        foreach (var pin in view.Pins)
        {
            var center = new Point(Canvas.GetLeft(pin) + FlawPin.Size / 2, Canvas.GetTop(pin) + FlawPin.Size / 2);
            // Offscreen WPF has no input source. Hit-test the button rectangles in canvas stacking order.
            var hit = view.Children.OfType<FlawPin>().Last(p =>
                new Rect(Canvas.GetLeft(p), Canvas.GetTop(p), FlawPin.Size, FlawPin.Size).Contains(center));
            Assert.Same(pin, hit);
            Click(hit);
            Assert.Same(pin, view.PinNote.Pin);
            view.PinNote.Done.IsChecked = true;
            Assert.True(view.OnKey(System.Windows.Input.Key.Escape, ModifierKeys.None));
            await Ui.Settle();
        }
        Assert.All(view.Pins, pin => Assert.True(pin.IsDone));
    });

    [Fact]
    public Task A_reviews_flaws_are_pinned_where_they_were_found_and_say_what_to_do() => OnUi(async desk =>
    {
        desk.Overlay.ShowMockup(Samples.Pricing(), Samples.PricingFlaws);
        await Ui.Settle();
        var view = Editor(desk).View;
        var pins = view.Pins;
        Assert.Equal([1, 2, 3], pins.Select(p => p.Number));
        // Centred on the top left corner of its flaw.
        var corner = view.ToUnits.Transform(new Point(64, 330));
        Assert.Equal(corner.X - FlawPin.Size / 2, Canvas.GetLeft(pins[0]), 3);
        Assert.Equal(corner.Y - FlawPin.Size / 2, Canvas.GetTop(pins[0]), 3);

        // Pointing at a pin opens its note; leaving closes it.
        pins[0].RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = Mouse.MouseEnterEvent });
        Assert.Equal(["1. Nút mua quá nhỏ", "Tăng nút lên cao 56 px và rộng hơn chữ", "Khó bấm trên màn cảm ứng."], view.PinNote.Lines);
        pins[0].RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = Mouse.MouseLeaveEvent });
        Assert.Null(view.PinNote.Pin);

        // A click keeps it open; ticking it marks the pin done.
        Click(pins[1]);
        pins[1].RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = Mouse.MouseLeaveEvent });
        Assert.Same(pins[1], view.PinNote.Pin);
        Assert.Equal(["2. Tiêu đề sát đường kẻ", "Chừa 24 px dưới tiêu đề"], view.PinNote.Lines);
        view.PinNote.Done.IsChecked = true;
        Assert.True(pins[1].IsDone);
        Assert.False(pins[0].IsDone);
        Assert.True(view.OnKey(System.Windows.Input.Key.Escape, ModifierKeys.None));
        Assert.Null(view.PinNote.Pin);
        // Opened again, it remembers.
        Click(pins[1]);
        Assert.True(view.PinNote.Done.IsChecked);
        Click(pins[1]);
        Assert.Null(view.PinNote.Pin);
    });

    [Fact]
    public Task Closing_the_editor_says_once_how_it_was_used_as_counts_only() => OnUi(async desk =>
    {
        var sessions = new List<MockupSession>();
        desk.Overlay.MockupClosed += sessions.Add;
        desk.Overlay.ShowMockup(Samples.Pricing(), Samples.PricingFlaws);
        await Ui.Settle();
        var window = Editor(desk);
        window.Editor.Select("button");
        window.Editor.Nudge(4, 0);
        window.Editor.Retype("title", "Giá các gói");
        window.Editor.SetMotion("card", MockupMotion.Fade);
        Click(window.View.Pins[1]);
        window.View.PinNote.Done.IsChecked = true;
        var copy = All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi");
        Click(copy);
        Click(copy);
        window.View.OnKey(System.Windows.Input.Key.Escape, ModifierKeys.None);
        window.View.OnKey(System.Windows.Input.Key.Enter, ModifierKeys.None);
        window.View.Note!.Box.Text = "Tối hơn";
        Enter(window.View.Note.Box);
        Assert.Single(desk.Revisions);
        // Fuse's answer is not the user's work.
        desk.Overlay.UpdateMockup(new(desk.Revisions[0].Current with { BackgroundHex = "#101010" }, "Đã tối hơn."));
        await Ui.Settle();
        Assert.Empty(sessions);

        Click(All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Close"));
        var session = Assert.Single(sessions);
        Assert.Equal(new MockupSession(1, 0, 1, 1, 1, 1, 2, session.Open), session);
        Assert.InRange(session.Open, TimeSpan.Zero, TimeSpan.FromMinutes(5));

        // Replaced by a new rebuild, or put away with Fuse: each editor still says so once.
        desk.Overlay.ShowMockup(Samples.Pricing());
        await Ui.Settle();
        desk.Overlay.ShowMockup(Samples.Pricing());
        await Ui.Settle();
        Assert.Equal(2, sessions.Count);
        desk.Overlay.Dispose();
        Assert.Equal(3, sessions.Count);
        Assert.Equal(new MockupSession(0, 0, 0, 0, 0, 0, 0, sessions[2].Open), sessions[2]);
    });

    [Fact]
    public Task Whoever_opens_the_editor_hears_when_it_is_there_or_was_called_off_in_time() => OnUi(async desk =>
    {
        var closed = 0;
        desk.Overlay.MockupClosed += _ => closed++;
        using var stop = new CancellationTokenSource();
        // This thread is busy with the test, so the editor cannot be open yet.
        var opening = desk.Overlay.ShowMockupAsync(Samples.Pricing(), [], null, stop.Token);
        Assert.False(opening.IsCompleted);
        stop.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => opening);
        await Ui.Settle();
        Assert.False(desk.Overlay.IsEditing);

        Assert.True(await desk.Overlay.ShowMockupAsync(Samples.Pricing(), Samples.PricingFlaws, "2 of 3"));
        Assert.True(desk.Stage.Visible(SurfaceLayer.Board)!.IsActive);
        Assert.Equal("2 of 3", Editor(desk).View.Told);
        Assert.Equal(Samples.PricingFlaws.Length, Editor(desk).View.Pins.Count);
        Assert.Equal(0, closed);
    });

    [Fact]
    public Task Pins_are_never_in_the_copied_picture() => OnUi(async desk =>
    {
        desk.Overlay.ShowMockup(Samples.Pricing(), Samples.PricingFlaws);
        await Ui.Settle();
        var view = Editor(desk).View;
        Click(view.Pins[0]);
        Click(All<PaperButton>(view).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi"));
        var withPins = Ui.Pixels(desk.CopiedPicture!);

        using var plain = new Desk();
        plain.Overlay.ShowMockup(Samples.Pricing());
        await Ui.Settle();
        Click(All<PaperButton>(Editor(plain).View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi"));
        Assert.Equal(Ui.Pixels(plain.CopiedPicture!), withPins);
    });

    private static void Click(UIElement on) => on.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));

    [Fact]
    public Task Double_click_words_retype_them_in_place() => OnUi(async desk =>
    {
        var window = await OpenMockup(desk);
        window.View.StartRetyping(window.Editor.Find("title")!);
        var box = window.View.Retyping!;
        Assert.Equal("Bảng giá", box.Text);
        box.Text = "Giá cho nhóm";
        Enter(box);
        Assert.Null(window.View.Retyping);
        Assert.Equal("Giá cho nhóm", window.Editor.Find("title")!.Text);
        Assert.True(window.View.OnKey(System.Windows.Input.Key.Z, ModifierKeys.Control));
        Assert.Equal("Bảng giá", window.Editor.Find("title")!.Text);
        Assert.True(window.View.OnKey(System.Windows.Input.Key.Y, ModifierKeys.Control));
        Assert.Equal("Giá cho nhóm", window.Editor.Find("title")!.Text);
    });

    [Theory, InlineData(false), InlineData(true)]
    public Task An_answer_queued_behind_a_new_page_stays_with_the_old_editor(bool failed) => OnUi(async desk =>
    {
        var first = await OpenMockup(desk);
        // The old editor is still open when the answer is posted, but it closes before delivery.
        desk.Overlay.ShowMockup(Samples.Pricing(), [], "New page");
        if (failed) desk.Overlay.ShowMockupProblem("Old problem");
        else desk.Overlay.UpdateMockup(new(Samples.Pricing() with { BackgroundHex = "#101010" }, "Old answer"));
        Assert.Same(first, desk.Overlay.Mockup);
        await Ui.Settle();
        var next = Editor(desk);
        Assert.NotSame(first, next);
        Assert.Equal("New page", next.View.Told);
        Assert.Equal(Samples.Pricing().BackgroundHex, next.Editor.State.BackgroundHex);
        desk.Overlay.UpdateMockup(new(Samples.Pricing(), "New answer"));
        await Ui.Settle();
        Assert.Equal("New answer", next.View.Told);
    });

    [Fact]
    public Task A_mockup_that_cannot_be_drawn_is_refused_or_said_so() => OnUi(async desk =>
    {
        var broken = Samples.Pricing() with { BackgroundHex = "paper" };
        Assert.Throws<ArgumentException>(() => desk.Overlay.ShowMockup(broken));
        // The picture is not the size the mockup says: nothing half drawn, a plain message instead.
        var wrongSize = Samples.Pricing() with { Source = Samples.Pricing().Source with { Width = 900 } };
        desk.Overlay.ShowMockup(wrongSize);
        await Ui.Settle();
        Assert.Null(desk.Overlay.Mockup);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
        Assert.Contains("cannot draw", desk.Words);
        // Whoever asked is told as well.
        Assert.False(await desk.Overlay.ShowMockupAsync(wrongSize, [], null));
        // An answer after the editor was closed is dropped.
        desk.Overlay.UpdateMockup(new(Samples.Pricing(), "Done"));
        await Ui.Settle();
        Assert.Null(desk.Overlay.Mockup);
    });
}

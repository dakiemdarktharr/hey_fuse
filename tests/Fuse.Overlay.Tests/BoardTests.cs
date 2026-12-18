using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

public class BoardTests
{
    private static readonly Color Page = Color.FromRgb(236, 238, 240), CardColor = Color.FromRgb(40, 90, 200), WordColor = Color.FromRgb(250, 220, 30);
    private static readonly PixelRect All = new(0, 0, 600, 400), Card = new(100, 100, 200, 150), Word = new(120, 130, 60, 20);
    private static readonly BoardElement[] Elements = [new("Trang", All), new("Thẻ giá", Card), new("Giá", Word)];

    private static BitmapSource Paint(int width, int height, Action<DrawingContext> draw)
    {
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen()) draw(dc);
        var image = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        image.Freeze();
        return image;
    }

    private static BitmapSource Poster() => Paint(600, 400, dc =>
    {
        dc.DrawRectangle(Ink.Solid(Page), null, new Rect(0, 0, 600, 400));
        dc.DrawRectangle(Ink.Solid(CardColor), null, BoardArt.ToRect(Card));
        dc.DrawRectangle(Ink.Solid(WordColor), null, BoardArt.ToRect(Word));
    });

    private static BoardEditor NewEditor(double unit = 1) => new(new(Poster(), unit), All, Elements);

    private static void Drag(BoardEditor editor, PixelPoint from, PixelPoint to)
    {
        editor.Press(from);
        editor.Drag(new((from.X + to.X) / 2, (from.Y + to.Y) / 2));
        editor.Drag(to);
        editor.Release();
    }

    private static Color At(BoardEditor editor, int x, int y) => Ui.At(editor.Art.Flatten(editor.State), x, y);

    // ---- Filling holes

    private static BitmapSource Around(int width, int height, Func<int, int, Color> color)
    {
        const int m = HoleFill.Margin;
        var pixels = new byte[(width + m * 2) * (height + m * 2) * 4];
        for (var y = 0; y < height + m * 2; y++)
            for (var x = 0; x < width + m * 2; x++)
            {
                // Inside the hole is something that must never be looked at.
                var c = x >= m && y >= m && x < width + m && y < height + m ? Colors.Magenta : color(x - m, y - m);
                var i = (y * (width + m * 2) + x) * 4;
                (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]) = (c.B, c.G, c.R, c.A);
            }
        return BitmapSource.Create(width + m * 2, height + m * 2, 96, 96, PixelFormats.Bgra32, null, pixels, (width + m * 2) * 4);
    }

    private static int WorstMiss(BitmapSource fill, Func<int, int, Color> expected)
    {
        var pixels = Ui.Pixels(fill);
        var worst = 0;
        for (var y = 0; y < fill.PixelHeight; y++)
            for (var x = 0; x < fill.PixelWidth; x++)
            {
                var c = expected(x, y);
                var i = (y * fill.PixelWidth + x) * 4;
                worst = Math.Max(worst, Math.Max(Math.Abs(pixels[i] - c.B), Math.Max(Math.Abs(pixels[i + 1] - c.G), Math.Abs(pixels[i + 2] - c.R))));
                Assert.Equal(255, pixels[i + 3]);
            }
        return worst;
    }

    [Fact]
    public void A_flat_background_is_filled_with_exactly_its_color()
    {
        var page = Color.FromRgb(236, 238, 241);
        Assert.Equal(0, WorstMiss(HoleFill.Render(Around(120, 60, (_, _) => page))!, (_, _) => page));
        // A neighbor touches a third of the edge.
        Assert.Equal(0, WorstMiss(HoleFill.Render(Around(120, 60, (x, _) => x > 80 ? Colors.Black : page))!, (_, _) => page));
    }

    [Fact]
    public void A_gradient_background_carries_on_through_the_hole()
    {
        static Color Slope(int x, int y) => Color.FromRgb((byte)(60 + x * .8), (byte)(200 - x * .3 - y * .6), (byte)(90 + y));
        Assert.InRange(WorstMiss(HoleFill.Render(Around(150, 90, Slope))!, Slope), 0, 2);
        // A dark line crosses the edge in two places.
        Assert.InRange(WorstMiss(HoleFill.Render(Around(150, 90, (x, y) => x is > 60 and < 72 ? Colors.Black : Slope(x, y)))!, Slope), 0, 3);
        // In the corner of the screenshot only two sides can be seen. The green there ends at 154, so the filling never invents a brighter one.
        var corner = Ui.Pixels(HoleFill.Render(Around(150, 90, (x, y) => x < 0 || y < 0 ? Colors.Transparent : Slope(x, y)))!);
        Assert.InRange(corner.Where((_, i) => i % 4 == 1).Max(), 150, 154);
        Assert.InRange(corner[^2], Slope(149, 89).R - 2, Slope(149, 89).R + 2);
    }

    [Fact]
    public void Nothing_around_the_hole_means_no_filling() => Assert.Null(HoleFill.Render(Around(20, 20, (_, _) => Colors.Transparent)));

    [Theory]
    [InlineData(100, 100, 40, 30)]
    [InlineData(1700, 1000, 200, 60)]
    [InlineData(0, 0, 1900, 200)]
    [InlineData(800, 10, 90, 1000)]
    public void The_picture_for_the_generator_holds_the_whole_hole_at_a_size_it_draws(int x, int y, int w, int h)
    {
        var hole = new PixelRect(x, y, w, h);
        var frame = HoleFill.Frame(hole, 1920, 1080);
        Assert.InRange((double)Math.Max(frame.Width, frame.Height) / Math.Min(frame.Width, frame.Height), 1.49, 1.51);
        Assert.Equal(h > w, frame.Height > frame.Width);
        Assert.True(frame.X <= hole.X && frame.Y <= hole.Y && frame.X + frame.Width >= hole.X + w && frame.Y + frame.Height >= hole.Y + h);
    }

    // ---- Moving and deleting

    [Fact]
    public void An_element_moves_with_everything_still_on_it() => Ui.Run(() =>
    {
        var editor = NewEditor();
        Assert.Equal("Giá", editor.Hit(new(130, 140)).Element!.Name);
        Assert.Equal("Thẻ giá", editor.Hit(new(250, 200)).Element!.Name);
        // The page is as large as the region, so it is background.
        Assert.True(editor.Hit(new(20, 20)).IsNone);

        Drag(editor, new(250, 200), new(400, 220));
        Assert.Equal(Page, At(editor, 110, 110));
        Assert.Equal(CardColor, At(editor, 260, 130));
        Assert.Equal(WordColor, At(editor, 280, 160));

        // Now the word alone leaves the moved card, which closes behind it.
        editor.Use(BoardTool.Select);
        Drag(editor, new(290, 160), new(290, 350));
        Assert.Equal(CardColor, At(editor, 280, 160));
        Assert.Equal(WordColor, At(editor, 280, 350));
        Assert.Equal(["Di chuyển \"Thẻ giá\" sang phải 150 px và xuống dưới 20 px.", "Di chuyển \"Giá\" sang phải 150 px và xuống dưới 210 px."], editor.Describe());
    });

    [Fact]
    public void A_piece_keeps_its_depth_when_what_is_under_it_is_moved() => Ui.Run(() =>
    {
        var editor = NewEditor();
        Drag(editor, new(130, 140), new(230, 190));
        editor.Use(BoardTool.Select);
        Drag(editor, new(110, 240), new(100, 235));
        Assert.Equal(WordColor, At(editor, 230, 190));
        // The hole the word left went along inside the card.
        Assert.Equal(CardColor, At(editor, 125, 130));
    });

    [Fact]
    public void Deleting_takes_away_what_is_still_on_it() => Ui.Run(() =>
    {
        var editor = NewEditor();
        editor.Delete();
        Assert.False(editor.CanUndo);
        editor.Press(new(250, 200));
        editor.Release();
        Assert.False(editor.CanUndo);
        editor.Delete();
        Assert.Equal(Page, At(editor, 250, 200));
        Assert.Equal(Page, At(editor, 130, 140));
        Assert.True(editor.Hit(new(130, 140)).IsNone);
        Assert.Equal(["Xóa \"Thẻ giá\"."], editor.Describe());
        editor.Undo();
        Assert.Equal(WordColor, At(editor, 130, 140));
        Assert.Empty(editor.Describe());
    });

    [Fact]
    public void A_drag_on_empty_space_cuts_out_a_piece() => Ui.Run(() =>
    {
        var editor = NewEditor();
        Drag(editor, new(380, 50), new(384, 54));
        Assert.False(editor.CanUndo);
        Drag(editor, new(60, 60), new(220, 160));
        var before = Ui.Pixels(Poster());
        Assert.Equal(before, Ui.Pixels(editor.Art.Flatten(editor.State)));
        Drag(editor, new(70, 70), new(370, 270));
        Assert.Equal(CardColor, At(editor, 510, 310));
        Assert.Equal(["Di chuyển phần tách ra tại (60, 60) sang phải 300 px và xuống dưới 200 px."], editor.Describe());
    });

    [Fact]
    public void Nothing_can_be_moved_out_of_the_picture() => Ui.Run(() =>
    {
        var editor = NewEditor();
        Drag(editor, new(250, 200), new(5000, -5000));
        var bounds = editor.BoundsOf(editor.Selected)!.Value;
        Assert.True(new Rect(0, 0, 600, 400).Contains(new Point(bounds.X + bounds.Width / 2, bounds.Y + bounds.Height / 2)));
    });

    [Fact]
    public void Undo_and_redo_walk_the_same_path() => Ui.Run(() =>
    {
        var editor = NewEditor();
        var pictures = new List<byte[]>();
        void Keep() => pictures.Add(Ui.Pixels(editor.Art.Flatten(editor.State)));
        Keep();
        foreach (var step in new Action[]
        {
            () => Drag(editor, new(250, 200), new(300, 210)),
            () => { editor.Use(BoardTool.Select); Drag(editor, new(180, 150), new(420, 60)); },
            () => editor.Nudge(10, 0),
            () => { editor.Use(BoardTool.Pen); Drag(editor, new(20, 300), new(200, 360)); },
            () => { editor.Use(BoardTool.Arrow); Drag(editor, new(400, 300), new(500, 200)); },
            () => editor.Write(null, new(30, 30), "To hơn"),
            () => editor.Write(editor.NoteAt(new(35, 35)), default, "Nhỏ hơn"),
            () => { editor.Use(BoardTool.Select); editor.Press(new(340, 250)); editor.Release(); editor.Delete(); },
        })
        {
            step();
            Keep();
            Assert.NotEqual(pictures[^2], pictures[^1]);
        }
        for (var i = pictures.Count - 2; i >= 0; i--)
        {
            editor.Undo();
            Assert.Equal(pictures[i], Ui.Pixels(editor.Art.Flatten(editor.State)));
        }
        Assert.False(editor.CanUndo);
        editor.Undo();
        for (var i = 1; i < pictures.Count; i++)
        {
            editor.Redo();
            Assert.Equal(pictures[i], Ui.Pixels(editor.Art.Flatten(editor.State)));
        }
        Assert.False(editor.CanRedo);
        // A new change after an undo starts a new path.
        editor.Undo();
        editor.Write(null, new(300, 20), "Khác");
        Assert.False(editor.CanRedo);
    });

    [Fact]
    public void Holding_an_arrow_key_is_one_step() => Ui.Run(() =>
    {
        var editor = NewEditor();
        editor.Press(new(250, 200));
        editor.Release();
        for (var i = 0; i < 20; i++) editor.Nudge(2, 0);
        Assert.Equal(["Di chuyển \"Thẻ giá\" sang phải 40 px."], editor.Describe());
        editor.Undo();
        Assert.False(editor.CanUndo);
    });

    [Fact]
    public void Drawings_are_reported_where_they_are() => Ui.Run(() =>
    {
        var editor = NewEditor();
        editor.Use(BoardTool.Pen);
        Drag(editor, new(10, 20), new(90, 60));
        editor.Use(BoardTool.Arrow);
        Drag(editor, new(400, 300), new(402, 301));
        Drag(editor, new(400, 300), new(500, 200));
        editor.Write(null, new(30, 330), " Đổi\r\nmàu ");
        Words.Use(UiLanguage.English);
        try
        {
            Assert.Equal(["Drew by hand in the area (10, 20) to (90, 60).", "Drew an arrow from (400, 300) to (500, 200).", "Note at (30, 330): \"Đổi màu\""], editor.Describe());
        }
        finally
        {
            Words.Use(null);
        }
        // Drawings can be picked up again.
        editor.Use(BoardTool.Select);
        Drag(editor, new(450, 250), new(450, 260));
        editor.Press(new(40, 340));
        editor.Release();
        editor.Delete();
        Assert.Equal(["Vẽ tay trong vùng (10, 20) đến (90, 60).", "Vẽ mũi tên từ (400, 310) đến (500, 210)."], editor.Describe());
    });

    // ---- The window

    private sealed class Painter : IImageGenerator
    {
        public bool IsConfigured { get; set; } = true;
        public List<ImageRequest> Requests { get; } = [];
        public TaskCompletionSource<GeneratedImage> Answer { get; set; } = new();
        public CancellationToken Token { get; private set; }

        public Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default)
        {
            Requests.Add(request);
            Token = ct;
            return Answer.Task.WaitAsync(ct);
        }
    }

    private sealed class Desk : IDisposable
    {
        // A second monitor at 150 %, left of the first, with the screenshot at half its size.
        public static readonly MonitorArea Left = OffscreenStage.Screen(1200, 800, 1.5, -1200, 100);

        public Desk(Painter? painter = null)
        {
            Stage = new(OffscreenStage.Screen(), Left);
            Overlay = new(new Samples.Settings(new()), painter, Stage);
            PixelRect Screen(PixelRect r) => new(-1200 + r.X * 2, 100 + r.Y * 2, r.Width * 2, r.Height * 2);
            Context = new(new(BoardArt.Encode(Poster()), 600, 400, Left.Bounds), new(0, "", "", DesignApp.Unknown, null), [.. Elements.Select((e, i) => new UiElement(i, "Text", e.Name, Screen(e.Bounds)))]);
            Region = Screen(new(50, 50, 500, 320));
        }

        public OffscreenStage Stage { get; }
        public FuseOverlay Overlay { get; }
        public ScreenContext Context { get; }
        public PixelRect Region { get; }
        public OffscreenStage.Surface Surface => Stage.Visible(SurfaceLayer.Board)!;
        public BoardView View => (BoardView)Surface.Content;
        public PanelView Panel => Overlay.Host.Current!;
        public BoardEditor Editor => View.Editor;

        public async Task<Task<ReferenceBoardResult?>> OpenAsync(CancellationToken ct = default)
        {
            var result = Overlay.OpenBoardAsync(Context, Region, ct);
            await Ui.Settle();
            return result;
        }

        public void Press(string button) => Find(Panel).Concat(Find(View)).Single(b => b.Text == button && b.IsEnabled).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        public bool Offers(string button) => Find(View).Any(b => b.Text == button);
        private static IEnumerable<PaperButton> Find(DependencyObject root) => OverlayTests.All<PaperButton>(root).Where(b => b.Visibility == Visibility.Visible && (VisualTreeHelper.GetParent(b) as UIElement)?.Visibility == Visibility.Visible);

        public void Dispose() => Overlay.Dispose();
    }

    private static Task OnUi(Func<Desk, Task> test, Painter? painter = null) => Ui.RunAsync(async () =>
    {
        using var desk = new Desk(painter);
        await test(desk);
    });

    [Fact]
    public Task A_board_closed_without_use_comes_back_on_the_same_area() => OnUi(async desk =>
    {
        string Said() => string.Concat(OverlayTests.All<System.Windows.Controls.TextBlock>(desk.Panel).Select(t => new System.Windows.Documents.TextRange(t.ContentStart, t.ContentEnd).Text));
        _ = await desk.OpenAsync();
        Drag(desk.Editor, new(250, 200), new(290, 200));
        var left = desk.Editor.State;
        desk.Press("Đóng");
        await Ui.Settle();

        // Nearly the same loop: the board as it was, one undo from clean.
        var again = desk.Overlay.OpenBoardAsync(desk.Context, desk.Region with { X = desk.Region.X + 30, Width = desk.Region.Width - 20 });
        await Ui.Settle();
        Assert.Same(left, desk.Editor.State);
        Assert.Contains("Bảng lần trước đây. Hoàn tác để bắt đầu lại.", Said());
        Drag(desk.Editor, new(250, 200), new(250, 260));
        desk.Press("Hoàn tác");
        desk.Press("Hoàn tác");
        Assert.Same(BoardState.Empty, desk.Editor.State);
        desk.Editor.Redo();
        desk.Press("Dùng bản này");
        Assert.NotNull(await again);
        await Ui.Settle();

        // Used boards are done with.
        _ = await desk.OpenAsync();
        Assert.Same(BoardState.Empty, desk.Editor.State);
        Assert.DoesNotContain("Bảng lần trước", Said());
        Drag(desk.Editor, new(250, 200), new(290, 200));
        desk.Press("Đóng");
        await Ui.Settle();
        // Another area starts clean, and forgets the kept one.
        _ = desk.Overlay.OpenBoardAsync(desk.Context, desk.Region with { Width = desk.Region.Width / 2 });
        await Ui.Settle();
        Assert.Same(BoardState.Empty, desk.Editor.State);
    });

    [Fact]
    public Task A_board_that_cannot_be_packed_says_so_and_can_be_used_again() => OnUi(async desk =>
    {
        ReferenceBoardResult? used = null;
        var fails = true;
        using var board = new BoardWindow(desk.Stage, desk.Context, desk.Region, null, result => used = result)
        {
            Encode = picture => fails ? throw new OutOfMemoryException("Hết bộ nhớ.") : BoardArt.Encode(picture),
        };
        board.Panel.Measure(new(450, 900));
        board.Panel.Arrange(new(board.Panel.DesiredSize));
        Drag(board.Editor, new(250, 200), new(250, 260));
        var use = OverlayTests.All<PaperButton>(board.Panel).Single(b => b.Text == "Dùng bản này");
        use.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        for (var i = 0; i < 100 && !use.IsEnabled; i++) await Task.Delay(20);
        Assert.True(use.IsEnabled);
        Assert.Null(used);
        Assert.Contains(OverlayTests.Texts(board.Panel), t => t.Contains("Hết bộ nhớ."));
        fails = false;
        use.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        for (var i = 0; i < 100 && used is null; i++) await Task.Delay(20);
        Assert.NotEmpty(used!.Changes);
        Assert.DoesNotContain(OverlayTests.Texts(board.Panel), t => t.Contains("Hết bộ nhớ."));
    });

    [Fact]
    public Task Fresh_eyes_cover_the_area_until_the_board_is_pressed() => OnUi(async desk =>
    {
        _ = await desk.OpenAsync();
        var eyes = OverlayTests.All<FreshEyesButton>(desk.Panel).Single();
        Assert.Equal(["ToolSelect", "ToolPen", "ToolArrow", "ToolText", "BoardUse", "BoardUndo", "FreshEyes", "Close"], OverlayTests.All<FrameworkElement>(desk.Panel).Where(e => e is System.Windows.Controls.Primitives.ButtonBase).Select(System.Windows.Automation.AutomationProperties.GetAutomationId));
        Color At() => Ui.At(desk.Stage.Picture(Desk.Left), 220, 460);
        Assert.Equal(CardColor, At());
        eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Assert.Equal(FreshView.Gray, desk.View.FreshView);
        var gray = At();
        Assert.True(gray.R == gray.G && gray.G == gray.B);
        // Undo and keys still change the work, and the view follows.
        Drag(desk.Editor, new(250, 200), new(290, 200));
        Assert.NotEqual(gray, At());

        var changes = desk.Editor.State;
        desk.View.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonDownEvent });
        Assert.Equal(FreshView.Normal, desk.View.FreshView);
        Assert.Equal(FreshView.Normal, eyes.View);
        Assert.Same(changes, desk.Editor.State);
    });

    [Fact]
    public Task The_board_covers_its_monitor_and_gives_back_a_picture_of_the_same_size() => OnUi(async desk =>
    {
        var result = await desk.OpenAsync();
        Assert.Equal(Desk.Left.Bounds, desk.Surface.Bounds);
        Assert.True(desk.Surface.IsActive);
        // Its tools lie on the island, above the board.
        Assert.Equal(desk.Overlay.Layer.TiaBody.Y, desk.Overlay.Host.Placed.Bounds.Y);
        // Units on the screen to pixels in the picture: 1.5 physical pixels a unit, 2 physical pixels an image pixel.
        Assert.Equal(new PixelPoint(300, 150), desk.View.ToImage(new Point(400, 200)));
        Assert.Equal(new PixelPoint(599, 0), desk.View.ToImage(new Point(5000, -5)));

        Drag(desk.Editor, new(250, 200), new(290, 200));
        desk.Press("Dùng bản này");
        var board = await result;
        await Ui.Settle();
        Assert.Equal((600, 400, Desk.Left.Bounds), (board!.Image.Width, board.Image.Height, board.Image.ScreenBounds));
        var picture = PanelFactory.ReadImage(board.Image.Png);
        Assert.Equal((600, 400), (picture.PixelWidth, picture.PixelHeight));
        Assert.Equal(Page, Ui.At(picture, 110, 110));
        Assert.Equal(CardColor, Ui.At(picture, 330, 200));
        Assert.Equal(["Di chuyển \"Thẻ giá\" sang phải 40 px."], board.Changes);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
        Assert.Null(desk.Overlay.Host.Current);
    });

    [Fact]
    public Task An_untouched_board_gives_back_the_screenshot_itself() => OnUi(async desk =>
    {
        var result = await desk.OpenAsync();
        desk.Press("Dùng bản này");
        var board = await result;
        Assert.Same(desk.Context.Screenshot, board!.Image);
        Assert.Empty(board.Changes);
    });

    [Fact]
    public Task Esc_and_Tia_never_throw_work_away_but_the_close_button_does() => OnUi(async desk =>
    {
        var result = await desk.OpenAsync();
        desk.Panel.Escaped!();
        Assert.Null(await result);

        result = await desk.OpenAsync();
        Drag(desk.Editor, new(250, 200), new(290, 200));
        desk.Panel.Escaped!();
        desk.Overlay.Layer.Island.Click();
        await Ui.Settle();
        Assert.False(result.IsCompleted);
        desk.Press("Hoàn tác");
        Assert.False(desk.Editor.CanUndo);
        Drag(desk.Editor, new(250, 200), new(290, 200));
        desk.Press("Đóng");
        Assert.Null(await result);
        await Ui.Settle();
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
    });

    [Fact]
    public Task Cancelling_or_a_newer_question_closes_the_board() => OnUi(async desk =>
    {
        using var cancel = new CancellationTokenSource();
        var result = await desk.OpenAsync(cancel.Token);
        await cancel.CancelAsync();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => result);
        await Ui.Settle();
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));

        result = await desk.OpenAsync();
        _ = desk.Overlay.ConfirmSearchAsync("câu tìm");
        Assert.Null(await result);
        await Ui.Settle();
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
        Assert.Equal(PanelKind.Island, desk.Panel.Kind);
    });

    [Fact]
    public Task A_wrong_screenshot_fails_in_the_callers_hands() => OnUi(async desk =>
    {
        var wrong = desk.Context with { Screenshot = desk.Context.Screenshot with { Width = 601 } };
        await Assert.ThrowsAsync<ArgumentException>(() => desk.Overlay.OpenBoardAsync(wrong, desk.Region));
        await Ui.Settle();
        Assert.Null(desk.Overlay.Host.Current);
        Assert.Null(desk.Stage.Visible(SurfaceLayer.Board));
        Assert.NotNull(await desk.OpenAsync());
        Assert.NotNull(desk.Surface);
    });

    [Fact]
    public Task Notes_are_typed_on_the_picture() => OnUi(async desk =>
    {
        _ = await desk.OpenAsync();
        desk.Editor.Use(BoardTool.Text);
        desk.View.StartWriting(new(60, 300));
        desk.View.Writing!.Text = "Chữ to hơn";
        // Keys belong to the note while it is being written.
        Assert.False(desk.View.OnSharedKey(Key.Delete, ModifierKeys.None));
        desk.View.FinishWriting();
        Assert.Equal(["Ghi chú tại (60, 300): \"Chữ to hơn\""], desk.Editor.Describe());
        desk.View.StartWriting(new(65, 305));
        Assert.Equal("Chữ to hơn", desk.View.Writing!.Text);
        desk.View.Writing.Text = "";
        desk.View.FinishWriting();
        Assert.Empty(desk.Editor.Describe());
        Assert.True(desk.View.OnSharedKey(Key.Z, ModifierKeys.Control));
        Assert.Single(desk.Editor.Describe());
        Assert.True(desk.View.OnSharedKey(Key.Y, ModifierKeys.Control));
        Assert.Empty(desk.Editor.Describe());
    });

    [Fact]
    public Task A_new_screen_layout_keeps_the_work() => OnUi(async desk =>
    {
        var result = await desk.OpenAsync();
        Drag(desk.Editor, new(250, 200), new(290, 200));
        desk.Stage.ChangeDisplay(OffscreenStage.Screen(1600, 900, 1.25));
        Assert.Equal(new PixelRect(0, 0, 1600, 900), desk.Surface.Bounds);
        Assert.False(result.IsCompleted);
        Assert.Single(desk.Editor.Describe());
    });

    // ---- Generated filling

    [Fact]
    public Task Better_filling_is_offered_only_where_there_is_a_hole_and_a_generator() => OnUi(async desk =>
    {
        _ = await desk.OpenAsync();
        Assert.False(desk.Offers("Lấp đẹp hơn"));
        Drag(desk.Editor, new(250, 200), new(290, 200));
        Assert.True(desk.Offers("Lấp đẹp hơn"));
        desk.Editor.Use(BoardTool.Pen);
        Assert.False(desk.Offers("Lấp đẹp hơn"));
    }, new());

    [Fact]
    public Task Without_a_generator_the_button_does_not_exist() => OnUi(async desk =>
    {
        _ = await desk.OpenAsync();
        Drag(desk.Editor, new(250, 200), new(290, 200));
        Assert.False(desk.Offers("Lấp đẹp hơn"));
    }, new() { IsConfigured = false });

    [Fact]
    public async Task A_generated_filling_changes_the_hole_and_nothing_else()
    {
        var painter = new Painter();
        await OnUi(async desk =>
        {
            _ = await desk.OpenAsync();
            Drag(desk.Editor, new(250, 200), new(250, 330));
            Assert.Empty(painter.Requests);
            desk.Press("Lấp đẹp hơn");
            await Until(() => painter.Requests.Count == 1);
            Assert.True(desk.Offers("Đang lấp nền"));
            var request = painter.Requests[0];
            Assert.Null(request.Mask);
            Assert.False(request.Portrait);
            Assert.Equal(ImageTier.Draft, request.Tier);
            var sent = PanelFactory.ReadImage(Assert.Single(request.References));
            Assert.Equal((1536, 1024), (sent.PixelWidth, sent.PixelHeight));
            Assert.Equal(Colors.Magenta, Ui.At(sent, 768, 512));
            Assert.Equal(Page, Ui.At(sent, 5, 5));

            var before = Ui.Pixels(desk.Editor.Art.Flatten(desk.Editor.State));
            painter.Answer.SetResult(new(BoardArt.Encode(Paint(1536, 1024, dc => dc.DrawRectangle(Brushes.Teal, null, new Rect(0, 0, 1536, 1024)))), null));
            await Until(() => desk.Offers("Lấp đẹp hơn"));
            Assert.Equal(Colors.Teal, At(desk.Editor, 110, 110));
            Assert.Equal(Page, At(desk.Editor, 98, 98));
            Assert.Equal(CardColor, At(desk.Editor, 250, 330));
            desk.Editor.Undo();
            Assert.Equal(before, Ui.Pixels(desk.Editor.Art.Flatten(desk.Editor.State)));
        }, painter);
    }

    [Fact]
    public async Task A_failed_filling_says_why_and_can_be_tried_again()
    {
        var painter = new Painter();
        await OnUi(async desk =>
        {
            var result = await desk.OpenAsync();
            Drag(desk.Editor, new(250, 200), new(250, 330));
            desk.Press("Lấp đẹp hơn");
            await Until(() => painter.Requests.Count == 1);
            painter.Answer.SetException(new InvalidOperationException("Codex chưa đăng nhập."));
            await Until(() => desk.Offers("Lấp đẹp hơn"));
            Assert.Contains(OverlayTests.Texts(desk.Panel), t => t.Contains("Codex chưa đăng nhập."));

            painter.Answer = new();
            painter.Answer.SetResult(new([1, 2, 3], null));
            desk.Press("Lấp đẹp hơn");
            await Until(() => painter.Requests.Count == 2 && desk.Offers("Lấp đẹp hơn"));
            Assert.Contains(OverlayTests.Texts(desk.Panel), t => t.Contains("bị hỏng"));

            // Closing the board stops a picture that is still being made.
            painter.Answer = new();
            desk.Press("Lấp đẹp hơn");
            await Until(() => painter.Requests.Count == 3);
            desk.Press("Đóng");
            Assert.Null(await result);
            await Until(() => painter.Token.IsCancellationRequested);
        }, painter);
    }

    private static async Task Until(Func<bool> done)
    {
        for (var i = 0; i < 400 && !done(); i++) await Task.Delay(10);
        Assert.True(done());
    }

    // ---- Keycaps

    [Fact]
    public void Keys_are_straight_equal_and_one_is_chosen() => Ui.Run(() =>
    {
        var chosen = new List<BoardTool>();
        var (panel, _, _, _) = PanelFactory.Board(chosen.Add, () => { }, () => { }, () => { }, () => { });
        panel.Measure(new(500, 600));
        panel.Arrange(new(panel.DesiredSize));
        var keys = OverlayTests.All<Keycap>(panel).ToArray();
        Assert.Equal(4, keys.Length);
        Assert.Single(keys.Select(k => k.RenderSize).Distinct());
        Assert.All(keys, k => Assert.True(k.RenderTransform.Value.IsIdentity));
        Assert.Single(keys.Select(k => k.TranslatePoint(default, panel).Y).Distinct());
        keys[2].IsChecked = true;
        Assert.Equal([BoardTool.Arrow], chosen);
        Assert.Equal([false, false, true, false], keys.Select(k => k.IsChecked == true));
        Assert.Equal([false, false, true, false], keys.Select(k => k.IsTabStop));
    });

    [Theory]
    [MemberData(nameof(KeyCases))]
    public void Every_tool_key_is_drawn_whole_with_room_for_its_word(UiLanguage language, double scale, bool hasEyes) => Ui.Run(() =>
    {
        Words.Use(language);
        try
        {
            var eyes = hasEyes ? new FreshEyesButton() : null;
            var (panel, use, undo, _) = PanelFactory.Board(_ => { }, () => { }, () => { }, () => { }, () => { }, eyes);
            VisualTreeHelper.SetRootDpi(panel, new(scale, scale));
            // With the eye, whichever way it looks and whatever it says beside it.
            foreach (var view in hasEyes ? Enum.GetValues<FreshView>() : [FreshView.Normal])
            {
                if (eyes is not null) eyes.View = view;
                panel.Measure(new(1000, 600));
                panel.Arrange(new(panel.DesiredSize));
                panel.UpdateLayout();
                var image = new RenderTargetBitmap((int)Math.Ceiling(panel.ActualWidth * scale), (int)Math.Ceiling(panel.ActualHeight * scale), 96 * scale, 96 * scale, PixelFormats.Pbgra32);
                image.Render(panel);
                var pixels = new byte[image.PixelWidth * image.PixelHeight * 4];
                image.CopyPixels(pixels, image.PixelWidth * 4, 0);
                var keys = OverlayTests.All<Keycap>(panel).ToArray();
                Assert.Equal(4, keys.Length);
                foreach (var key in keys)
                {
                    var name = System.Windows.Automation.AutomationProperties.GetName(key);
                    var word = Paper.Format(key, name, 11.5, Ink.Iron, FontWeights.Bold).Width;
                    // The top face runs 9 in from each side; the word keeps at least 6 clear of its edges.
                    Assert.True(word + 2 * 9 + 12 <= key.ActualWidth, $"{view} {name}: {word:0.#} on {key.ActualWidth:0.#}");

                    // All that the key draws lies in its cell, and in whatever clips it on the way up to the panel.
                    var drawn = VisualTreeHelper.GetDescendantBounds(key);
                    Assert.True(drawn.Width >= key.ActualWidth - 2, $"{view} {name} draws only {drawn}");
                    var cell = System.Windows.Controls.Primitives.LayoutInformation.GetLayoutSlot(key);
                    var inGrid = key.TransformToAncestor((Visual)VisualTreeHelper.GetParent(key)).TransformBounds(drawn);
                    Assert.True(Holds(cell, inGrid), $"{view} {name}: {inGrid} leaves its cell {cell}");
                    for (Visual? at = key; at is not null; at = at == panel ? null : VisualTreeHelper.GetParent(at) as Visual)
                        if (VisualTreeHelper.GetClip(at) is { } clip)
                        {
                            var here = at == key ? drawn : key.TransformToAncestor(at).TransformBounds(drawn);
                            Assert.True(Holds(clip.Bounds, here), $"{view} {name}: {here} is cut to {clip.Bounds} by {at.GetType().Name}");
                        }

                    // And in the picture: the slope on each side is there, not the black tray. The chosen key sits 2 lower.
                    double middle = key.ActualHeight / 2;
                    foreach (var (side, point) in new[] { ("left", new Point(5, middle)), ("right", new Point(key.ActualWidth - 5, middle)), ("top", new Point(key.ActualWidth / 2, 5)), ("bottom", new Point(key.ActualWidth / 2, key.ActualHeight - 5)) })
                    {
                        var on = key.TranslatePoint(point, panel);
                        var i = ((int)(on.Y * scale) * image.PixelWidth + (int)(on.X * scale)) * 4;
                        Assert.True(pixels[i + 2] > 80, $"{view} {name}: its {side} side is missing");
                    }
                }
                // The row below holds all its buttons side by side.
                double Y(UIElement e) => e.TranslatePoint(new(0, e.RenderSize.Height / 2), panel).Y;
                Assert.InRange(Math.Abs(Y(use) - Y(undo)), 0, 8);
                if (eyes is not null) Assert.InRange(Math.Abs(Y(use) - Y(eyes)), 0, 8);
            }
        }
        finally
        {
            Words.Use(null);
        }

        static bool Holds(Rect outer, Rect inner)
        {
            outer.Inflate(.5, .5);
            return outer.Contains(inner);
        }
    });

    public static TheoryData<UiLanguage, double, bool> KeyCases()
    {
        var cases = new TheoryData<UiLanguage, double, bool>();
        foreach (var language in new[] { UiLanguage.Vietnamese, UiLanguage.English })
            foreach (var scale in new[] { 1, 1.25, 1.5, 1.75 })
                foreach (var hasEyes in new[] { false, true }) cases.Add(language, scale, hasEyes);
        return cases;
    }
}

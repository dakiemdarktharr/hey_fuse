using Fuse.Overlay.Mockups;
using System.Windows.Media.Imaging;
using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Board;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Demo;

/// <summary>Draws every state into picture files, without showing a window.</summary>
internal static class Gallery
{
    public static void Settings(string folder)
    {
        Directory.CreateDirectory(folder);
        Window(new SettingsWindow(new Samples.Settings(new(SaveScreenshots: true, KeepSkillLog: true))) { DeleteSkillLog = () => Task.CompletedTask }, Path.Combine(folder, "settings.png"));
    }

    /// <summary>A live page: as found, as changed by hand in the editor, the copied picture and its brief, and the check after a half-done change.</summary>
    public static void Live(string folder)
    {
        Directory.CreateDirectory(folder);
        var monitor = OffscreenStage.Screen(1920, 1200, 1.25);
        var stage = new OffscreenStage(monitor);
        BitmapSource? copied = null;
        var brief = "";
        using var overlay = new FuseOverlay(new Samples.Settings(new()), new NoPainter(), stage) { CopyForAi = (picture, words) => (copied, brief) = (picture, words) };
        var (shot, app, elements) = LiveSamples.Window();
        var page = LivePage.Build(shot, app, elements)!;
        overlay.ShowMockup(page);
        Settle();
        var window = overlay.Mockup!;
        var editor = window.Editor;
        string Id(string text, MockupKind kind) => editor.State.Elements.First(e => e.Kind == kind && e.Text == text).Id;
        string Panel(string word) => editor.State.Elements.First(e => e.Kind == MockupKind.Box && e.Text!.StartsWith(word, StringComparison.Ordinal)).Id;
        editor.Select(Panel("Bikes"));
        editor.Nudge(0, 60);
        editor.Recolour("#0B4A3A");
        editor.Select(Id("Book a seat", MockupKind.Button));
        editor.Recolour("#FFD23F");
        editor.Retype(editor.Selected!, "Book a bench");
        editor.Select(Id("Lamps photo", MockupKind.Image));
        var lamp = editor.Find(editor.Selected)!;
        editor.Press(editor.Knob(lamp));
        editor.Drag(new(lamp.Bounds.X + lamp.Bounds.Width / 2 + 20, lamp.Bounds.Y - 60));
        editor.Release();
        editor.AddNote(new("Bigger, and closer to the cards", new(60, 60, 460, 56), []));
        editor.Select(Panel("Bikes"));
        window.View.UpdateLayout();
        All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Colour").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Settle();
        Save(stage.Picture(monitor), Path.Combine(folder, "live-editor.png"));
        All<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Save(copied!, Path.Combine(folder, "live-copied.png"));
        File.WriteAllText(Path.Combine(folder, "live-brief.txt"), brief);
        // The other AI moved the card but forgot its colour, and lost the link.
        var changed = LiveSamples.Window([.. LiveSamples.Page.Where(p => p.Kind != "Link").Select(p => p.Place.X >= 660 ? p with { Place = Rect.Offset(p.Place, 0, 60) } : p.Name == "Book a seat" ? p with { Name = "Book a bench", Fill = Color.FromRgb(0xFF, 0xD2, 0x3F), Ink = LiveSamples.Dark } : p)]);
        var now = LivePage.Build(changed.Shot, changed.App, changed.Elements)!;
        var result = LiveCheck.Compare(page, editor.State, now)!;
        overlay.ShowMockup(now, result.Left, $"{result.Landed} of {result.Wanted} changes are there");
        Settle();
        Save(stage.Picture(monitor), Path.Combine(folder, "live-check.png"));
        File.AppendAllLines(Path.Combine(folder, "live-brief.txt"), ["", "CHECK", .. result.Left.Select(l => $"{l.Severity}: {l.Title} / {l.Fix} / {l.Bounds}")]);

        static void Save(BitmapSource picture, string path) => File.WriteAllBytes(path, MockupArt.Encode(picture));
        static IEnumerable<T> All<T>(DependencyObject root) where T : DependencyObject =>
            Enumerable.Range(0, VisualTreeHelper.GetChildrenCount(root)).Select(i => VisualTreeHelper.GetChild(root, i)).SelectMany(c => c is T t ? All<T>(c).Prepend(t) : All<T>(c));
    }

    public static void Render(string folder)
    {
        Directory.CreateDirectory(folder);
        Moods(Path.Combine(folder, "moods.png"));
        Marks(Path.Combine(folder, "marks.png"));
        Pointing(Path.Combine(folder, "pointing.png"));
        Brush(Path.Combine(folder, "brush.png"));
        IslandSheet(Path.Combine(folder, "island.png"));
        Panels(folder);
        Review(Path.Combine(folder, "review.png"));
        Flaws(Path.Combine(folder, "flaws.png"));
        Objections(Path.Combine(folder, "objections.png"));
        AskFanSheet(Path.Combine(folder, "ask-fan.png"));
        Compare(Path.Combine(folder, "compare.png"));
        Fresh(Path.Combine(folder, "fresh.png"));
        Board(Path.Combine(folder, "board.png"));
        Settings(folder);
        Cards(Path.Combine(folder, "colour-cards.png"));
        Cord(Path.Combine(folder, "fuse-cord.png"));
        Mockup(Path.Combine(folder, "mockup.png"));
        Pins(Path.Combine(folder, "mockup-pins.png"));
        Sheet(Path.Combine(folder, "review-rebuild.png"), [[Rebuildable(Samples.Parts[^1]), Rebuildable(Samples.Parts[^1] with { Flaws = [] })]]);
        Setup(Path.Combine(folder, "setup.png"));
        Sheet(Path.Combine(folder, "tutorial.png"), [[.. Enum.GetValues<TutorialStep>().Select(step => (Action<FuseOverlay>)(o => o.ShowTutorial(step)))]], width: 1200, height: 1500, screen: (1200, 1500), thinking: false);
        // The room of 1366 x 768 at 125 %: the poster shrinks, the words do not.
        Sheet(Path.Combine(folder, "tutorial-small.png"), [[o => o.ShowTutorial(TutorialStep.Circle), o => o.ShowTutorial(TutorialStep.Done)]], width: 2186, height: 1228, screen: (2186, 1228), thinking: false);
        // An error as the box opens is said in the box, and a guide step longer than a line takes a second.
        Sheet(Path.Combine(folder, "told.png"), [[o =>
        {
            o.SetCommands(Everything);
            o.ShowError("Giọng nói chưa sẵn sàng nên Fuse không nghe được. Gõ câu hỏi vào ô này; xem tiến độ tải ở biểu tượng Fuse cạnh đồng hồ.");
            _ = o.AskForTextAsync(new(330, 480));
        }], [o =>
        {
            o.BeginReply();
            o.AppendReply("Mở thẻ Thiết kế ở hàng trên cùng, rồi bấm mũi tên nhỏ bên cạnh ô chọn cỡ trang chiếu.");
            _ = o.PointAtAsync(new(60, 300, 40, 40), "");
        }]], width: 1000, height: 560, thinking: false);
        Sheet(Path.Combine(folder, "commands-all.png"), [[o =>
        {
            o.SetCommands(Everything, listAll: true);
            Settle();
            _ = o.AskForTextAsync(new(330, 480));
        }]], width: 1000);
        Sheet(Path.Combine(folder, "hello.png"), [[o => o.ShowHello("Fuse 0.5 đã sẵn sàng. Giữ Ctrl+Win+Alt để gọi mình.")]], width: 1000, height: 552, thinking: false);
        CopyForAi(Path.Combine(folder, "mockup-copied.png"), Path.Combine(folder, "copy-for-ai.txt"));
    }

    /// <summary>What the App publishes, roughly: enough to see the box list them all.</summary>
    private static readonly CommandEntry[] Everything =
    [
        new("review", "Nhận xét cửa sổ này", ["nhận xét"], 1),
        new("rebuild", "Dựng lại để chỉnh", ["dựng lại"], 2),
        new("lastReview", "Nhận xét lần trước", ["nhận xét lần trước"], 3),
        new("undo", "Hoàn tác", ["hoàn tác"]),
        new("board", "Mở bảng ghim", ["bảng"]),
        new("pinterest", "Tìm cảm hứng trên Pinterest", ["pinterest"]),
        new("claude", "Kết nối Claude", ["kết nối claude"]),
        new("settings", "Cài đặt", ["cài đặt"]),
        new("diagnose", "Chẩn đoán", ["chẩn đoán"]),
        new("practice", "Tập lại từ đầu", ["tập"]),
    ];

    /// <summary>Each stage of connecting Claude Code, in the order a stranger meets them.</summary>
    private static void Setup(string path) => Sheet(path,
    [[
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.NotInstalled)),
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.Installing, Done: .45)),
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.NotSignedIn)),
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.SigningIn)),
    ], [
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.Failed, Problem: "Không tải được trình cài đặt: mạng bị ngắt. Nối mạng rồi bấm Thử lại.")),
        o => o.ShowClaudeSetup(new(ClaudeSetupStage.Ready, Version: "2.1.3")),
    ]], width: 1000, height: 700, thinking: false);

    /// <summary>The editor right after Copy for AI, and the words that went with the picture.</summary>
    private static void CopyForAi(string path, string briefPath)
    {
        var monitor = OffscreenStage.Screen(1920, 1200, 1.25);
        var stage = new OffscreenStage(monitor);
        string? brief = null;
        using var overlay = new FuseOverlay(new Samples.Settings(new()), new NoPainter(), stage)
        {
            CopyForAi = (_, words) => brief = words,
            ExportFolder = Path.Combine(Path.GetDirectoryName(path)!, "export"),
        };
        overlay.ShowMockup(Samples.Pricing(), Samples.PricingFlaws);
        Settle();
        var window = overlay.Mockup!;
        void Click(UIElement on) => on.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        window.Editor.Select("button");
        window.Editor.Nudge(16, 20);
        window.Editor.Retype("title", "Giá các gói");
        window.Editor.SetMotion("card", MockupMotion.Fade);
        Click(window.View.Pins[0]);
        window.View.PinNote.Done.IsChecked = true;
        Click(window.View.Pins[0]);
        window.Editor.Select(null);
        Click(Find<PaperButton>(window.View).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "CopyForAi"));
        Settle();
        OffscreenStage.Save(stage.Picture(monitor), path);
        File.WriteAllText(briefPath, brief);
    }

    /// <summary>The wait from lighting to the pop or the fizzle, at three times its size.</summary>
    private static void Cord(string path)
    {
        var frames = new List<(string Label, FrameworkElement Look)>();
        FuseCord Lit(double seconds, bool moves = true)
        {
            var cord = new FuseCord(moves);
            var at = TimeSpan.FromSeconds(seconds);
            cord.Clock = () => at;
            return cord;
        }
        foreach (var s in new[] { 0.6, 5, 20, 90 }) frames.Add(($"{s} s", Lit(s)));
        var plan = Lit(0);
        plan.Measure(1 / 3.0, 1 / 3.0);
        var later = TimeSpan.FromSeconds(8);
        plan.Clock = () => later;
        frames.Add(("step 2 of 3, 8 s", plan));
        frames.Add(("no animation", Lit(30, moves: false)));
        foreach (var ms in new[] { 40, 110, 180, 260, 340 })
        {
            var pop = new CordEnding(CordEnd.Pop, .7);
            var t = TimeSpan.FromMilliseconds(ms);
            pop.Clock = () => t;
            frames.Add(($"pop {ms} ms", pop));
        }
        foreach (var ms in new[] { 60, 200, 340 })
        {
            var fizzle = new CordEnding(CordEnd.Fizzle, .55);
            var t = TimeSpan.FromMilliseconds(ms);
            fizzle.Clock = () => t;
            frames.Add(($"fizzle {ms} ms", fizzle));
        }
        const double cell = 180, tall = 96;
        var sheet = new DrawingVisual();
        using (var dc = sheet.RenderOpen())
        {
            dc.DrawRectangle(Ink.Paper, null, new Rect(0, 0, cell * 4, tall * Math.Ceiling(frames.Count / 4.0)));
            for (var i = 0; i < frames.Count; i++)
            {
                var (label, look) = frames[i];
                look.Measure(new Size(look.Width, look.Height));
                look.Arrange(new Rect(0, 0, look.Width, look.Height));
                var picture = new System.Windows.Media.Imaging.RenderTargetBitmap((int)look.Width * 3, (int)look.Height * 3, 288, 288, PixelFormats.Pbgra32);
                picture.Render(look);
                var x = i % 4 * cell;
                var y = i / 4 * tall;
                // The cord inside an ending sits 20 units in, as it does on its own here.
                var offset = look is CordEnding ? 0 : 20;
                dc.DrawImage(picture, new Rect(x + offset, y + offset, look.Width, look.Height));
                dc.DrawText(new FormattedText(label, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), 10, Ink.Muted, 1), new Point(x + 6, y + tall - 16));
            }
        }
        var rows = Math.Ceiling(frames.Count / 4.0);
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap((int)(cell * 4 * 3), (int)(tall * rows * 3), 288, 288, PixelFormats.Pbgra32);
        image.Render(sheet);
        OffscreenStage.Save(image, path);
    }

    /// <summary>What hovering each colour of a palette shows.</summary>
    private static void Cards(string path)
    {
        var row = new System.Windows.Controls.StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal };
        foreach (var (hex, role) in new[] { ("#1F3A5F", "Chữ và nút chính"), ("#F2C94C", "Điểm nhấn"), ("#E07A5F", "Nút phụ"), ("#F4F1EA", "Nền") })
        {
            var card = PaintStrip.Card(role, (Color)ColorConverter.ConvertFromString(hex));
            var content = (UIElement)card.Content;
            card.Content = null;
            row.Children.Add(new System.Windows.Controls.Border { Background = card.Background, BorderBrush = card.BorderBrush, BorderThickness = card.BorderThickness, Padding = card.Padding, Margin = new(0, 0, 14, 0), VerticalAlignment = VerticalAlignment.Top, Child = content });
        }
        var window = new Window { Content = new System.Windows.Controls.Border { Padding = new(16), Child = row } };
        Window(window, path);
    }

    private static void Window(Window window, string path)
    {
        var content = (FrameworkElement)window.Content;
        window.Content = null;
        content.SetValue(System.Windows.Documents.TextElement.FontFamilyProperty, Ink.Body);
        content.SetValue(System.Windows.Documents.TextElement.ForegroundProperty, Ink.Iron);
        content.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        content.Arrange(new Rect(content.DesiredSize));
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen()) dc.DrawRectangle(Ink.Paper, null, new Rect(content.DesiredSize));
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap((int)(content.DesiredSize.Width * 2), (int)(content.DesiredSize.Height * 2), 192, 192, PixelFormats.Pbgra32);
        image.Render(visual);
        image.Render(content);
        OffscreenStage.Save(image, path);
        window.Close();
    }

    /// <summary>The same states as the prototype, with Tia in the lower right corner.</summary>
    private static void Panels(string folder)
    {
        var states = new (string Name, Action<FuseOverlay> Show)[]
        {
            ("missed", o =>
            {
                o.SetMood(MascotMood.Listening);
                foreach (var i in Enumerable.Range(0, 60)) o.AddTrailPoint(new(380 + (int)(200 * Math.Cos(i / 14.0)), 560 + (int)(160 * Math.Sin(i / 14.0))));
                o.ShowMissedLoop();
            }),
            ("welcome", o => o.ShowWelcome(["Claude Code is not installed. Install it, then open Fuse again."])),
            ("ask", o =>
            {
                o.SetCommands(Samples.Commands);
                _ = o.AskForTextAsync(new(330, 480));
            }),
            ("command", o =>
            {
                o.SetCommands(Samples.Commands);
                _ = o.AskForTextAsync(new(330, 480));
                Settle();
                Find<System.Windows.Controls.TextBox>(o.Host.Current!).Single().Text = "undo";
            }),
            ("diagnostics", o => o.ShowDiagnostics(Samples.Checks)),
            ("thinking", o => { o.SetMood(MascotMood.Thinking); o.BeginReply(); }),
            ("reply", o => { o.SetMood(MascotMood.Talking); o.BeginReply(); o.AppendReply(Samples.Reply); }),
            ("flaws", o => o.ShowReview(Samples.Review, Samples.Region)),
            ("layouts", o => o.ShowReview(Samples.Review with { Flaws = [] }, Samples.Region)),
            ("colors", o => o.ShowReview(Samples.Review with { Flaws = [], Ideas = [] }, Samples.Region)),
            ("confirm", o => _ = o.ConfirmPlanAsync(Samples.Plan with { Steps = [.. Samples.Plan.Steps, new("Bỏ khung thừa", "delete", new Dictionary<string, string> { ["shape"] = "#12" })] })),
            ("steps", o => { o.SetMood(MascotMood.Thinking); o.ShowPlanProgress(Samples.Plan, 0); o.ShowPlanProgress(Samples.Plan, 1); }),
            ("done", o => { o.SetMood(MascotMood.Happy); o.ShowPlanProgress(Samples.Plan, Samples.Plan.Steps.Count); }),
            ("guide", o => { o.SetMood(MascotMood.Talking); o.BeginReply(); o.AppendReply("Bấm công cụ Text"); _ = o.PointAtAsync(new(60, 300, 40, 40), "Bấm công cụ Text"); }),
            ("search", o => _ = o.ConfirmSearchAsync("poster hội sách tối giản 2026")),
            ("send picture", o => _ = o.ConfirmPictureAsync(Samples.Slide(false), "Một poster hội sách tối giản, nền giấy, hình mèo đọc sách ở giữa, chữ \"Hội sách 2026\" lớn phía trên.")),
            ("image", o => _ = o.ShowImageAsync(new(Samples.Picture(), .04m))),
            ("error", o => { o.SetMood(MascotMood.Confused); o.ShowError("Claude chưa đăng nhập. Mở Terminal, chạy `claude` để đăng nhập, rồi hỏi lại."); }),
        };
        // Wide enough for the widest panel on the island, which hangs from the top edge in the middle.
        var monitor = OffscreenStage.Screen(1240, 1100, 2);
        var sheet = new DrawingVisual();
        const int columns = 5, width = 1240, height = 1000;
        var rows = (states.Length + columns - 1) / columns;
        using (var dc = sheet.RenderOpen())
        {
            // The empty cells of the last row are desk too.
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xDE, 0xDF, 0xD8)), null, new Rect(0, 0, columns * width, rows * height));
            for (var i = 0; i < states.Length; i++)
            {
                var stage = new OffscreenStage(monitor) { Cursor = new(560, 860) };
                using var overlay = new FuseOverlay(new Samples.Settings(new()), null, stage) { Copy = _ => { } };
                overlay.SetMood(MascotMood.Idle);
                states[i].Show(overlay);
                Settle();
                var picture = stage.Picture(monitor, crop: new(0, 0, width, height));
                dc.DrawImage(picture, new Rect(i % columns * width, i / columns * height, width, height));
            }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(columns * width, rows * height, 96, 96, PixelFormats.Pbgra32);
        image.Render(sheet);
        OffscreenStage.Save(image, Path.Combine(folder, $"panels.png"));
    }

    private static void Settle() => System.Windows.Threading.Dispatcher.CurrentDispatcher.Invoke(() => { }, System.Windows.Threading.DispatcherPriority.ApplicationIdle);

    /// <summary>A light page with a dark half, because marks must show on both.</summary>
    public static void Page(DrawingContext dc, Rect area)
    {
        dc.DrawRectangle(Brushes.White, null, area);
        dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x20, 0x24, 0x2C)), null, new Rect(area.Width / 2, 0, area.Width / 2, area.Height));
    }

    /// <summary>A light page with a card, a gradient banner and a caption, as a screenshot Windows could have described.</summary>
    public static (ScreenContext Context, PixelRect Region) Reference(MonitorArea monitor)
    {
        double w = monitor.Bounds.Width, h = monitor.Bounds.Height;
        Rect At(double x, double y, double width, double height) => new(Math.Round(w * x), Math.Round(h * y), Math.Round(w * width), Math.Round(h * height));
        var banner = At(.12, .14, .5, .36);
        var circle = At(.46, .19, .13, .26);
        var title = At(.15, .2, .25, .1);
        var card = At(.66, .14, .22, .52);
        var price = At(.69, .5, .1, .07);
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            void Write(string text, Rect place, double size, Brush ink) => dc.DrawText(new FormattedText(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface(Ink.Body, FontStyles.Normal, FontWeights.Bold, FontStretches.Normal), size * w, ink, 1), place.TopLeft);
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xEC, 0xED, 0xE8)), null, new Rect(0, 0, w, h));
            dc.DrawRectangle(new LinearGradientBrush(Color.FromRgb(0x2E, 0x5E, 0x8C), Color.FromRgb(0xA9, 0xC4, 0x7A), 20), null, banner);
            dc.DrawEllipse(Brushes.White, null, new Point(circle.X + circle.Width / 2, circle.Y + circle.Height / 2), circle.Width / 2, circle.Height / 2);
            Write("Hội sách", title, .04, Brushes.White);
            dc.DrawRoundedRectangle(Brushes.White, new Pen(Brushes.LightGray, 2), card, 12, 12);
            Write("120k", price, .025, Ink.Iron);
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(monitor.Bounds.Width, monitor.Bounds.Height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        PixelRect Pixels(Rect r) => new(monitor.Bounds.X + (int)r.X, monitor.Bounds.Y + (int)r.Y, (int)r.Width, (int)r.Height);
        var elements = new[] { ("Ảnh bìa", banner), ("Vòng tròn", circle), ("Hội sách", title), ("Thẻ giá", card), ("120k", price) }.Select((e, i) => new UiElement(i, "Image", e.Item1, Pixels(e.Item2))).ToArray();
        return (new(new(BoardArt.Encode(image), image.PixelWidth, image.PixelHeight, monitor.Bounds), new(0, "", "", DesignApp.Unknown, null), elements), Pixels(At(.08, .08, .84, .78)));
    }

    private sealed class NoPainter : IImageGenerator
    {
        public bool IsConfigured => true;
        public Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default) => throw new NotSupportedException();
    }

    /// <summary>The rebuilt screen: left, a button chosen and a loop with its note waiting on Fuse; right, Fuse's answer.</summary>
    private static void Mockup(string path)
    {
        var monitor = OffscreenStage.Screen(1920, 1200, 1.25);
        var stage = new OffscreenStage(monitor);
        var reference = Path.Combine(Path.GetDirectoryName(path)!, "mockup-reference.png");
        File.WriteAllBytes(reference, Samples.Picture(160, 100));
        using var overlay = new FuseOverlay(new Samples.Settings(new()), new NoPainter(), stage)
        {
            Pasting = new(() => new(null, [reference]), Path.GetDirectoryName(path)!),
            CopyForAi = (_, _) => { },
        };
        MockupRevision? sent = null;
        overlay.MockupRevisionRequested += revision => sent = revision;
        overlay.ShowMockup(Samples.Pricing());
        Settle();
        var window = overlay.Mockup!;
        var editor = window.Editor;
        editor.Select("button");
        editor.Nudge(0, 6);
        PixelPoint OnLoop(int i) => new(240 + (int)(230 * Math.Cos(i / 48.0 * Math.PI * 2 + Math.PI * 1.15)), 52 + (int)(46 * Math.Sin(i / 48.0 * Math.PI * 2 + Math.PI * 1.15)));
        editor.Press(OnLoop(0), loop: true);
        foreach (var i in Enumerable.Range(1, 50)) editor.Drag(OnLoop(i));
        editor.Release();
        var note = window.View.Note!;
        System.Windows.Input.ApplicationCommands.Paste.Execute(null, note.Box);
        note.Box.Text = "Tiêu đề to hơn, kiểu như ảnh này";
        note.Box.RaiseEvent(new System.Windows.Input.KeyEventArgs(System.Windows.Input.Keyboard.PrimaryDevice, new FakeSource(), 0, System.Windows.Input.Key.Enter) { RoutedEvent = System.Windows.Input.Keyboard.PreviewKeyDownEvent });
        editor.Select("button");
        Settle();
        var waiting = stage.Picture(monitor);

        var result = sent!.Current with { Elements = [.. sent.Current.Elements.Select(e => e.Id == "title" ? e with { FontSize = 52, Bounds = e.Bounds with { Height = 62, Width = 520 }, Motion = MockupMotion.SlideUp } : e)] };
        overlay.UpdateMockup(new(result, "Tiêu đề lớn hơn, đậm như ảnh mẫu, vẫn màu than của thương hiệu."));
        Settle();
        editor.Select("title");
        Settle();
        var answered = stage.Picture(monitor);

        var sheet = new DrawingVisual();
        using (var dc = sheet.RenderOpen())
        {
            dc.DrawImage(waiting, new Rect(0, 0, 1200, 750));
            dc.DrawImage(answered, new Rect(1200, 0, 1200, 750));
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(2400, 750, 96, 96, PixelFormats.Pbgra32);
        image.Render(sheet);
        OffscreenStage.Save(image, path);
        OffscreenStage.Save(waiting, Path.Combine(Path.GetDirectoryName(path)!, "mockup-full.png"));
        File.Delete(reference);
    }

    private static Action<FuseOverlay> Rebuildable(DesignReview review) => o =>
    {
        o.SetCommands([new("rebuild", "Dựng lại", ["dựng lại", "rebuild"])]);
        Settle();
        o.ShowReview(review, Samples.Region);
    };

    /// <summary>A review's flaws on the rebuild: the first one's note open, the third ticked done.</summary>
    private static void Pins(string path)
    {
        var monitor = OffscreenStage.Screen(1920, 1200, 1.25);
        var stage = new OffscreenStage(monitor);
        using var overlay = new FuseOverlay(new Samples.Settings(new()), new NoPainter(), stage) { CopyForAi = (_, _) => { } };
        overlay.ShowMockup(Samples.Pricing(), Samples.PricingFlaws);
        Settle();
        var view = overlay.Mockup!.View;
        void Click(UIElement on) => on.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        Click(view.Pins[2]);
        view.PinNote.Done.IsChecked = true;
        Click(view.Pins[2]);
        overlay.Mockup.Editor.Select("button");
        Click(view.Pins[0]);
        Settle();
        OffscreenStage.Save(stage.Picture(monitor), path);
    }

    /// <summary>A keyboard event needs a source; this one has no window.</summary>
    private sealed class FakeSource : PresentationSource
    {
        protected override CompositionTarget GetCompositionTargetCore() => null!;
        public override Visual RootVisual { get; set; } = null!;
        public override bool IsDisposed => false;
    }

    private static void Board(string path)
    {
        var monitor = OffscreenStage.Screen(1920, 1200, 1.25);
        var stage = new OffscreenStage(monitor);
        using var overlay = new FuseOverlay(new Samples.Settings(new()), new NoPainter(), stage);
        overlay.SetMood(MascotMood.Idle);
        var (context, region) = Reference(monitor);
        _ = overlay.OpenBoardAsync(context, region);
        Settle();
        var view = (BoardView)stage.Visible(SurfaceLayer.Board)!.Content;
        var editor = view.Editor;
        PixelPoint Center(int element) => context.Elements[element].Bounds.Center;
        void Drag(PixelPoint from, params PixelPoint[] to)
        {
            editor.Press(from);
            foreach (var p in to) editor.Drag(p);
            editor.Release();
        }
        editor.Use(BoardTool.Pen);
        Drag(new(300, 900), [.. Enumerable.Range(1, 60).Select(i => new PixelPoint(300 + i * 6, 900 + (int)(30 * Math.Sin(i / 5.0))))]);
        editor.Use(BoardTool.Arrow);
        Drag(new(1250, 820), new PixelPoint(1500, 700));
        editor.Write(null, new(900, 860), "Đưa giá lên cao hơn và tăng cỡ chữ để đọc được từ xa");
        editor.Use(BoardTool.Select);
        Drag(Center(4), new PixelPoint(Center(4).X, 300));
        editor.Use(BoardTool.Select);
        Drag(Center(1), new PixelPoint(Center(1).X - 120, 760));
        Settle();
        OffscreenStage.Save(stage.Picture(monitor), path);

        // The same board seen four other ways, at half size.
        var eyes = Find<FreshEyesButton>(overlay.Host.Current!).Single();
        var sheet = new DrawingVisual();
        using (var dc = sheet.RenderOpen())
            for (var i = 0; i < 4; i++)
            {
                eyes.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                Settle();
                dc.DrawImage(stage.Picture(monitor), new Rect(i % 2 * 960, i / 2 * 600, 960, 600));
            }
        var fresh = new System.Windows.Media.Imaging.RenderTargetBitmap(1920, 1200, 96, 96, PixelFormats.Pbgra32);
        fresh.Render(sheet);
        OffscreenStage.Save(fresh, Path.Combine(Path.GetDirectoryName(path)!, "board-fresh.png"));
    }

    /// <summary>
    /// Reviews as they arrive, one overlay per row. The flaws tab stays open; then the layouts tab fills up;
    /// then a review without flaws, which opens where there is something; last, a request that fails after the flaws.
    /// </summary>
    private static void Review(string path)
    {
        var parts = Samples.Parts;
        Sheet(path,
        [
            [Show(parts[0]), Show(parts[1]), Show(parts[2]), Show(parts[^1])],
            [o => { Show(parts[2])(o); Settle(); Press(o, Words.Get("TabLayouts")); }, Show(parts[3]), Show(parts[4]), Show(parts[5])],
            [Show(parts[0] with { Flaws = [] }), Show(parts[^1] with { Flaws = [] }), o => { o.BeginReply(); Show(parts[1] with { Flaws = [] })(o); }, Show(parts[^1] with { Flaws = [] })],
            [Show(parts[0]), o => o.ShowError("Claude ngắt giữa chừng nên phần còn lại không tới. Hãy hỏi lại.")],
        ], width: 1000);
    }

    /// <summary>Three flaws, one of each severity: as they open, the first pointed at, the second skipped, the third tapped.</summary>
    private static void Flaws(string path) => Sheet(path,
    [[
        Show(Samples.Critique),
        o => Point(Find<FlawRow>(o.Host.Current!).First()),
        o => { Leave(Find<FlawRow>(o.Host.Current!).First()); Skip(Find<FlawRow>(o.Host.Current!).ElementAt(1)); },
        o => Tap(Find<FlawRow>(o.Host.Current!).Last()),
    ]], width: 1000);

    /// <summary>The Ask island and its fan: open, turned one command, caught part-way through a glide, turned four, and folded away by typing.</summary>
    private static void AskFanSheet(string path)
    {
        static Fuse.Overlay.Panels.AskFan Fan(FuseOverlay o) => Find<Fuse.Overlay.Panels.AskFan>(o.Host.Current!).Single();
        Sheet(path,
        [[
            o =>
            {
                o.SetCommands(
                [
                    new("review", "Nhận xét cửa sổ này", ["nhận xét"], 1), new("undo", "Hoàn tác", ["hoàn tác"], 2), new("lastReview", "Nhận xét lần trước", ["lần trước"], 3),
                    new("board", "Bảng tham khảo", ["bảng"]), new("settings", "Cài đặt", ["cài đặt"]), new("figma", "Nối với Figma", ["figma"]), new("diagnose", "Chẩn đoán", ["chẩn đoán"]), new("figmaCode", "Sao chép mã nối Figma", ["mã figma"]),
                ]);
                _ = o.AskForTextAsync(new(330, 480));
            },
            o => Fan(o).TurnTo(1),
            o => Fan(o).TurnTo(2.45),
            o => Fan(o).TurnTo(7),
            o => Find<System.Windows.Controls.TextBox>(o.Host.Current!).Single().Text = "hoàn",
        ]], width: 1000, height: 700, thinking: false);
    }

    /// <summary>The objection box: sent and waiting, a flaw kept, Fuse asking Keep or Fix for another, and that one kept too.</summary>
    private static void Objections(string path)
    {
        static Action<FuseOverlay> Say(string text) => o =>
        {
            Find<Fuse.Overlay.Panels.ObjectionBox>(o.Host.Current!).Single().Input.Text = text;
            Press(o, Words.Get("Send"));
        };
        // One overlay per row: each picture goes on from the one before.
        Sheet(path,
        [[
            o => { Show(Samples.Critique)(o); Settle(); Say("Lỗi 2 là cố ý, đó là màu thương hiệu")(o); },
            o => o.ShowObjectionReply(new("Được, giữ lỗi 2. Fuse sẽ không nhắc lại.", [2])),
            o => { Say("Giữ cả lỗi 3")(o); o.ShowObjectionReply(new("Chữ này chỉ đạt 2,1:1, in ra khó đọc. Vẫn giữ?", [], 3)); },
            o => Press(o, Words.Get("ChipKeep")),
        ]], width: 1000, height: 1400);
    }

    /// <summary>The reviewed area as it is, then each press of the eye: grayscale, blurred, thumbnail, mirrored.</summary>
    private static void Fresh(string path)
    {
        var press = (Action<FuseOverlay>)(o => Find<FreshEyesButton>(o.Host.Current!).Single().RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent)));
        Sheet(path, [[o => o.ShowReview(Samples.Review with { Flaws = [Samples.Review.Flaws[0] with { Bounds = new(20, 30, 240, 50) }] }, Samples.Slide(false)), press, press, press, press]], width: 1400, height: 1000, screen: (1400, 1400));
    }

    /// <summary>The done bubble with Compare, the comparison after and held to show before, and Undo kept in the menu.</summary>
    private static void Compare(string path) => Sheet(path,
    [[
        o =>
        {
            o.ShowPlanProgress(Samples.Plan, 0);
            o.ShowPlanProgress(Samples.Plan, 2);
            o.OfferComparison(Samples.Slide(false), Samples.Slide(true));
            o.SetUndoAvailable(true);
        },
        o => Press(o, Words.Get("Compare")),
        o => Find<FlipPicture>(o.Host.Current!).Single().RaiseEvent(new System.Windows.Input.MouseButtonEventArgs(System.Windows.Input.Mouse.PrimaryDevice, 0, System.Windows.Input.MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonDownEvent }),
        o =>
        {
            // The comparison, then the thinking bubble every sheet starts with.
            while (o.Host.Current is { } open) open.Closed!();
            o.Layer.Island.Click();
        },
    ]], width: 1400, height: 1200, screen: (1400, 1400));

    private static Action<FuseOverlay> Show(DesignReview review) => o => o.ShowReview(review, Samples.Region);
    private static void Press(FuseOverlay overlay, string text) => Find<PaperButton>(overlay.Host.Current!).Single(b => b.Text == text).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
    private static void Point(UIElement at) => at.RaiseEvent(new System.Windows.Input.MouseEventArgs(System.Windows.Input.Mouse.PrimaryDevice, 0) { RoutedEvent = System.Windows.Input.Mouse.MouseEnterEvent });
    private static void Leave(UIElement at) => at.RaiseEvent(new System.Windows.Input.MouseEventArgs(System.Windows.Input.Mouse.PrimaryDevice, 0) { RoutedEvent = System.Windows.Input.Mouse.MouseLeaveEvent });
    private static void Tap(UIElement at) => at.RaiseEvent(new System.Windows.Input.MouseButtonEventArgs(System.Windows.Input.Mouse.PrimaryDevice, 0, System.Windows.Input.MouseButton.Left) { RoutedEvent = UIElement.MouseLeftButtonUpEvent });
    private static void Skip(FlawRow row) => Find<System.Windows.Controls.CheckBox>(row).Single().IsChecked = false;
    private static IEnumerable<T> Find<T>(DependencyObject from) where T : DependencyObject =>
        Enumerable.Range(0, VisualTreeHelper.GetChildrenCount(from)).Select(i => VisualTreeHelper.GetChild(from, i)).SelectMany(c => c is T t ? [t] : Find<T>(c));

    /// <summary>One overlay per row, a picture after each step, four to a row.</summary>
    /// <param name="screen">The monitor in pixels, at twice the size of WPF units.</param>
    private static void Sheet(string path, Action<FuseOverlay>[][] rows, int width = 800, int height = 1080, (int Width, int Height)? screen = null, bool thinking = true)
    {
        var monitor = OffscreenStage.Screen(screen?.Width ?? 1000, screen?.Height ?? 1500, 2);
        var sheet = new DrawingVisual();
        using (var dc = sheet.RenderOpen())
            for (var row = 0; row < rows.Length; row++)
            {
                var stage = new OffscreenStage(monitor);
                using var overlay = new FuseOverlay(new Samples.Settings(new()), null, stage);
                overlay.SetMood(MascotMood.Idle);
                if (thinking) overlay.BeginReply();
                for (var i = 0; i < rows[row].Length; i++)
                {
                    rows[row][i](overlay);
                    Settle();
                    dc.DrawImage(stage.Picture(monitor, crop: new(Math.Max(0, (monitor.Bounds.Width - width) / 2), 0, width, height)), new Rect(i * width, row * height, width, height));
                }
            }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(width * rows.Max(r => r.Length), height * rows.Length, 96, 96, PixelFormats.Pbgra32);
        image.Render(sheet);
        OffscreenStage.Save(image, path);
    }

    private static void Moods(string path)
    {
        var moods = Enum.GetValues<MascotMood>().Where(m => m != MascotMood.Hidden).ToArray();
        var monitor = OffscreenStage.Screen(moods.Length * 260, 620, 2);
        var scene = new DrawingVisual();
        using (var dc = scene.RenderOpen())
        {
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xDE, 0xDF, 0xD8)), null, new Rect(0, 0, monitor.Bounds.Width, 310));
            dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x20, 0x24, 0x2C)), null, new Rect(0, 310, monitor.Bounds.Width, 310));
            for (var i = 0; i < moods.Length; i++)
                for (var row = 0; row < 2; row++)
                {
                    var tia = new TiaView { MotionEnabled = false };
                    tia.Show(moods[i]);
                    if (row == 1) tia.Seek(Rig.For(moods[i]), TimeSpan.FromMilliseconds(400));
                    var size = TiaView.ViewSize;
                    tia.Measure(size);
                    tia.Arrange(new Rect(size));
                    var art = new System.Windows.Media.Imaging.RenderTargetBitmap((int)(size.Width * 2), (int)(size.Height * 2), 192, 192, PixelFormats.Pbgra32);
                    art.Render(tia);
                    dc.DrawImage(art, new Rect(i * 260 + (260 - size.Width * 2) / 2, row * 310 + 40, size.Width * 2, size.Height * 2));
                }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(monitor.Bounds.Width, 620, 96, 96, PixelFormats.Pbgra32);
        image.Render(scene);
        OffscreenStage.Save(image, path);
    }

    private static void Marks(string path)
    {
        var monitor = OffscreenStage.Screen(1400, 800, 1.25);
        var stage = new OffscreenStage(monitor) { Cursor = new(640, 560) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Listening);
        layer.SetGlow(true);
        layer.AddTrail([.. Enumerable.Range(0, 130).Select(i => i * Math.PI * 2 / 138 - 1).Select(a => new PixelPoint(640 + (int)(130 * Math.Cos(a) + 8 * Math.Cos(3 * a)), 560 + (int)(90 * Math.Sin(a))))]);
        for (var half = 0; half < 2; half++)
        {
            var x = half * 700;
            var marks = Enum.GetValues<MarkKind>().Select((kind, i) => new CanvasMark(kind, new(x + 60 + i % 3 * 220, 80 + i / 3 * 190, 120, 40), kind == MarkKind.Note ? "Giữ khoảng cách này bằng mép trái của tiêu đề" : "Nhãn " + (i + 1), null));
            if (half == 1) layer.ShowMarks([.. layer.Marks, .. marks]);
            else layer.ShowMarks([.. marks]);
        }
        OffscreenStage.Save(stage.Picture(monitor, Page), path);
        layer.SetGlow(false);
    }

    /// <summary>One guide step as it plays: the brush on its way, halfway through the stroke, and the stroke down. At 138 %.</summary>
    private static void Brush(string path)
    {
        var monitor = OffscreenStage.Screen(1380, 860, 1.38);
        var all = new DrawingVisual();
        PixelRect tool = new(260, 70, 48, 48);
        using (var dc = all.RenderOpen())
        {
            var frames = new[] { .3, .72, 1 };
            for (var i = 0; i < frames.Length; i++)
            {
                var stage = new OffscreenStage(monitor) { MotionEnabled = true };
                using var layer = new ScreenLayer(stage);
                layer.SetMood(MascotMood.Talking);
                _ = layer.PointAtAsync(tool, "Bấm công cụ Text", default);
                layer.StepPaint(frames[i]);
                var picture = stage.Picture(monitor, (d, area) =>
                {
                    d.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xF3, 0xF3, 0xF3)), null, area);
                    d.DrawRectangle(Brushes.White, new Pen(new SolidColorBrush(Color.FromRgb(0xDD, 0xDD, 0xDD)), 1), new Rect(0, 50, area.Width, 90));
                    for (var x = 120; x < 700; x += 70)
                        d.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x55, 0x55, 0x55)), null, new Rect(x + 12, 82, 24, 24));
                    d.DrawText(new FormattedText("A", CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), 30, Brushes.Black, 1), new Point(tool.X + 14, tool.Y + 4));
                    d.DrawRectangle(Brushes.White, null, new Rect(200, 220, 520, 600));
                });
                // The top left of the screen at full size, where the brush works.
                dc.PushClip(new RectangleGeometry(new Rect(i * 600, 0, 600, 470)));
                dc.DrawImage(picture, new Rect(i * 600 - 200, 0, 1380, 860));
                dc.Pop();
            }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(1800, 470, 96, 96, PixelFormats.Pbgra32);
        image.Render(all);
        OffscreenStage.Save(image, path);
    }

    /// <summary>The island at the top of a screen: at rest, under the pointer, and opened to its menu.</summary>
    /// <summary>The island at rest, peeking, as the menu and held over a card, on a light wallpaper and on a black one.</summary>
    private static void IslandSheet(string path)
    {
        var monitor = OffscreenStage.Screen(1600, 900, 1.25);
        var all = new DrawingVisual();
        const int width = 760, height = 210;
        var states = new Action<ScreenLayer>[]
        {
            _ => { },
            layer => layer.Island.Hover(true),
            layer => layer.Island.Show(Fuse.Overlay.Island.IslandState.Menu),
            layer => layer.Island.Hold(new Size(450, 150)),
        };
        var walls = new[] { Color.FromRgb(0x1D, 0x2B, 0xC9), Color.FromRgb(0x05, 0x05, 0x06), Color.FromRgb(0xE9, 0xE6, 0xDF) };
        using (var dc = all.RenderOpen())
            for (var i = 0; i < states.Length; i++)
                for (var w = 0; w < walls.Length; w++)
                {
                    var stage = new OffscreenStage(monitor) { Cursor = new(800, 600) };
                    using var layer = new ScreenLayer(stage);
                    layer.Island.MotionEnabled = false;
                    layer.Island.Now = () => new DateTime(2026, 12, 17, 9, 41, 0);
                    layer.SetMood(MascotMood.Idle);
                    states[i](layer);
                    stage.Cursor = new(1300, 700);
                    var wall = walls[w];
                    dc.DrawImage(stage.Picture(monitor, (d, area) => d.DrawRectangle(new SolidColorBrush(wall), null, area), new PixelRect(800 - width / 2, 0, width, height)), new Rect(w * width, i * height, width, height));
                }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(width * walls.Length, height * states.Length, 96, 96, PixelFormats.Pbgra32);
        image.Render(all);
        OffscreenStage.Save(image, path);
        IslandMotion(Path.Combine(Path.GetDirectoryName(path)!, "island-motion.png"));
    }

    /// <summary>
    /// Each move of the island frame by frame, its time under each: dropping out of the edge, growing into the menu, the menu collapsing,
    /// and a card retracting up into the edge. The old content goes before the shape moves; the new comes in after it stops.
    /// </summary>
    private static void IslandMotion(string path)
    {
        var monitor = OffscreenStage.Screen(1600, 900, 1.25);
        const int width = 760, height = 230, frames = 8;
        var moves = new (string Name, Action<Fuse.Overlay.Island.IslandView> Before, Action<Fuse.Overlay.Island.IslandView> Start)[]
        {
            ("appear", _ => { }, island => island.Appear()),
            ("expand", _ => { }, island => island.Show(Fuse.Overlay.Island.IslandState.Menu)),
            ("collapse", island => island.Show(Fuse.Overlay.Island.IslandState.Menu), island => island.Show(Fuse.Overlay.Island.IslandState.Idle)),
            ("retract", island => island.Hold(new Size(450, 170)), island => island.Show(Fuse.Overlay.Island.IslandState.Idle)),
        };
        var all = new DrawingVisual();
        var label = new Typeface("Segoe UI");
        using (var dc = all.RenderOpen())
            for (var m = 0; m < moves.Length; m++)
            {
                var stage = new OffscreenStage(monitor) { Cursor = new(800, 600) };
                using var layer = new ScreenLayer(stage);
                var island = layer.Island;
                island.Now = () => new DateTime(2026, 12, 17, 9, 41, 0);
                layer.SetMood(MascotMood.Idle);
                island.MotionEnabled = false;
                moves[m].Before(island);
                Settle();
                island.MotionEnabled = true;
                island.Driven = false;
                moves[m].Start(island);
                var move = island.Move!;
                for (var f = 0; f < frames; f++)
                {
                    var t = move.End * f / (frames - 1);
                    island.Pose(t);
                    island.UpdateLayout();
                    dc.DrawImage(stage.Picture(monitor, (d, area) => d.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x1D, 0x2B, 0xC9)), null, area), new PixelRect(800 - width / 2, 0, width, height - 30)),
                        new Rect(f * width, m * height, width, height - 30));
                    dc.DrawText(new FormattedText($"{moves[m].Name} {t.TotalMilliseconds:0} ms", System.Globalization.CultureInfo.InvariantCulture, FlowDirection.LeftToRight, label, 22, Brushes.Black, 1),
                        new Point(f * width + 12, m * height + height - 28));
                }
            }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(width * frames, height * moves.Length, 96, 96, PixelFormats.Pbgra32);
        var sheet = new DrawingVisual();
        using (var dc = sheet.RenderOpen())
        {
            dc.DrawRectangle(Brushes.White, null, new Rect(0, 0, width * frames, height * moves.Length));
            dc.DrawDrawing(all.Drawing);
        }
        image.Render(sheet);
        OffscreenStage.Save(image, path);
    }

    private static void Pointing(string path)
    {
        var monitor = OffscreenStage.Screen(1400, 800, 1.5);
        var all = new DrawingVisual();
        using (var dc = all.RenderOpen())
        {
            PixelRect[] targets = [new(300, 200, 140, 48), new(1200, 120, 140, 48), new(200, 640, 140, 48), new(1180, 640, 140, 48)];
            for (var i = 0; i < targets.Length; i++)
            {
                var stage = new OffscreenStage(monitor);
                using var layer = new ScreenLayer(stage);
                layer.SetMood(MascotMood.Talking);
                layer.PointAtAsync(targets[i], "Bấm vào Align", default).GetAwaiter().GetResult();
                var target = targets[i];
                dc.DrawImage(stage.Picture(monitor, (d, area) =>
                {
                    Page(d, area);
                    d.DrawRectangle(Brushes.Gray, null, new Rect(target.X, target.Y, target.Width, target.Height));
                    d.DrawText(new FormattedText("Align", CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), 22, Brushes.White, 1), new Point(target.X + 38, target.Y + 8));
                }), new Rect(i % 2 * 700, i / 2 * 400, 700, 400));
            }
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(1400, 800, 96, 96, PixelFormats.Pbgra32);
        image.Render(all);
        OffscreenStage.Save(image, path);
    }
}

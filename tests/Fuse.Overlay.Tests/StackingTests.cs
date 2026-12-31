using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>
/// Which of Fuse's real windows gets a click, as Windows decides it: from the order of the windows and the alpha of their pixels.
/// Drawing off screen cannot show this. The windows stand far outside every monitor, and none is activated.
/// </summary>
public class StackingTests
{
    private const int MouseActivate = 0x21, NoActivate = 3, ClientHit = 1, LeftDown = 0x201;

    /// <summary>The real windows on a monitor that is not there.</summary>
    private sealed class AwayStage(WindowStage real, MonitorArea monitor, bool motion) : IStage, IDisposable
    {
        public IReadOnlyList<MonitorArea> Monitors { get; } = [monitor];
        public PixelPoint? Cursor => monitor.Bounds.Center;
        public bool MotionEnabled => motion;
        public ISurface Create(FrameworkElement content, SurfaceLayer layer) => new Quiet(real.Create(content, layer), content);
        public IDisposable WatchKeys(IReadOnlyList<Key> keys, Action<Key> pressed, ModifierKeys alsoHeld = ModifierKeys.None, Action<Key, ModifierKeys>? taken = null) => new Nothing();
        public IDisposable WatchClicksElsewhere(Action clicked) => new Nothing();
        public bool IsExplorerInFront => false;
        public PixelPoint? WorkingWindow => null;
        public bool IsFullscreenInFront(MonitorArea monitor) => false;
        public event Action? DisplayChanged { add { } remove { } }
        public event Action? SettingsChanged { add { } remove { } }
        public event Action<string>? Noted { add { } remove { } }
        public void Dispose() => real.Dispose();
        private sealed class Nothing : IDisposable { public void Dispose() { } }

        /// <summary>Becomes active inside the test's own thread only, so the keyboard stays with whoever is using this PC.</summary>
        private sealed class Quiet(ISurface real, FrameworkElement content) : ISurface
        {
            public bool IsVisible => real.IsVisible;
            public PixelRect Bounds => real.Bounds;
            public bool IsActive => real.IsActive;
            public bool KeepsAppInFront { get => real.KeepsAppInFront; set => real.KeepsAppInFront = value; }
            public event Action? Deactivated { add => real.Deactivated += value; remove => real.Deactivated -= value; }
            public event Action? PutAway { add => real.PutAway += value; remove => real.PutAway -= value; }
            public void Show(PixelRect bounds) => real.Show(bounds);
            public void Hide() => real.Hide();
            public void ReleaseFocus() => real.ReleaseFocus();
            public void Dispose() => real.Dispose();
            public bool Activate()
            {
                SetActiveWindow(WindowTests.Handle(content));
                return true;
            }
        }
    }

    private static void OnScreen(Action<FuseOverlay> test, bool motion = false) => WindowTests.OnOwnThread(real =>
    {
        // Windows gives a window out there the scale of the nearest monitor.
        var probe = new System.Windows.Controls.Border();
        double scale;
        using (var surface = real.Create(probe, SurfaceLayer.Canvas))
        {
            surface.Show(new(-20000, -20000, 20, 20));
            scale = PresentationSource.FromVisual(probe)!.CompositionTarget!.TransformToDevice.M11;
        }
        PixelRect all = new(-20000, -20000, 1920, 1200);
        using var overlay = new FuseOverlay(new Samples.Settings(new()), null, new AwayStage(real, new(all, all, scale), motion));
        test(overlay);
    });

    private static void Draw() => WindowTests.Pump(TimeSpan.FromMilliseconds(250));
    private static nint Island(FuseOverlay overlay) => WindowTests.Handle(overlay.Layer.Island);
    private static nint Panel(FuseOverlay overlay) => WindowTests.Handle(overlay.Host.Root);

    /// <summary>The points of an element, every few pixels, whose window is not the panel's.</summary>
    private static List<string> Missed(FuseOverlay overlay, FrameworkElement element)
    {
        var missed = new List<string>();
        for (var y = 1.0; y < element.ActualHeight - 1; y += 2)
            for (var x = 1.0; x < element.ActualWidth - 1; x += 2)
            {
                var at = element.PointToScreen(new(x, y));
                var window = Native.WindowFromPoint(new() { X = (int)at.X, Y = (int)at.Y });
                if (window != Panel(overlay)) missed.Add($"{x},{y}: {(window == Island(overlay) ? "island" : window.ToString())}");
            }
        return missed;
    }

    [Fact]
    public void Every_point_of_a_tab_is_the_panels_also_between_its_letters() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review with { Flaws = [] }, Samples.Region);
        Draw();
        Assert.True(Native.IsInFront(Panel(overlay), Island(overlay)));
        var tabs = OverlayTests.All<PaperButton>(overlay.Host.Current!).Where(b => b.IsVisible).ToArray();
        Assert.True(tabs.Length >= 3);
        foreach (var tab in tabs)
        {
            var missed = Missed(overlay, tab);
            Assert.True(missed.Count == 0, $"{tab.Text}: {missed.Count} points miss, such as {missed.FirstOrDefault()}");
        }
    });

    private static readonly CommandEntry[] SomeCommands = [new("review", "Nhận xét cửa sổ này", ["review"], 1), new("undo", "Undo", ["undo"], 2), new("settings", "Settings", ["settings"]), new("diagnose", "Diagnostics", ["diagnose"])];

    /// <summary>Every panel that lies on the island.</summary>
    private static readonly (string Name, Action<FuseOverlay> Show)[] Panels =
    [
        ("review", o => o.ShowReview(Samples.Review, Samples.Region)),
        ("ask, fan open", o => { o.SetCommands(SomeCommands); _ = o.AskForTextAsync(new(-19500, -19500)); }),
        ("ask, typed in", o => { o.SetCommands(SomeCommands); _ = o.AskForTextAsync(new(-19500, -19500)); Draw(); OverlayTests.All<System.Windows.Controls.TextBox>(o.Host.Current!).Single().Text = "Làm tiêu đề to hơn"; }),
        ("reply", o => { o.BeginReply(); o.AppendReply("Tăng cỡ tiêu đề."); }),
        ("waiting", o => o.BeginReply()),
        ("plan", o => _ = o.ConfirmPlanAsync(Samples.Plan)),
        ("running plan", o => o.ShowPlanProgress(Samples.Plan, 1)),
        ("search", o => _ = o.ConfirmSearchAsync("poster hội sách")),
        ("sending a picture", o => _ = o.ConfirmPictureAsync(Samples.Slide(false), "Một poster hội sách.")),
        ("picture", o => _ = o.ShowImageAsync(new(Samples.Picture(), null))),
        ("error", o => o.ShowError("Không đọc được ảnh. Thử lại.")),
        ("welcome", o => o.ShowWelcome([])),
        ("setup", o => o.ShowClaudeSetup(new(ClaudeSetupStage.NotInstalled))),
        ("diagnostics", o => o.ShowDiagnostics([new("a", "Claude Code 2.1", false), new("b", "Chưa có Codex", true, "fix")])),
    ];

    public static TheoryData<string> PanelNames => [.. Panels.Select(p => p.Name)];

    [Theory, MemberData(nameof(PanelNames))]
    public void The_whole_black_of_every_island_panel_is_the_panels(string name) => OnScreen(overlay =>
    {
        Panels.Single(p => p.Name == name).Show(overlay);
        Draw();
        Assert.Equal(PanelKind.Island, overlay.Host.Current!.Kind);
        // On a busy PC the first picture of a window can take longer. One that never comes still fails below.
        var place = overlay.Host.Placed.Bounds;
        for (var i = 0; i < 20 && Native.WindowFromPoint(new() { X = place.Center.X, Y = place.Y + 10 }) != Panel(overlay); i++) Draw();
        var missed = new List<string>();
        var bounds = overlay.Host.Placed.Bounds;
        var scale = overlay.Layer.Monitor.Scale;
        var fan = OverlayTests.All<AskFan>(overlay.Host.Current!).SingleOrDefault(f => f.IsVisible);
        Assert.Equal(name == "ask, fan open", fan is not null);
        var shape = overlay.Layer.Island.Shape;
        var (black, hanging) = (Outline(shape), fan?.Outline());
        var blacks = 0;
        var island = new List<string>();
        for (var y = bounds.Y + 2; y < bounds.Y + bounds.Height; y += 3)
            for (var x = bounds.X - 20; x < bounds.X + bounds.Width + 20; x += 3)
            {
                var window = Native.WindowFromPoint(new() { X = x, Y = y });
                if (window == Island(overlay)) island.Add($"{x - bounds.X},{y - bounds.Y}");
                // Well inside the black; its smoothed edge may go either way.
                var isBlack = Deep(black, new((x - bounds.X) / scale, (y - bounds.Y) / scale)) || hanging is not null && Deep(hanging, fan!.PointFromScreen(new(x, y)));
                if (!isBlack) continue;
                blacks++;
                if (window != Panel(overlay)) missed.Add($"{x - bounds.X},{y - bounds.Y} ({(window == Island(overlay) ? "island" : Native.ClassName(window))})");
            }
        Assert.True(blacks > 500, $"{blacks}");
        Assert.True(missed.Count == 0, $"{missed.Count} of {blacks} points miss, such as {string.Join("; ", missed.Take(5))} in {bounds}, island {shape}");
        // Its smoothed edge too.
        Assert.True(island.Count == 0, $"{island.Count} points are the island's, such as {string.Join("; ", island.Take(30))} in {bounds}, island {shape} drawn {overlay.Layer.Island.Drawn}");

        static Geometry Outline(Size size) => Fuse.Overlay.Island.Notch.Outline(size.Width, size.Height);
        static bool Deep(Geometry geometry, Point p) => new[] { (-1.5, 0.0), (1.5, 0), (0, -1.5), (0, 1.5) }.All(d => geometry.FillContains(new Point(p.X + d.Item1, p.Y + d.Item2)));
    });

    [Fact]
    public void Clicks_are_the_panels_while_its_words_still_fade_in() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review, Samples.Region);
        WindowTests.Pump(TimeSpan.FromMilliseconds(60));
        Assert.True(overlay.Host.Current!.Opacity < .5);
        var tab = OverlayTests.All<PaperButton>(overlay.Host.Current!).First(b => b.IsVisible);
        Assert.Empty(Missed(overlay, tab));
    }, motion: true);

    [Fact]
    public void A_click_on_the_island_never_activates_it() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review, Samples.Region);
        Draw();
        Assert.Equal(NoActivate, SendMessage(Island(overlay), MouseActivate, Island(overlay), ClientHit | LeftDown << 16));
    });

    [Fact]
    public void The_island_cannot_be_raised_over_its_panel() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review, Samples.Region);
        Draw();
        nint island = Island(overlay), panel = Panel(overlay);
        // As becoming active does, and as a program that puts itself on top does.
        foreach (var after in new nint[] { 0, Native.Topmost, panel == 0 ? 0 : Native.GetWindow(panel, 3) })
        {
            Assert.True(Native.SetWindowPos(island, after, 0, 0, 0, 0, NoMove | NoSize | Native.SwpNoActivate));
            Assert.True(Native.IsInFront(panel, island));
        }
    });

    [Fact]
    public void A_wrong_order_is_put_right_at_once() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review, Samples.Region);
        Draw();
        nint island = Island(overlay), panel = Panel(overlay);
        // The panel sent behind the island: the island itself is told nothing.
        Assert.True(Native.SetWindowPos(panel, island, 0, 0, 0, 0, NoMove | NoSize | Native.SwpNoActivate));
        Assert.True(Native.IsInFront(island, panel));
        Draw();
        Assert.True(Native.IsInFront(panel, island));
        // Raised without being asked first, which the island cannot refuse.
        Assert.True(Native.SetWindowPos(island, Native.Topmost, 0, 0, 0, 0, NoMove | NoSize | Native.SwpNoActivate | NoSendChanging));
        Assert.True(Native.IsInFront(island, panel));
        Draw();
        Assert.True(Native.IsInFront(panel, island));
    });

    /// <summary>The visible windows of these elements, from the front, as Windows has them now.</summary>
    private static void AssertOrder(params FrameworkElement[] frontToBack)
    {
        var handles = frontToBack.Select(e => WindowTests.Handle(e)).ToArray();
        for (var i = 1; i < handles.Length; i++) Assert.True(Native.IsInFront(handles[i - 1], handles[i]), $"{frontToBack[i].GetType().Name} is in front of {frontToBack[i - 1].GetType().Name}");
    }

    /// <summary>Each window made active in turn, the back one last and twice, as clicks and Alt+Tab do; the order is read before anything else may run, and after.</summary>
    private static void ActivateEach(params FrameworkElement[] frontToBack)
    {
        Draw();
        AssertOrder(frontToBack);
        foreach (var element in frontToBack.Append(frontToBack[0]).Append(frontToBack[^1]))
        {
            var window = WindowTests.Handle(element);
            SetActiveWindow(window);
            Assert.Equal(window, GetActiveWindow());
            AssertOrder(frontToBack);
            Draw();
            AssertOrder(frontToBack);
        }
    }

    [Fact]
    public void Activating_the_island_leaves_its_panel_in_front() => OnScreen(overlay =>
    {
        overlay.ShowReview(Samples.Review, Samples.Region);
        ActivateEach((FrameworkElement)overlay.Host.Root, overlay.Layer.Island);
    });

    private static readonly PixelRect Shown = new(-19800, -19800, 800, 600);

    [Fact]
    public void Activating_the_board_leaves_its_tools_in_front_and_they_take_the_click() => OnScreen(overlay =>
    {
        var shot = new Screenshot(Samples.Picture(), 0, 0, Shown);
        var size = PanelFactory.ReadImage(shot.Png);
        shot = shot with { Width = size.PixelWidth, Height = size.PixelHeight };
        // Nearly the whole window circled, as on the real screen.
        _ = overlay.OpenBoardAsync(new(shot, new(0, "", "", DesignApp.Unknown, null), []), new(Shown.X + 10, Shown.Y + 10, Shown.Width - 20, Shown.Height - 20));
        Draw();
        var board = PresentationSource.CurrentSources.Cast<PresentationSource>().Where(s => s.RootVisual is not null).SelectMany(s => OverlayTests.All<Fuse.Overlay.Board.BoardView>(s.RootVisual)).Single();
        ActivateEach((FrameworkElement)overlay.Host.Root, overlay.Layer.Island, board);
        foreach (var key in OverlayTests.All<System.Windows.Controls.Primitives.ButtonBase>(overlay.Host.Current!).Where(b => b.IsVisible)) Assert.Empty(Missed(overlay, key));
    });

    [Fact]
    public void Activating_the_mockup_leaves_the_island_and_a_panel_in_front() => OnScreen(overlay =>
    {
        overlay.ShowMockup(Samples.Pricing());
        Draw();
        overlay.ShowError("Không đọc được ảnh.");
        ActivateEach((FrameworkElement)overlay.Host.Root, overlay.Layer.Island, overlay.Mockup!.View);
    });

    [Fact]
    public void A_real_editor_window_is_there_when_it_is_said_to_be_and_Alt_F4_ends_it() => OnScreen(overlay =>
    {
        const int close = 0x10;
        var closed = new List<MockupSession>();
        overlay.MockupClosed += closed.Add;
        var opening = overlay.ShowMockupAsync(Samples.Pricing(), [], null);
        Draw();
        Assert.True(opening.Wait(TimeSpan.FromSeconds(5)) && opening.Result);
        var window = WindowTests.Handle(overlay.Mockup!.View);
        Assert.True(IsWindowVisible(window));
        // What Alt+F4 ends in.
        SendMessage(window, close, 0, 0);
        Draw();
        Assert.False(IsWindowVisible(window));
        Assert.False(overlay.IsEditing);
        Assert.Single(closed);
    });

    /// <summary>Two windows of one layer, of which the hindmost counts, and every layer there is.</summary>
    [Fact]
    public void Every_layer_stays_in_its_place_whichever_is_activated() => WindowTests.OnOwnThread(stage =>
    {
        var layers = Enum.GetValues<SurfaceLayer>();
        var all = layers.Concat(layers).Select(l => (Layer: l, Content: new System.Windows.Controls.Border())).ToArray();
        var surfaces = all.Select(a => stage.Create(a.Content, a.Layer)).ToArray();
        foreach (var surface in surfaces) surface.Show(new(-20000, -20000, 60, 60));
        Draw();
        Check();
        foreach (var (_, content) in all)
        {
            SetActiveWindow(WindowTests.Handle(content));
            Check();
            Draw();
            Check();
        }

        void Check()
        {
            foreach (var front in all)
                foreach (var back in all.Where(b => b.Layer < front.Layer))
                    Assert.True(Native.IsInFront(WindowTests.Handle(front.Content), WindowTests.Handle(back.Content)), $"{back.Layer} is in front of {front.Layer}");
        }
    });

    [DllImport("user32")] private static extern nint SetActiveWindow(nint hwnd);
    [DllImport("user32")] private static extern nint GetActiveWindow();
    [DllImport("user32")] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool IsWindowVisible(nint hwnd);

    private const uint NoSize = 1, NoMove = 2, NoSendChanging = 0x400;

    [DllImport("user32", EntryPoint = "SendMessageW")] private static extern nint SendMessage(nint hwnd, int message, nint wParam, nint lParam);
}

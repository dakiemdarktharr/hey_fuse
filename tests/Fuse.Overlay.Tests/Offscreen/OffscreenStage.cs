using System.IO;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Offscreen;

/// <summary>A pretend desktop that never shows a window. Scenes are composed into pictures for tests and for checking by eye.</summary>
internal sealed class OffscreenStage(params MonitorArea[] monitors) : IStage
{
    public static MonitorArea Screen(int width = 1920, int height = 1200, double scale = 1, int x = 0, int y = 0) =>
        new(new(x, y, width, height), new(x, y, width, height - (int)(48 * scale)), scale);

    public List<Surface> Surfaces { get; } = [];
    public IReadOnlyList<MonitorArea> Monitors { get; set; } = monitors.Length > 0 ? monitors : [Screen()];
    public PixelPoint? Cursor { get; set; } = new(900, 600);
    public PixelPoint? WorkingWindow { get; set; }
    public bool MotionEnabled { get; set; }
    public bool IsExplorerInFront { get; set; }
    /// <summary>The monitor a fullscreen game or video fills, if any.</summary>
    public MonitorArea? FullscreenOn { get; set; }
    public bool IsFullscreenInFront(MonitorArea monitor) => FullscreenOn == monitor;
    public bool RefuseFocus { get; set; }
    private readonly List<(IReadOnlyList<Key> Keys, Action<Key> Pressed)> _keys = [];
    private readonly List<Action> _clicks = [];
    /// <summary>Not null while Esc is borrowed.</summary>
    public Action? Escape => Borrowed(Key.Escape);
    public Action? Borrowed(Key key) => _keys.Where(k => k.Keys.Contains(key)).Select(k => (Action)(() => k.Pressed(key))).FirstOrDefault();
    public void ClickElsewhere()
    {
        foreach (var clicked in _clicks.ToArray()) clicked();
    }
    public event Action? DisplayChanged;
    public event Action? SettingsChanged;
    public event Action<string>? Noted;
    public void ChangeSettings() => SettingsChanged?.Invoke();
    public void Note(string line) => Noted?.Invoke(line);

    public void ChangeDisplay(params MonitorArea[] now)
    {
        Monitors = now;
        DisplayChanged?.Invoke();
    }

    /// <summary>Windows will not make a window for this layer, or will not bring it up.</summary>
    public Func<SurfaceLayer, Exception?>? CreateFails { get; set; }
    public Func<SurfaceLayer, Exception?>? ActivateFails { get; set; }

    public ISurface Create(FrameworkElement content, SurfaceLayer layer)
    {
        if (CreateFails?.Invoke(layer) is { } failure) throw failure;
        var surface = new Surface(this, content, layer);
        Surfaces.Add(surface);
        return surface;
    }

    /// <summary>The modifier keys each borrowed key was last also borrowed with.</summary>
    public Dictionary<Key, ModifierKeys> HeldWith { get; } = [];

    /// <summary>Keys, with the modifiers, that another program owns.</summary>
    public HashSet<(Key, ModifierKeys)> TakenElsewhere { get; } = [];

    public IDisposable WatchKeys(IReadOnlyList<Key> keys, Action<Key> pressed, ModifierKeys alsoHeld = ModifierKeys.None, Action<Key, ModifierKeys>? taken = null)
    {
        foreach (var key in keys) HeldWith[key] = alsoHeld;
        foreach (var key in keys)
            foreach (var held in new[] { ModifierKeys.None, alsoHeld }.Distinct())
                if (TakenElsewhere.Contains((key, held))) taken?.Invoke(key, held);
        // As in Windows, a key belongs to whoever took it first.
        var watch = ((IReadOnlyList<Key>)[.. keys.Where(k => Borrowed(k) is null)], pressed);
        _keys.Add(watch);
        return new Release(() => _keys.Remove(watch));
    }

    public IDisposable WatchClicksElsewhere(Action clicked)
    {
        _clicks.Add(clicked);
        return new Release(() => _clicks.Remove(clicked));
    }

    private sealed class Release(Action release) : IDisposable
    {
        public void Dispose() => release();
    }

    public Surface? Visible(SurfaceLayer layer) => Surfaces.FirstOrDefault(s => s.Layer == layer && s.IsVisible);

    /// <summary>What the user would see on this monitor, in physical pixels.</summary>
    public BitmapSource Picture(MonitorArea monitor, Action<DrawingContext, Rect>? background = null, PixelRect? crop = null)
    {
        var area = crop ?? monitor.Bounds;
        var scene = new DrawingVisual();
        using (var dc = scene.RenderOpen())
        {
            dc.PushTransform(new TranslateTransform(monitor.Bounds.X - area.X, monitor.Bounds.Y - area.Y));
            var full = new Rect(0, 0, monitor.Bounds.Width, monitor.Bounds.Height);
            if (background is null) dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xDE, 0xDF, 0xD8)), null, full);
            else background(dc, full);
            foreach (var surface in Surfaces.Where(s => s.IsVisible).OrderBy(s => s.Layer))
            {
                var image = surface.Picture(monitor.Scale);
                dc.DrawImage(image, new Rect(surface.Bounds.X - monitor.Bounds.X, surface.Bounds.Y - monitor.Bounds.Y, image.PixelWidth, image.PixelHeight));
            }
        }
        var picture = new RenderTargetBitmap(area.Width, area.Height, 96, 96, PixelFormats.Pbgra32);
        picture.Render(scene);
        picture.Freeze();
        return picture;
    }

    public static void Save(BitmapSource picture, string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        using var file = File.Create(path);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(picture));
        encoder.Save(file);
    }

    internal sealed class Surface(OffscreenStage stage, FrameworkElement content, SurfaceLayer layer) : ISurface
    {
        public FrameworkElement Content => content;
        public SurfaceLayer Layer => layer;
        public bool IsVisible { get; private set; }
        public bool IsActive { get; private set; }
        public PixelRect Bounds { get; private set; }
        public int Shown { get; private set; }
        public event Action? Deactivated;

        public void Show(PixelRect bounds)
        {
            (Bounds, IsVisible) = (bounds, true);
            Shown++;
            Arrange();
        }

        private void Arrange()
        {
            var scale = Placement.MonitorAt(stage.Monitors, Bounds.Center).Scale;
            var size = new Size(Bounds.Width / scale, Bounds.Height / scale);
            content.Measure(size);
            content.Arrange(new Rect(size));
            content.UpdateLayout();
        }

        public BitmapSource Picture(double scale)
        {
            Arrange();
            var image = new RenderTargetBitmap(Bounds.Width, Bounds.Height, 96 * scale, 96 * scale, PixelFormats.Pbgra32);
            image.Render(content);
            return image;
        }

        public void Hide()
        {
            IsVisible = false;
            Deactivate();
        }

        public bool KeepsAppInFront { get; set; }
        public int Released { get; private set; }

        public void ReleaseFocus()
        {
            Released++;
            Deactivate();
        }

        public bool Activate() => stage.ActivateFails?.Invoke(layer) is { } failure ? throw failure : !stage.RefuseFocus && (IsActive = true);

        public event Action? PutAway;

        /// <summary>The user pressed Alt+F4 on it: the real one hides itself and says so.</summary>
        public void PressAltF4()
        {
            Hide();
            PutAway?.Invoke();
        }

        /// <summary>The user clicked somewhere else.</summary>
        public void Deactivate()
        {
            if (!IsActive) return;
            IsActive = false;
            Deactivated?.Invoke();
        }

        public void Dispose()
        {
            IsVisible = false;
            stage.Surfaces.Remove(this);
        }
    }
}

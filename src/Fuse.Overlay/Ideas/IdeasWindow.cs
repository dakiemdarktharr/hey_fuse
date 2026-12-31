using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media.Imaging;
using System.Windows.Shell;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.Wpf;

namespace Fuse.Overlay.Ideas;

/// <summary>
/// The ideas window. An ordinary window, not one of the see-through surfaces: the browser in it cannot be drawn on one of those, and
/// the user's own windows may lie over it. The sites are opened as the user would open them; Fuse reads nothing from them, and only the
/// picture the user picks leaves this PC, to Claude.
/// </summary>
public sealed class IdeasWindow : IIdeasWindow, IDisposable
{
    private const double Share = .6;

    private readonly Dispatcher _ui = Dispatcher.CurrentDispatcher;
    private readonly string _dataFolder;
    private readonly Action<Uri> _openElsewhere;
    private readonly SitePages _pages = new();
    private Window? _window;
    private IdeasView? _view;
    private WebView2? _web;
    private Task? _starting;
    private bool _isBroken;
    private volatile Box? _bounds;
    private sealed record Box(PixelRect Rect);

    /// <param name="dataFolder">Where the browser keeps cookies and its cache.</param>
    /// <param name="openElsewhere">Opens a page in the user's own browser, for when this one cannot start.</param>
    public IdeasWindow(string dataFolder, Action<Uri> openElsewhere) => (_dataFolder, _openElsewhere) = (dataFolder, openElsewhere);

    public PixelRect? Bounds => _bounds?.Rect;
    public event Action<PageDirection>? Chosen;
    public event Action? Dismissed;
    /// <summary>For the log.</summary>
    public event Action<string>? Noted;

    public void Open(PixelPoint near) => Post(() =>
    {
        if (_window is null) Create(near);
        else _view!.Clear();
        // Windows gives the keyboard only to who has it, such as Fuse's text box; after a spoken wish the window must still not open
        // under the one in front. On top for a moment, it stays the highest ordinary window.
        _window!.Topmost = true;
        _window.Topmost = false;
        _window.Activate();
    });

    public void AddLayout(LayoutIdea idea) => Post(() => _view?.Add(idea));
    public void Search(string query) => Post(() => { _pages.Forget(); _view?.Search(query); });
    public void EndLayouts(string? problem) => Post(() => _view?.EndLayouts(problem));
    public void Close() => Post(Shut);
    public void Pick(PixelRect region) => Post(() => _ = PickAsync(region));

    private void Post(Action action) => _ui.BeginInvoke(action);

    private void Create(PixelPoint near)
    {
        _web = new WebView2 { DefaultBackgroundColor = System.Drawing.Color.Black };
        _view = new IdeasView(_web, Dismiss);
        _view.SiteWanted += site => _ = ShowSiteAsync(site);
        _view.Used += () => _ = UseAsync();
        _view.PictureWanted += TakeColours;
        var window = _window = new Window
        {
            Title = "Fuse", Content = _view, WindowStyle = WindowStyle.None, ResizeMode = ResizeMode.CanResize, Background = System.Windows.Media.Brushes.Black,
            WindowStartupLocation = WindowStartupLocation.Manual, ShowInTaskbar = true, MinWidth = 640, MinHeight = 400,
        };
        // Keeps Windows' own edges for resizing, its shadow and its round corners.
        WindowChrome.SetWindowChrome(window, new WindowChrome { CaptionHeight = 0, ResizeBorderThickness = new(6), GlassFrameThickness = new(1), CornerRadius = new(12) });
        _view.Bar.MouseLeftButtonDown += (_, e) => { if (e.ButtonState == MouseButtonState.Pressed) window.DragMove(); };
        window.PreviewKeyDown += OnKey;
        window.Closed += (_, _) =>
        {
            // From the taskbar or with Alt+F4: nothing was chosen.
            if (_window != window) return;
            Forget();
            Dismissed?.Invoke();
        };
        var handle = new WindowInteropHelper(window).EnsureHandle();
        RoundCorners(handle);
        window.LocationChanged += (_, _) => Measure(handle);
        window.SizeChanged += (_, _) => Measure(handle);
        var place = Place(Placement.MonitorAt(Native.Monitors(), near));
        const uint noZOrder = 4, noActivate = 16;
        Native.SetWindowPos(handle, 0, place.X, place.Y, place.Width, place.Height, noZOrder | noActivate);
        window.Show();
        // Crossing to a monitor with another scale makes WPF resize the window once.
        Native.SetWindowPos(handle, 0, place.X, place.Y, place.Width, place.Height, noZOrder | noActivate);
        Measure(handle);
    }

    /// <summary>Three fifths of the screen each way, in its middle.</summary>
    internal static PixelRect Place(MonitorArea monitor)
    {
        int width = (int)Math.Round(monitor.Bounds.Width * Share), height = (int)Math.Round(monitor.Bounds.Height * Share);
        return new(monitor.Bounds.X + (monitor.Bounds.Width - width) / 2, monitor.Bounds.Y + (monitor.Bounds.Height - height) / 2, width, height);
    }

    private void Measure(nint handle) => _bounds = Native.GetWindowRect(handle, out var rect) ? new(rect.ToPixels()) : null;

    private void OnKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            Dismiss();
        }
        // The browser passes its shortcuts through here too. Pasted words stay with the page's search box.
        else if (e.Key == Key.V && Keyboard.Modifiers == ModifierKeys.Control && PastedPicture() is { } picture)
        {
            e.Handled = true;
            Choose(new(null, picture, IsTheirs: true));
        }
    }

    /// <summary>The colours of the picture just copied, or else of a file the user picks. Only the colours are kept.</summary>
    private void TakeColours()
    {
        if (_view is not { } view || _window is not { } window) return;
        try
        {
            if (PastedPicture() is { } copied)
            {
                Take(BitmapFrame.Create(new MemoryStream(copied), BitmapCreateOptions.None, BitmapCacheOption.OnLoad));
                return;
            }
            var files = new Microsoft.Win32.OpenFileDialog { Filter = Words.Get("LookPictureFiles") + "|*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp" };
            if (files.ShowDialog(window) == true && _view == view) Take(BitmapFrame.Create(new Uri(files.FileName), BitmapCreateOptions.None, BitmapCacheOption.OnLoad));
        }
        catch (Exception e) when (e is IOException or NotSupportedException or UnauthorizedAccessException or FileFormatException or COMException or ArgumentException or OverflowException)
        {
            Noted?.Invoke($"The colours of a picture could not be read: {e.GetType().Name}");
            view.Say(Words.Get("LookPictureBad"));
        }

        void Take(BitmapSource picture)
        {
            if (!view.Look.TakeColours(picture)) view.Say(Words.Get("LookPictureBad"));
        }
    }

    private byte[]? PastedPicture()
    {
        try
        {
            if (Clipboard.ContainsFileDropList() && Clipboard.GetFileDropList().Cast<string>().FirstOrDefault(Pasting.IsPicture) is { } file)
                return Encode(BitmapFrame.Create(new Uri(file), BitmapCreateOptions.None, BitmapCacheOption.OnLoad));
            return Clipboard.ContainsImage() && Clipboard.GetImage() is { } image ? Encode(image) : null;
        }
        catch (Exception e) when (e is ExternalException or IOException or NotSupportedException or UnauthorizedAccessException or FileFormatException)
        {
            Noted?.Invoke($"A pasted picture could not be read: {e.Message}");
            return null;
        }
    }

    private static byte[] Encode(BitmapSource image)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var png = new MemoryStream();
        encoder.Save(png);
        return png.ToArray();
    }

    // ---- The sites

    private async Task ShowSiteAsync(DesignSite site)
    {
        if (_view is not { } view || _web is not { } web) return;
        var address = _pages.Open(site, web.Source, view.Query);
        if (!_isBroken)
        {
            try
            {
                // Another site picked while it starts waits for the same start: the browser refuses a second one.
                if (web.CoreWebView2 is null) await (_starting ??= StartAsync(web));
                if (_web == web && _pages.Current == site) web.CoreWebView2!.Navigate(address.AbsoluteUri);
                return;
            }
            catch (Exception e) when (e is WebView2RuntimeNotFoundException or COMException or UnauthorizedAccessException or IOException or InvalidOperationException)
            {
                // Closed while it was starting.
                if (_web != web || _isBroken && _pages.Current != site) return;
                _isBroken = true;
                Noted?.Invoke($"The browser of the ideas window did not start: {e}");
            }
        }
        _openElsewhere(address);
        view.Say(Words.Get("IdeasNoBrowser", site.Name));
    }

    /// <summary>One browser for every window of Fuse's: two with different options cannot share a folder.</summary>
    internal static Task<CoreWebView2Environment> BrowserAsync(string dataFolder) =>
        // Little room on many system drives; a design page is looked at once.
        CoreWebView2Environment.CreateAsync(null, dataFolder, new CoreWebView2EnvironmentOptions("--disk-cache-size=62914560"));

    internal static void RoundCorners(nint handle)
    {
        var round = 2;
        _ = DwmSetWindowAttribute(handle, 33, ref round, sizeof(int)); // Windows 10 has square corners and refuses
    }

    private async Task StartAsync(WebView2 web)
    {
        await web.EnsureCoreWebView2Async(await BrowserAsync(_dataFolder));
        var core = web.CoreWebView2;
        core.Settings.AreDevToolsEnabled = false;
        core.Settings.AreHostObjectsAllowed = false;
        core.Settings.IsWebMessageEnabled = false;
        core.Settings.IsPasswordAutosaveEnabled = false;
        core.Settings.IsGeneralAutofillEnabled = false;
        core.Settings.IsStatusBarEnabled = false;
        // One window and no side doors: links stay here, nothing is downloaded, and no page gets the camera, the place or other apps.
        core.NewWindowRequested += (_, e) =>
        {
            e.Handled = true;
            if (IsWeb(e.Uri)) core.Navigate(e.Uri);
        };
        core.NavigationStarting += (_, e) => e.Cancel = !IsWeb(e.Uri) && e.Uri != "about:blank";
        core.DownloadStarting += (_, e) => e.Cancel = true;
        core.PermissionRequested += (_, e) => e.State = CoreWebView2PermissionState.Deny;
        core.LaunchingExternalUriScheme += (_, e) => e.Cancel = true;
    }

    internal static bool IsWeb(string address) => Uri.TryCreate(address, UriKind.Absolute, out var uri) && uri.Scheme is "https" or "http";

    // ---- Choosing

    private async Task UseAsync()
    {
        if (_view is not { } view) return;
        if (view.Tab == 0)
        {
            if (view.Chosen is { } layout) Choose(new(layout, null, IsTheirs: false));
            return;
        }
        if (await PageAsync() is { } page) Choose(new(null, page, IsTheirs: false));
    }

    /// <summary>What the page shows, or null with a word to the user.</summary>
    private async Task<byte[]?> PageAsync()
    {
        try
        {
            using var png = new MemoryStream();
            if (_web?.CoreWebView2 is not { } core) throw new InvalidOperationException("The browser is not running.");
            await core.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png, png);
            return png.ToArray();
        }
        catch (Exception e) when (e is COMException or InvalidOperationException)
        {
            Noted?.Invoke($"No picture of the page: {e.Message}");
            _view?.Say(Words.Get("IdeasNoPicture", _pages.Current?.Name ?? ""));
            return null;
        }
    }

    /// <summary>A loop on a layout chooses that layout; a loop on a site's page takes that part of it.</summary>
    private async Task PickAsync(PixelRect region)
    {
        if (_view is not { } view) return;
        if (view.Tab == 0)
        {
            var middle = new Point(region.Center.X, region.Center.Y);
            if (view.Cards.FirstOrDefault(c => c.IsVisible && new Rect(c.PointToScreen(new()), c.PointToScreen(new(c.ActualWidth, c.ActualHeight))).Contains(middle)) is { } card)
                Choose(new(card.Idea, null, IsTheirs: false));
            return;
        }
        var web = (FrameworkElement)view.Web;
        var shown = new Rect(web.PointToScreen(new()), web.PointToScreen(new(web.ActualWidth, web.ActualHeight)));
        if (await PageAsync() is { } page && Part(page, shown, region) is { } part) Choose(new(null, part, IsTheirs: false));
    }

    /// <param name="shown">Where the whole picture is on the screen, in pixels.</param>
    internal static byte[]? Part(byte[] page, Rect shown, PixelRect region)
    {
        var wanted = Rect.Intersect(shown, new(region.X, region.Y, region.Width, region.Height));
        if (wanted.IsEmpty || wanted.Width < 8 || wanted.Height < 8) return null;
        using var stream = new MemoryStream(page);
        var image = BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
        double x = image.PixelWidth / shown.Width, y = image.PixelHeight / shown.Height;
        int left = (int)((wanted.X - shown.X) * x), top = (int)((wanted.Y - shown.Y) * y);
        return Encode(new CroppedBitmap(image, new(left, top, Math.Max(1, Math.Min((int)(wanted.Width * x), image.PixelWidth - left)), Math.Max(1, Math.Min((int)(wanted.Height * y), image.PixelHeight - top)))));
    }

    private void Choose(PageDirection direction)
    {
        if (_view is { } view) direction = direction with { Wishes = view.Look.Wishes };
        Shut();
        Chosen?.Invoke(direction);
    }

    private void Dismiss()
    {
        if (_window is null) return;
        Shut();
        Dismissed?.Invoke();
    }

    private void Shut()
    {
        if (_window is not { } window) return;
        Forget();
        window.Close();
    }

    private void Forget()
    {
        (_window, _view, _starting, _bounds) = (null, null, null, null);
        _pages.Leave();
        _web?.Dispose(); // ends the browser's processes and frees their memory
        _web = null;
    }

    public void Dispose() => Shut();

    [DllImport("dwmapi")] private static extern int DwmSetWindowAttribute(nint hwnd, int attribute, ref int value, int size);
}

/// <summary>Which page each site's tab opens: the one the user left there, or else the site's own search.</summary>
internal sealed class SitePages
{
    private readonly Dictionary<DesignSite, Uri> _last = [];

    public DesignSite? Current { get; private set; }

    /// <param name="shown">What the browser shows now, which belongs to the site before.</param>
    public Uri Open(DesignSite site, Uri? shown, string query)
    {
        if (Current is { } before && shown?.Scheme is "https") _last[before] = shown;
        Current = site;
        return _last.GetValueOrDefault(site) ?? site.For(query);
    }

    /// <summary>The browser is gone.</summary>
    public void Leave() => Current = null;

    /// <summary>Something else is looked for, also in the tab in front.</summary>
    public void Forget()
    {
        _last.Clear();
        Leave();
    }
}

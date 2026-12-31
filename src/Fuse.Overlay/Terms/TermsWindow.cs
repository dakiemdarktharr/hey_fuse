using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Shell;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Ideas;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.Wpf;

namespace Fuse.Overlay.Terms;

/// <summary>
/// The terminology window: every UI, UX and motion term with its name, one line on what it is, and a clip of it in action that plays
/// round and round. One page of Fuse's own, drawn by code, so nothing is downloaded and it works without the internet.
/// </summary>
public sealed class TermsWindow : IDisposable
{
    private readonly Dispatcher _ui = Dispatcher.CurrentDispatcher;
    private readonly string _dataFolder;
    private readonly Action<Uri> _openElsewhere;
    private Window? _window;
    private WebView2? _web;

    /// <param name="dataFolder">The browser's folder, shared with the ideas window so both use one browser.</param>
    /// <param name="openElsewhere">Opens the page in the user's own browser, for when this one cannot start.</param>
    public TermsWindow(string dataFolder, Action<Uri> openElsewhere) => (_dataFolder, _openElsewhere) = (dataFolder, openElsewhere);

    /// <summary>For the check with a real browser.</summary>
    internal WebView2? Web => _web;
    /// <summary>For the log.</summary>
    public event Action<string>? Noted;
    /// <summary>A sentence for the user.</summary>
    public event Action<string>? Failed;

    public void Open(PixelPoint near) => _ui.BeginInvoke(() =>
    {
        if (_window is null) _ = CreateAsync(near);
        else if (_window.WindowState == WindowState.Minimized) _window.WindowState = WindowState.Normal;
        // Without a browser on this PC it is gone again, and the page is open elsewhere.
        if (_window is not { } window) return;
        // On top for a moment, so it does not open under the window in front when Windows keeps the keyboard elsewhere.
        window.Topmost = true;
        window.Topmost = false;
        window.Activate();
    });

    private async Task CreateAsync(PixelPoint near)
    {
        var web = _web = new WebView2 { DefaultBackgroundColor = System.Drawing.Color.Black };
        var window = _window = new Window
        {
            Title = Words.Get("TermsTitle"), Content = web, WindowStyle = WindowStyle.None, ResizeMode = ResizeMode.CanResize, Background = System.Windows.Media.Brushes.Black,
            WindowStartupLocation = WindowStartupLocation.Manual, ShowInTaskbar = true, MinWidth = 420, MinHeight = 360,
        };
        WindowChrome.SetWindowChrome(window, new WindowChrome { CaptionHeight = 0, ResizeBorderThickness = new(6), GlassFrameThickness = new(1), CornerRadius = new(12) });
        // The browser covers the window; without this rim there is no edge left to pull.
        web.Margin = new(4);
        window.Closed += (_, _) => { if (_window == window) Forget(); };
        var handle = new WindowInteropHelper(window).EnsureHandle();
        IdeasWindow.RoundCorners(handle);
        var place = IdeasWindow.Place(Placement.MonitorAt(Native.Monitors(), near));
        const uint noZOrder = 4, noActivate = 16;
        Native.SetWindowPos(handle, 0, place.X, place.Y, place.Width, place.Height, noZOrder | noActivate);
        window.Show();
        // Crossing to a monitor with another scale makes WPF resize the window once.
        Native.SetWindowPos(handle, 0, place.X, place.Y, place.Width, place.Height, noZOrder | noActivate);
        try
        {
            await web.EnsureCoreWebView2Async(await IdeasWindow.BrowserAsync(_dataFolder));
            if (_web != web) return;
            var core = web.CoreWebView2;
            core.Settings.AreDevToolsEnabled = false;
            core.Settings.AreHostObjectsAllowed = false;
            core.Settings.AreDefaultContextMenusEnabled = false;
            core.Settings.IsStatusBarEnabled = false;
            core.Settings.IsZoomControlEnabled = true;
            core.Settings.IsNonClientRegionSupportEnabled = true; // the page's top bar moves the window
            // Only Fuse's own page is ever shown here.
            core.NavigationStarting += (_, e) => e.Cancel = !e.Uri.StartsWith("data:text/html", StringComparison.Ordinal) && e.Uri != "about:blank";
            core.NewWindowRequested += (_, e) => e.Handled = true;
            core.DownloadStarting += (_, e) => e.Cancel = true;
            core.PermissionRequested += (_, e) => e.State = CoreWebView2PermissionState.Deny;
            core.WebMessageReceived += (_, e) => { if (e.TryGetWebMessageAsString() == "close") _ui.BeginInvoke(Shut); };
            core.NavigateToString(Page());
            web.Focus();
        }
        catch (Exception e) when (e is WebView2RuntimeNotFoundException or COMException or UnauthorizedAccessException or IOException or InvalidOperationException)
        {
            // Closed while it was starting.
            if (_web != web) return;
            Noted?.Invoke($"The browser of the terminology window did not start: {e}");
            Shut();
            OpenInBrowser();
        }
    }

    private void OpenInBrowser()
    {
        try
        {
            Directory.CreateDirectory(_dataFolder);
            var file = Path.Combine(_dataFolder, "terminology.html");
            File.WriteAllText(file, Page(), Encoding.UTF8);
            _openElsewhere(new Uri(file));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            Noted?.Invoke($"The terminology page did not open in the browser either: {e}");
            Failed?.Invoke(Words.Get("TermsFailed"));
        }
    }

    /// <summary>The whole page in one piece: its scripts are put in where the page asks for them.</summary>
    internal static string Page() => Read("index.html").Replace("/*SCRIPTS*/",
        string.Join("\n", new[] { "terms.js", "kit.js", "clips-a.js", "clips-b.js", "clips-c.js", "page.js" }.Select(Read)), StringComparison.Ordinal);

    internal static string Read(string file)
    {
        using var stream = typeof(TermsWindow).Assembly.GetManifestResourceStream("terms." + file) ?? throw new InvalidOperationException($"{file} is missing from this build of Fuse.");
        using var reader = new StreamReader(stream, Encoding.UTF8);
        return reader.ReadToEnd();
    }

    private void Shut()
    {
        if (_window is not { } window) return;
        Forget();
        window.Close();
    }

    private void Forget()
    {
        _window = null;
        _web?.Dispose(); // ends the browser's processes and frees their memory
        _web = null;
    }

    public void Dispose() => Shut();
}

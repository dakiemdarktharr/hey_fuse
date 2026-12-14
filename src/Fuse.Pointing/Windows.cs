using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Fuse.Contracts;

namespace Fuse.Pointing;

/// <param name="Owner">The window at the top of its owner chain: the app's main window for a dialog or an open menu.</param>
/// <param name="IsLayered">May have see-through pixels, so its rectangle alone does not say what it hides.</param>
internal sealed record TopWindow(nint Handle, nint Owner, int Process, string Class, string Title, PixelRect Bounds, bool IsLayered);

/// <summary>The windows on screen from top to bottom, without Fuse's own, which are never in a screenshot either.</summary>
internal sealed class WindowStack(IReadOnlyList<TopWindow> windows, Func<PixelPoint, nint> hitTest)
{
    public IReadOnlyList<TopWindow> Windows => windows;

    /// <param name="ignoreProcess">Fuse's process. A test that reads its own windows passes 0.</param>
    public static WindowStack Read(int ignoreProcess)
    {
        var found = new List<TopWindow>();
        Native.EnumWindows((hwnd, _) =>
        {
            if (Native.Describe(hwnd) is { } window && window.Process != ignoreProcess) found.Add(window);
            return true;
        }, 0);
        return new WindowStack(found, Native.RootAt);
    }

    public TopWindow? At(PixelPoint p) => windows.FirstOrDefault(w => Shows(w, p));

    /// <summary>The app's windows on this monitor that belong together: its main window, dialogs and open menus, topmost first.</summary>
    public IReadOnlyList<TopWindow> Family(TopWindow window, PixelRect monitor) =>
        [.. windows.Where(w => w.Process == window.Process && (w.Owner == window.Owner || w.Handle == window.Owner) && Geometry.Intersect(w.Bounds, monitor) is not null)];

    /// <summary>Whether the user sees this window at the point, rather than another one lying over it.</summary>
    public bool IsVisibleAt(TopWindow window, PixelPoint p)
    {
        foreach (var w in windows)
        {
            if (w.Handle == window.Handle) return true;
            if (Shows(w, p)) return false;
        }
        return false;
    }

    /// <summary>Windows itself knows whether a layered window is see-through at a pixel, as click-through overlays are.</summary>
    private bool Shows(TopWindow w, PixelPoint p) => w.Bounds.Contains(p) && (!w.IsLayered || hitTest(p) == w.Handle);
}

internal static class Geometry
{
    public static PixelRect? Intersect(PixelRect a, PixelRect b)
    {
        int x = Math.Max(a.X, b.X), y = Math.Max(a.Y, b.Y);
        int right = Math.Min(a.X + a.Width, b.X + b.Width), bottom = Math.Min(a.Y + a.Height, b.Y + b.Height);
        return right > x && bottom > y ? new(x, y, right - x, bottom - y) : null;
    }

    /// <summary>Pixels between the point and the rectangle; 0 inside it.</summary>
    public static double Distance(PixelRect r, PixelPoint p)
    {
        double dx = Math.Max(0, Math.Max(r.X - p.X, p.X - (r.X + r.Width - 1))), dy = Math.Max(0, Math.Max(r.Y - p.Y, p.Y - (r.Y + r.Height - 1)));
        return Math.Sqrt(dx * dx + dy * dy);
    }
}

internal static class Native
{
    private const int ExLayered = 0x80000, FrameBounds = 9, Cloaked = 14, Root = 2, RootOwner = 3;

    private delegate bool EnumProc(nint hwnd, nint lParam);
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] private struct MonitorInfo { public int Size; public UiaRect Monitor, Work; public uint Flags; }

    [DllImport("user32", EntryPoint = "EnumWindows")] private static extern bool EnumWindowsCore(EnumProc proc, nint lParam);
    [DllImport("user32")] private static extern bool EnumChildWindows(nint parent, EnumProc proc, nint lParam);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] private static extern bool IsIconic(nint hwnd);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
    [DllImport("user32", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(nint hwnd, int index);
    [DllImport("user32")] private static extern nint GetAncestor(nint hwnd, int kind);
    [DllImport("user32")] private static extern nint WindowFromPoint(Point p);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowTextW(nint hwnd, StringBuilder text, int max);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassNameW(nint hwnd, StringBuilder text, int max);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out UiaRect value, int size);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out int value, int size);
    [DllImport("user32")] private static extern nint MonitorFromPoint(Point p, uint flags);
    [DllImport("user32", EntryPoint = "GetMonitorInfoW")] private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("user32")] public static extern nint SetThreadDpiAwarenessContext(nint context);

    public static void EnumWindows(Func<nint, nint, bool> each, nint state) => EnumWindowsCore((h, l) => each(h, l), state);

    /// <summary>The visible child windows in which Chromium and Electron apps show a page.</summary>
    public static IReadOnlyList<nint> PageWindows(nint window)
    {
        var pages = new List<nint>();
        EnumChildWindows(window, (child, _) =>
        {
            if (IsWindowVisible(child) && ClassName(child) == "Chrome_RenderWidgetHostHWND") pages.Add(child);
            return true;
        }, 0);
        return pages;
    }

    private static string ClassName(nint hwnd)
    {
        var text = new StringBuilder(256);
        return GetClassNameW(hwnd, text, text.Capacity) > 0 ? text.ToString() : "";
    }

    /// <summary>Makes this thread see physical pixels whatever the process is set to.</summary>
    public static nint UsePhysicalPixels()
    {
        var previous = SetThreadDpiAwarenessContext(-4);
        return previous != 0 ? previous : throw new InvalidOperationException("Windows refused per-monitor DPI awareness for this thread.");
    }

    public static PixelRect ToPixelRect(UiaRect r) => new(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);

    public static PixelRect MonitorAt(PixelPoint at)
    {
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfo(MonitorFromPoint(new Point { X = at.X, Y = at.Y }, 2), ref info))
            throw new InvalidOperationException($"Windows did not report a monitor at {at}.");
        return ToPixelRect(info.Monitor);
    }

    public static nint RootAt(PixelPoint p) => GetAncestor(WindowFromPoint(new Point { X = p.X, Y = p.Y }), Root);

    /// <summary>Null for windows the user cannot see.</summary>
    public static TopWindow? Describe(nint hwnd)
    {
        if (!IsWindowVisible(hwnd) || IsIconic(hwnd)) return null;
        // Cloaked: on another virtual desktop, or a suspended store app.
        if (DwmGetWindowAttribute(hwnd, Cloaked, out int cloaked, 4) == 0 && cloaked != 0) return null;
        // Unlike GetWindowRect, this leaves out the invisible resize border.
        if (DwmGetWindowAttribute(hwnd, FrameBounds, out UiaRect frame, 16) != 0) return null;
        var bounds = ToPixelRect(frame);
        if (bounds.Width <= 0 || bounds.Height <= 0) return null;
        GetWindowThreadProcessId(hwnd, out var process);
        var text = new StringBuilder(512);
        var title = GetWindowTextW(hwnd, text, text.Capacity) > 0 ? text.ToString() : "";
        return new TopWindow(hwnd, GetAncestor(hwnd, RootOwner), process, ClassName(hwnd), title, bounds, (GetWindowLong(hwnd, -20) & ExLayered) != 0);
    }

    public static string ProcessName(int id)
    {
        try
        {
            using var process = Process.GetProcessById(id);
            return process.ProcessName;
        }
        // It closed since the window was listed.
        catch (Exception e) when (e is ArgumentException or InvalidOperationException) { return ""; }
    }
}

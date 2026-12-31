using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.App;

/// <summary>The few questions the app itself asks Windows. The process is per-monitor DPI aware, so answers are physical pixels.</summary>
internal static class Desktop
{
    public static PixelPoint Cursor()
    {
        GetCursorPos(out var p);
        return new(p.X, p.Y);
    }

    /// <summary>The part of the window the user works in that is on its monitor. Null for the desktop and the taskbar.</summary>
    public static PixelRect? ActiveWindow() => Bounds(ActiveHandle());

    /// <summary>
    /// The window the user works in, or 0 for the desktop, the taskbar and a minimized window. A click in one of Fuse's own panels
    /// puts Fuse in front, and the user still means the window right behind it.
    /// </summary>
    public static nint ActiveHandle()
    {
        var window = GetForegroundWindow();
        if (IsFuse(window)) window = BehindFuse(window);
        return window == 0 || IsDesktop(window) || IsIconic(window) ? 0 : window;
    }

    /// <summary>The window at the top of its owner chain: the app's main window for a dialog, and any other window itself.</summary>
    public static nint MainWindow(nint window)
    {
        const int rootOwner = 3;
        return GetAncestor(window, rootOwner);
    }

    private static bool IsFuse(nint window)
    {
        GetWindowThreadProcessId(window, out var process);
        return process == Environment.ProcessId;
    }

    private static bool IsDesktop(nint window)
    {
        var name = new char[64];
        return window == GetShellWindow() || IsDesktopClass(new(name, 0, GetClassName(window, name, name.Length)));
    }

    /// <summary>The desktop, or a taskbar: each monitor after the first has one of another class.</summary>
    internal static bool IsDesktopClass(string name) => name is "WorkerW" or "Progman" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd";

    private static nint BehindFuse(nint window)
    {
        const uint next = 2;
        const int extendedStyle = -20, topmost = 0x8, toolWindow = 0x80, noActivate = 0x8000000, cloaked = 14;
        while ((window = GetWindow(window, next)) != 0)
        {
            // Passed over: what floats above everything, the taskbar included, helper windows, and windows of another virtual desktop.
            if (!IsWindowVisible(window) || IsIconic(window) || IsFuse(window)
                || (GetWindowLong(window, extendedStyle) & (topmost | toolWindow | noActivate)) != 0
                || DwmGetWindowAttribute(window, cloaked, out int hidden, sizeof(int)) == 0 && hidden != 0) continue;
            return window;
        }
        return 0;
    }

    private static PixelRect? Bounds(nint window)
    {
        if (window == 0) return null;

        // The frame Windows draws; GetWindowRect would add the invisible resize border.
        const int extendedFrameBounds = 9, nearestMonitor = 2;
        if (DwmGetWindowAttribute(window, extendedFrameBounds, out Rect r, Marshal.SizeOf<Rect>()) != 0 && !GetWindowRect(window, out r)) return null;
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfo(MonitorFromWindow(window, nearestMonitor), ref info)) return null;
        int left = Math.Max(r.Left, info.Monitor.Left), top = Math.Max(r.Top, info.Monitor.Top);
        int right = Math.Min(r.Right, info.Monitor.Right), bottom = Math.Min(r.Bottom, info.Monitor.Bottom);
        return right > left && bottom > top ? new(left, top, right - left, bottom - top) : null;
    }

    /// <summary>Process name and title of the window the user works in, or null when there is none.</summary>
    public static (string Process, string Title)? ActiveTitle()
    {
        var window = ActiveHandle();
        if (window == 0) return null;
        GetWindowThreadProcessId(window, out var id);
        var title = new char[512];
        var length = GetWindowText(window, title, title.Length);
        try
        {
            using var process = System.Diagnostics.Process.GetProcessById((int)id);
            return (process.ProcessName, new string(title, 0, length));
        }
        catch (ArgumentException)
        {
            return null; // it closed meanwhile
        }
    }

    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct MonitorInfo { public int Size; public Rect Monitor, Work; public uint Flags; }

    [DllImport("user32")] private static extern bool GetCursorPos(out Point p);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowText(nint window, char[] text, int max);
    [DllImport("user32")] private static extern nint GetShellWindow();
    [DllImport("user32")] private static extern nint GetWindow(nint window, uint which);
    [DllImport("user32")] private static extern nint GetAncestor(nint window, int kind);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint window);
    [DllImport("user32", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(nint window, int index);
    [DllImport("user32")] private static extern bool IsIconic(nint window);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint window, out int process);
    [DllImport("user32", EntryPoint = "GetClassNameW", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint window, [Out] char[] name, int length);
    [DllImport("user32")] private static extern bool GetWindowRect(nint window, out Rect r);
    [DllImport("user32")] private static extern nint MonitorFromWindow(nint window, int flags);
    [DllImport("user32", EntryPoint = "GetMonitorInfoW")] private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint window, int attribute, out Rect value, int size);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint window, int attribute, out int value, int size);
}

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

    /// <summary>The part of the foreground window that is on its monitor. Null for the desktop, the taskbar and Fuse itself.</summary>
    public static PixelRect? ActiveWindow() => Bounds(ActiveHandle());

    /// <summary>The foreground window the user works in, or 0 for the desktop, the taskbar, a minimized window and Fuse itself.</summary>
    public static nint ActiveHandle()
    {
        var window = GetForegroundWindow();
        if (window == 0 || window == GetShellWindow() || IsIconic(window)) return 0;
        GetWindowThreadProcessId(window, out var process);
        if (process == Environment.ProcessId) return 0;
        var name = new char[64];
        return new string(name, 0, GetClassName(window, name, name.Length)) is "WorkerW" or "Progman" or "Shell_TrayWnd" ? 0 : window;
    }

    private static PixelRect? Bounds(nint window)
    {
        if (window == 0) return null;

        // The frame Windows draws; GetWindowRect would add the invisible resize border.
        const int extendedFrameBounds = 9, nearestMonitor = 2;
        if (DwmGetWindowAttribute(window, extendedFrameBounds, out var r, Marshal.SizeOf<Rect>()) != 0 && !GetWindowRect(window, out r)) return null;
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfo(MonitorFromWindow(window, nearestMonitor), ref info)) return null;
        int left = Math.Max(r.Left, info.Monitor.Left), top = Math.Max(r.Top, info.Monitor.Top);
        int right = Math.Min(r.Right, info.Monitor.Right), bottom = Math.Min(r.Bottom, info.Monitor.Bottom);
        return right > left && bottom > top ? new(left, top, right - left, bottom - top) : null;
    }

    /// <summary>The foreground window's process name and title, or null for none or for Fuse itself.</summary>
    public static (string Process, string Title)? ActiveTitle()
    {
        var window = GetForegroundWindow();
        if (window == 0) return null;
        GetWindowThreadProcessId(window, out var id);
        if (id == Environment.ProcessId) return null;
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
    [DllImport("user32")] private static extern bool IsIconic(nint window);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint window, out int process);
    [DllImport("user32", EntryPoint = "GetClassNameW", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint window, [Out] char[] name, int length);
    [DllImport("user32")] private static extern bool GetWindowRect(nint window, out Rect r);
    [DllImport("user32")] private static extern nint MonitorFromWindow(nint window, int flags);
    [DllImport("user32", EntryPoint = "GetMonitorInfoW")] private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint window, int attribute, out Rect value, int size);
}

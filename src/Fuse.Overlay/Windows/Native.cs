using System.ComponentModel;
using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Overlay.Windows;

internal static class Native
{
    public const int GwlExStyle = -20;
    public const nint ExTransparent = 0x20, ExToolWindow = 0x80, ExNoActivate = 0x08000000;
    public const uint SwpNoZOrder = 0x4, SwpNoActivate = 0x10, GwNext = 2;
    public const int WmDisplayChange = 0x7E, WmSettingChange = 0x1A, WmTimeChange = 0x1E, WmHotkey = 0x312, WmWindowPosChanging = 0x46, WmWindowPosChanged = 0x47, WmGetMinMaxInfo = 0x24;
    public const nint Topmost = -1;

    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; public readonly PixelRect ToPixels() => new(Left, Top, Right - Left, Bottom - Top); }
    [StructLayout(LayoutKind.Sequential)] public struct MonitorInfo { public int Size; public Rect Monitor, Work; public uint Flags; }
    [StructLayout(LayoutKind.Sequential)] public struct WindowPos { public nint Hwnd, After; public int X, Y, Width, Height; public uint Flags; }
    [StructLayout(LayoutKind.Sequential)] public struct MinMaxInfo { public Point Reserved, MaxSize, MaxPosition, MinTrackSize, MaxTrackSize; }
    public delegate bool MonitorProc(nint monitor, nint dc, nint rect, nint data);

    [DllImport("user32", SetLastError = true, EntryPoint = "GetWindowLongPtrW")] public static extern nint GetWindowLongPtr(nint hwnd, int index);
    [DllImport("user32", SetLastError = true, EntryPoint = "SetWindowLongPtrW")] public static extern nint SetWindowLongPtr(nint hwnd, int index, nint value);
    [DllImport("user32", SetLastError = true)] public static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int w, int h, uint flags);
    [DllImport("user32", SetLastError = true)] public static extern bool GetWindowRect(nint hwnd, out Rect rect);
    [DllImport("user32", SetLastError = true, EntryPoint = "SetPropW", CharSet = CharSet.Unicode)] public static extern bool SetProp(nint hwnd, string name, nint value);
    [DllImport("user32")] public static extern bool EnumDisplayMonitors(nint dc, nint clip, MonitorProc proc, nint data);
    [DllImport("user32", EntryPoint = "GetMonitorInfoW")] public static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("shcore")] public static extern int GetDpiForMonitor(nint monitor, int type, out uint x, out uint y);
    [DllImport("user32")] public static extern nint GetThreadDpiAwarenessContext();
    [DllImport("user32")] public static extern nint SetThreadDpiAwarenessContext(nint context);
    [DllImport("user32")] public static extern bool AreDpiAwarenessContextsEqual(nint a, nint b);
    [DllImport("user32", SetLastError = true)] public static extern bool GetCursorPos(out Point point);
    [DllImport("user32")] public static extern nint GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetForegroundWindow(nint hwnd);
    [DllImport("user32")] public static extern bool IsWindow(nint hwnd);
    [DllImport("user32")] public static extern nint GetWindow(nint hwnd, uint command);
    [DllImport("user32")] private static extern bool IsIconic(nint hwnd);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out int value, int size);
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
    [DllImport("user32")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32")] public static extern uint GetCurrentThreadId();
    [DllImport("user32", SetLastError = true)] public static extern bool RegisterHotKey(nint hwnd, int id, uint modifiers, uint key);
    [DllImport("user32")] public static extern bool UnregisterHotKey(nint hwnd, int id);
    [DllImport("user32")] public static extern short GetAsyncKeyState(int key);
    [DllImport("user32")] public static extern nint WindowFromPoint(Point point);
    [DllImport("user32", EntryPoint = "GetClassNameW", CharSet = CharSet.Unicode)] public static extern int GetClassName(nint hwnd, [Out] char[] name, int count);

    public static List<MonitorArea> Monitors()
    {
        var monitors = new List<MonitorArea>();
        EnumDisplayMonitors(0, 0, (monitor, _, _, _) =>
        {
            var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
            // A monitor unplugged during the listing is simply not there any more.
            // Nor is one whose scale cannot be read any more: it is being unplugged or switched off.
            if (!GetMonitorInfo(monitor, ref info) || GetDpiForMonitor(monitor, 0, out var dpi, out uint _) != 0) return true;
            monitors.Add(new(info.Monitor.ToPixels(), info.Work.ToPixels(), dpi / 96.0));
            return true;
        }, 0);
        return monitors;
    }

    /// <summary>Not somewhere on a screen at all, though it may be in front: minimized, when Windows keeps it far off the top left, or on another virtual desktop.</summary>
    public static bool IsAway(nint hwnd)
    {
        const int cloaked = 14;
        return IsIconic(hwnd) || DwmGetWindowAttribute(hwnd, cloaked, out var why, sizeof(int)) == 0 && why != 0;
    }

    /// <summary>Null when this desktop is not the one taking input: the lock screen, a UAC prompt, another desktop.</summary>
    public static PixelPoint? Cursor() => GetCursorPos(out var p) ? new(p.X, p.Y) : null;

    /// <summary>Whether the first of two windows is somewhere in front of the second.</summary>
    public static bool IsInFront(nint hwnd, nint of)
    {
        for (var at = GetWindow(hwnd, GwNext); at != 0; at = GetWindow(at, GwNext))
            if (at == of) return true;
        return false;
    }

    public static string ClassName(nint hwnd)
    {
        var name = new char[128];
        return new string(name, 0, GetClassName(hwnd, name, name.Length));
    }
}

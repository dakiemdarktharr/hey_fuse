using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Core;

internal static class Native
{
    public const int WhKeyboardLl = 13, WhMouseLl = 14;
    public const int WmQuit = 0x0012, WmApp = 0x8000, WmTimer = 0x0113, WmMouseMove = 0x0200, WmLButtonDown = 0x0201, WmLButtonUp = 0x0202;
    public const int LlkhfExtended = 0x01, LlkhfUp = 0x80;
    public const int WmRButtonDown = 0x0204, WmMButtonDown = 0x0207, WmMouseWheel = 0x020A, WmXButtonDown = 0x020B, WmMouseHWheel = 0x020E;
    public const uint KeyEventExtended = 0x0001, KeyEventUp = 0x0002;
    public const int SmSwapButton = 23;
    public const uint MouseEventLeftDown = 0x0002, MouseEventRightDown = 0x0008, MouseEventMiddleDown = 0x0020, MouseEventXDown = 0x0080,
        MouseEventWheel = 0x0800, MouseEventHWheel = 0x1000;
    public const uint EventSystemDesktopSwitch = 0x0020;
    public const uint WdaExcludeFromCapture = 0x11;
    public const uint SrcCopy = 0x00CC0020;

    public delegate nint HookProc(int code, nint wParam, nint lParam);
    public delegate void WinEventProc(nint hook, uint ev, nint hwnd, int objectId, int childId, uint thread, uint time);
    public delegate bool EnumWindowsProc(nint hwnd, nint lParam);

    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Msg { public nint Hwnd; public int Message; public nint WParam, LParam; public uint Time; public Point Pt; }
    [StructLayout(LayoutKind.Sequential)] public struct KeyboardHookData { public int Vk, Scan, Flags, Time; public nint ExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct MouseHookData { public Point Pt; public int Data, Flags, Time; public nint ExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct MonitorInfo { public int Size; public Rect Monitor, Work; public uint Flags; }
    [StructLayout(LayoutKind.Sequential)] public struct LastInput { public int Size; public int Time; }
    [StructLayout(LayoutKind.Sequential)] public struct KeyboardInput { public ushort Vk, Scan; public uint Flags, Time; public nint ExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct MouseInput { public int Dx, Dy, Data; public uint Flags, Time; public nint ExtraInfo; }

    /// <summary>INPUT on 64-bit Windows: the union starts at 8 and is as large as MOUSEINPUT.</summary>
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    public struct Input
    {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public KeyboardInput Key;
        [FieldOffset(8)] public MouseInput Mouse;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct BitmapInfo
    {
        public int Size, Width, Height;
        public short Planes, BitCount;
        public int Compression, SizeImage, XPelsPerMeter, YPelsPerMeter, ClrUsed, ClrImportant, Colors;
    }

    [DllImport("user32", SetLastError = true, EntryPoint = "SetWindowsHookExW")] public static extern nint SetWindowsHookEx(int id, HookProc proc, nint module, uint thread);
    [DllImport("user32")] public static extern bool UnhookWindowsHookEx(nint hook);
    [DllImport("user32")] public static extern nint CallNextHookEx(nint hook, int code, nint wParam, nint lParam);
    [DllImport("user32")] public static extern nint SetWinEventHook(uint min, uint max, nint module, WinEventProc proc, uint process, uint thread, uint flags);
    [DllImport("user32")] public static extern bool UnhookWinEvent(nint hook);
    [DllImport("user32", EntryPoint = "GetMessageW")] public static extern int GetMessage(out Msg msg, nint hwnd, uint min, uint max);
    [DllImport("user32", EntryPoint = "DispatchMessageW")] public static extern nint DispatchMessage(in Msg msg);
    [DllImport("user32", EntryPoint = "PostThreadMessageW")] public static extern bool PostThreadMessage(uint thread, int message, nint wParam, nint lParam);
    [DllImport("kernel32")] public static extern uint GetCurrentThreadId();
    [DllImport("kernel32", EntryPoint = "GetModuleHandleW", CharSet = CharSet.Unicode)] public static extern nint GetModuleHandle(string? name);
    [DllImport("user32")] public static extern nint SetTimer(nint hwnd, nint id, uint ms, nint proc);
    [DllImport("user32")] public static extern bool KillTimer(nint hwnd, nint id);
    [DllImport("user32")] public static extern short GetAsyncKeyState(int vk);
    [DllImport("user32")] public static extern bool GetLastInputInfo(ref LastInput info);
    [DllImport("user32", SetLastError = true)] public static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32")] public static extern bool GetCursorPos(out Point point);
    [DllImport("user32")] public static extern nint SetThreadDpiAwarenessContext(nint context);
    [DllImport("user32")] public static extern nint GetWindowDpiAwarenessContext(nint hwnd);
    [DllImport("user32")] public static extern nint MonitorFromPoint(Point point, uint flags);
    [DllImport("user32", EntryPoint = "GetMonitorInfoW")] public static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("user32")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32")] public static extern bool EnumWindows(EnumWindowsProc proc, nint lParam);
    [DllImport("user32", EntryPoint = "FindWindowExW")] public static extern nint FindWindowEx(nint parent, nint after, nint className, nint title);
    [DllImport("user32")] public static extern bool EnumDesktopWindows(nint desktop, EnumWindowsProc proc, nint lParam);
    [DllImport("user32")] public static extern nint GetThreadDesktop(uint thread);
    [DllImport("user32")] public static extern nint OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32")] public static extern bool CloseDesktop(nint desktop);
    [DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "GetUserObjectInformationW")]
    public static extern bool GetUserObjectInformation(nint handle, int index, char[] info, int length, out int needed);
    [DllImport("user32", EntryPoint = "GetWindowLongPtrW")] public static extern nint GetWindowLongPtr(nint hwnd, int index);
    [DllImport("user32")] public static extern nint GetWindow(nint hwnd, uint command);
    [DllImport("user32")] public static extern bool IsWindow(nint hwnd);
    [DllImport("user32")] public static extern bool IsIconic(nint hwnd);
    [DllImport("user32")] public static extern bool IsHungAppWindow(nint hwnd);
    [DllImport("user32")] public static extern nint GetForegroundWindow();
    [DllImport("kernel32", SetLastError = true)] public static extern nint OpenProcess(uint access, bool inherit, int process);
    [DllImport("kernel32")] public static extern bool CloseHandle(nint handle);
    [DllImport("advapi32", SetLastError = true)] public static extern bool OpenProcessToken(nint process, uint access, out nint token);
    [DllImport("advapi32", SetLastError = true)] public static extern bool GetTokenInformation(nint token, int kind, nint info, int length, out int needed);
    [DllImport("advapi32")] public static extern nint GetSidSubAuthorityCount(nint sid);
    [DllImport("advapi32")] public static extern nint GetSidSubAuthority(nint sid, uint index);
    [DllImport("user32")] public static extern bool GetWindowRect(nint hwnd, out Rect rect);
    [DllImport("user32")] public static extern nint MonitorFromWindow(nint hwnd, uint flags);
    [DllImport("user32", SetLastError = true)] public static extern bool PrintWindow(nint hwnd, nint dc, uint flags);
    [DllImport("dwmapi")] public static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out Rect value, int size);
    [DllImport("dwmapi")] public static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out int value, int size);
    [DllImport("user32")] public static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
    [DllImport("user32", SetLastError = true)] public static extern bool GetWindowDisplayAffinity(nint hwnd, out uint affinity);
    [DllImport("user32", SetLastError = true)] public static extern bool SetWindowDisplayAffinity(nint hwnd, uint affinity);
    [DllImport("dwmapi")] public static extern int DwmFlush();
    [DllImport("user32")] public static extern nint GetDC(nint hwnd);
    [DllImport("user32")] public static extern int ReleaseDC(nint hwnd, nint dc);
    [DllImport("gdi32", SetLastError = true)] public static extern nint CreateCompatibleDC(nint dc);
    [DllImport("gdi32")] public static extern bool DeleteDC(nint dc);
    [DllImport("gdi32", SetLastError = true)] public static extern nint CreateDIBSection(nint dc, in BitmapInfo info, uint usage, out nint bits, nint section, uint offset);
    [DllImport("gdi32")] public static extern nint SelectObject(nint dc, nint obj);
    [DllImport("gdi32")] public static extern bool DeleteObject(nint obj);
    [DllImport("gdi32", SetLastError = true)] public static extern bool BitBlt(nint dc, int x, int y, int w, int h, nint source, int sx, int sy, uint op);

    /// <summary>Makes this thread see physical pixels whatever the process is set to. Returns the previous setting.</summary>
    public static nint UsePhysicalPixels()
    {
        var previous = SetThreadDpiAwarenessContext(-4);
        return previous != 0 ? previous : throw new InvalidOperationException("Windows refused per-monitor DPI awareness for this thread.");
    }

    /// <summary>The monitor containing the point, or the nearest one. Needs <see cref="UsePhysicalPixels"/>.</summary>
    public static PixelRect MonitorAt(PixelPoint at)
    {
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfo(MonitorFromPoint(new Point { X = at.X, Y = at.Y }, 2), ref info))
            throw new InvalidOperationException($"Windows did not report a monitor at {at}.");
        var m = info.Monitor;
        return new(m.Left, m.Top, m.Right - m.Left, m.Bottom - m.Top);
    }

    /// <summary>The rectangle around all monitors. Needs <see cref="UsePhysicalPixels"/>.</summary>
    public static PixelRect Desktop() => new(GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79));
}

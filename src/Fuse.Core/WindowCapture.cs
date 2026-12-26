using System.ComponentModel;
using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>A window could not be captured on its own. The message is fit for the user.</summary>
public sealed class WindowCaptureException(string message, Exception? inner = null) : Exception(message, inner);

/// <summary>What kept a window from being captured, so the user is told what to do about it.</summary>
internal enum CaptureObstacle { ClosedOrMinimized, OffScreen, Hidden, Covered, Unknown }

/// <summary>Another top-level window above the target, as Windows stacks them.</summary>
internal readonly record struct WindowAbove(nint Handle, PixelRect Bounds, bool Visible, bool Minimized, bool Cloaked, bool IsFuse, bool OwnedByTarget);

/// <summary>
/// Captures one window without whatever lies on top of it. A screen copy of the window's rectangle would also take any other
/// window over it, such as a private chat, and send it on; so when anything covers the window, its own pixels are used.
/// </summary>
internal static class WindowCapture
{
    private const int ExtendedFrameBounds = 9, Cloaked = 14, SystemBackdropType = 38, TransientBackdrop = 3, ExStyle = -20, Layered = 0x80000;
    private const uint Owner = 4, NearestMonitor = 2, RenderFullContent = 2;

    /// <summary>The part of the window's frame that is on its monitor, in screen pixels. Null when it is gone, minimized or on no monitor.</summary>
    public static PixelRect? VisibleBounds(nint window)
    {
        if (!Native.IsWindow(window) || Native.IsIconic(window) || Bounds(window) is not { } frame) return null;
        var info = new Native.MonitorInfo { Size = Marshal.SizeOf<Native.MonitorInfo>() };
        if (!Native.GetMonitorInfo(Native.MonitorFromWindow(window, NearestMonitor), ref info)) return null;
        var m = info.Monitor;
        return Intersect(frame, new(m.Left, m.Top, m.Right - m.Left, m.Bottom - m.Top));
    }

    /// <summary>
    /// Why a capture of the window failed, looked up after it did. What is true of the window itself comes before what lies over it.
    /// </summary>
    public static CaptureObstacle Obstacle(nint window, int ownProcess)
    {
        if (!Native.IsWindow(window) || Native.IsIconic(window) || Bounds(window) is null) return CaptureObstacle.ClosedOrMinimized;
        if (!Native.IsWindowVisible(window) || IsCloaked(window)) return CaptureObstacle.Hidden;
        if (VisibleBounds(window) is not { } visible) return CaptureObstacle.OffScreen;
        try
        {
            return IsCovered(window, visible, ownProcess) ? CaptureObstacle.Covered : CaptureObstacle.Unknown;
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException)
        {
            return CaptureObstacle.Unknown;
        }
    }

    /// <summary>The frame Windows draws; the window rectangle would add the invisible resize border.</summary>
    private static PixelRect? Bounds(nint window)
    {
        if (Native.DwmGetWindowAttribute(window, ExtendedFrameBounds, out Native.Rect r, Marshal.SizeOf<Native.Rect>()) != 0
            && !Native.GetWindowRect(window, out r)) return null;
        return r.Right > r.Left && r.Bottom > r.Top ? new(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top) : null;
    }

    internal static PixelRect? Intersect(PixelRect a, PixelRect b)
    {
        int left = Math.Max(a.X, b.X), top = Math.Max(a.Y, b.Y);
        int right = Math.Min(a.X + a.Width, b.X + b.Width), bottom = Math.Min(a.Y + a.Height, b.Y + b.Height);
        return right > left && bottom > top ? new(left, top, right - left, bottom - top) : null;
    }

    /// <summary>
    /// Whether anything that would show in a screen copy lies over the visible part. Fuse's own windows do not count, since
    /// captures leave them out, and neither do the window's own dialogs and menus. Anything unsure counts as covering.
    /// </summary>
    internal static bool IsCovered(PixelRect visible, IEnumerable<WindowAbove> above) => above.Any(w =>
        w.Visible && !w.Minimized && !w.Cloaked && !w.IsFuse && !w.OwnedByTarget && Intersect(w.Bounds, visible) is not null);

    /// <param name="ownProcess">Fuse's process, whose windows captures leave out.</param>
    public static bool IsCovered(nint window, PixelRect visible, int ownProcess) =>
        // When Windows cannot say what is above, something may be.
        Above(window, ownProcess) is not { } above || IsCovered(visible, above);

    /// <summary>
    /// Whether a screen copy of the visible part would show this window and nothing else. Not when anything lies over it,
    /// nor when what is behind it can show through (a layered window, or an acrylic backdrop), nor when it is hidden, cloaked
    /// or on another desktop than the one on screen, since the screen would then show something else in its place.
    /// </summary>
    public static bool ScreenShowsOnlyIt(nint window, PixelRect visible, int ownProcess) =>
        Native.IsWindowVisible(window) && !IsCloaked(window) && !ShowsThrough(window) && OnInputDesktop(window)
        && !IsCovered(window, visible, ownProcess);

    private static bool IsCloaked(nint window) => Native.DwmGetWindowAttribute(window, Cloaked, out int how, sizeof(int)) == 0 && how != 0;

    internal static bool ShowsThrough(nint window) =>
        (Native.GetWindowLongPtr(window, ExStyle) & Layered) != 0
        || Native.DwmGetWindowAttribute(window, SystemBackdropType, out int backdrop, sizeof(int)) == 0 && backdrop == TransientBackdrop;

    /// <summary>False also when the input desktop can't be opened, such as while a UAC prompt is up.</summary>
    internal static bool OnInputDesktop(nint window)
    {
        var input = Native.OpenInputDesktop(0, false, 0x0001);
        if (input == 0) return false;
        try
        {
            return Name(input) is { } name && name == Name(Native.GetThreadDesktop(Native.GetWindowThreadProcessId(window, out _)));
        }
        finally
        {
            Native.CloseDesktop(input);
        }
    }

    private static string? Name(nint desktop)
    {
        var text = new char[256];
        return desktop != 0 && Native.GetUserObjectInformation(desktop, 2, text, text.Length * 2, out var bytes)
            ? new string(text, 0, Math.Max(0, bytes / 2 - 1)) : null;
    }

    /// <summary>The top-level windows over the target on its own desktop, topmost first. Null when they would not stand still to be counted.</summary>
    internal static List<WindowAbove>? Above(nint target, int ownProcess)
    {
        var desktop = Native.GetThreadDesktop(Native.GetWindowThreadProcessId(target, out _));
        var listed = new List<nint>();
        Native.EnumWindowsProc each = (hwnd, _) =>
        {
            listed.Add(hwnd);
            return true;
        };
        if (!(desktop != 0 ? Native.EnumDesktopWindows(desktop, each, 0) : Native.EnumWindows(each, 0))) throw new Win32Exception();
        GC.KeepAlive(each);
        var place = listed.IndexOf(target);
        if (place < 0) throw new InvalidOperationException("The window is not among the windows on its desktop.");
        if (UnlistedInFront(target, desktop, [.. listed]) is not { } unlisted) return null;
        return [.. unlisted.Concat(listed.Take(place)).Select(hwnd =>
        {
            Native.GetWindowThreadProcessId(hwnd, out var process);
            return new WindowAbove(hwnd, Bounds(hwnd) ?? default, Native.IsWindowVisible(hwnd), Native.IsIconic(hwnd), IsCloaked(hwnd),
                process == ownProcess, IsOwnedBy(hwnd, target));
        })];
    }

    /// <summary>
    /// The windows in front of the target that Windows does not list for ordinary programs: notifications, Start, search and the like.
    /// Only looked for on this thread's own desktop; Windows has no way to ask about another. Null when the windows kept changing places,
    /// so that nobody can say what is in front.
    /// </summary>
    internal static List<nint>? UnlistedInFront(nint target, nint desktop, HashSet<nint> listed)
    {
        if (Name(Native.GetThreadDesktop(Native.GetCurrentThreadId())) is not { } own || own != Name(desktop)) return [];
        // The order can change under the walk, so it must not be able to go on for ever. One that ends before the target has not seen all.
        for (var walk = 0; walk < 4; walk++)
        {
            var unlisted = new List<nint>();
            var at = Native.FindWindowEx(0, 0, 0, 0);
            for (var i = 0; i < 20_000 && at != 0; i++, at = Native.FindWindowEx(0, at, 0, 0))
            {
                if (at == target) return unlisted;
                if (!listed.Contains(at)) unlisted.Add(at);
            }
        }
        return null;
    }

    private static bool IsOwnedBy(nint hwnd, nint target)
    {
        for (var owner = Native.GetWindow(hwnd, Owner); owner != 0; owner = Native.GetWindow(owner, Owner))
            if (owner == target) return true;
        return false;
    }

    /// <summary>
    /// The window's own pixels inside <paramref name="visible"/>, as the window draws them, whatever covers it.
    /// Needs <see cref="Native.UsePhysicalPixels"/>.
    /// </summary>
    /// <exception cref="Win32Exception">Windows could not render the window.</exception>
    /// <exception cref="InvalidOperationException">The window came out empty.</exception>
    /// <exception cref="TimeoutException">The window is not answering.</exception>
    public static byte[] OwnPixels(nint window, PixelRect visible, TimeSpan patience, CancellationToken ct)
    {
        if (Native.IsHungAppWindow(window)) throw new TimeoutException("The window is not responding.");
        if (!Native.GetWindowRect(window, out var r)) throw new Win32Exception();
        var whole = new PixelRect(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);
        var pixels = WithPatience(() => RenderAtItsOwnScale(window, whole), patience, ct);
        var cut = Crop(pixels, whole, visible);
        return IsBlank(cut) ? throw new InvalidOperationException("The window rendered nothing.") : cut;
    }

    /// <summary>
    /// Runs work that waits on another program's window on a thread of its own, since nothing can interrupt that wait. When the
    /// window does not answer in time the thread is left behind; it frees what it holds once the window answers or closes.
    /// </summary>
    private static T WithPatience<T>(Func<T> work, TimeSpan patience, CancellationToken ct)
    {
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        new Thread(() =>
        {
            try
            {
                done.SetResult(work());
            }
            catch (Exception e)
            {
                done.SetException(e);
            }
        }) { IsBackground = true, Name = "Fuse window capture" }.Start();
        // Waits without throwing the work's own exception, which GetResult then throws as it was.
        if (WaitHandle.WaitAny([((IAsyncResult)done.Task).AsyncWaitHandle, ct.WaitHandle], patience) != 0)
        {
            _ = done.Task.ContinueWith(t => t.Exception, TaskContinuationOptions.OnlyOnFaulted);
            ct.ThrowIfCancellationRequested();
            throw new TimeoutException($"The window did not draw itself within {patience.TotalSeconds:0.#} s.");
        }
        return done.Task.GetAwaiter().GetResult();
    }

    /// <summary>
    /// Windows enlarges a window whose app does not know about the monitor's scale, but the app still draws at its own smaller
    /// size, and so does PrintWindow. Such a window is drawn at that size and then enlarged, as on the screen.
    /// </summary>
    private static byte[] RenderAtItsOwnScale(nint window, PixelRect whole)
    {
        var previous = Native.SetThreadDpiAwarenessContext(Native.GetWindowDpiAwarenessContext(window));
        if (previous == 0) throw new InvalidOperationException("The window's DPI awareness could not be read.");
        try
        {
            if (!Native.GetWindowRect(window, out var r)) throw new Win32Exception();
            int width = r.Right - r.Left, height = r.Bottom - r.Top;
            if (width <= 0 || height <= 0) throw new InvalidOperationException("The window has no size.");
            return Stretch(Render(window, width, height), width, height, whole.Width, whole.Height);
        }
        finally
        {
            Native.SetThreadDpiAwarenessContext(previous);
        }
    }

    /// <summary>Resizes 32-bit pixels, blending neighbours. The same size gives the same pixels back.</summary>
    internal static byte[] Stretch(byte[] pixels, int width, int height, int toWidth, int toHeight)
    {
        if ((width, height) == (toWidth, toHeight)) return pixels;
        var result = new byte[toWidth * toHeight * 4];
        for (var y = 0; y < toHeight; y++)
        {
            var (top, bottom, down) = Between(y, height, toHeight);
            for (var x = 0; x < toWidth; x++)
            {
                var (left, right, across) = Between(x, width, toWidth);
                for (var c = 0; c < 4; c++)
                {
                    var upper = pixels[(top * width + left) * 4 + c] * (1 - across) + pixels[(top * width + right) * 4 + c] * across;
                    var lower = pixels[(bottom * width + left) * 4 + c] * (1 - across) + pixels[(bottom * width + right) * 4 + c] * across;
                    result[(y * toWidth + x) * 4 + c] = (byte)Math.Round(upper * (1 - down) + lower * down);
                }
            }
        }
        return result;

        // The two source pixels around the middle of a target pixel, and how far it is towards the second.
        static (int First, int Second, double Share) Between(int at, int from, int to)
        {
            var exact = Math.Clamp((at + .5) * from / to - .5, 0, from - 1);
            var first = (int)exact;
            return (first, Math.Min(first + 1, from - 1), exact - first);
        }
    }

    private static byte[] Render(nint window, int width, int height)
    {
        nint screen = Native.GetDC(0), memory = 0, bitmap = 0, old = 0;
        try
        {
            memory = Native.CreateCompatibleDC(screen);
            if (memory == 0) throw new Win32Exception();
            var info = new Native.BitmapInfo { Size = 40, Width = width, Height = -height, Planes = 1, BitCount = 32 };
            bitmap = Native.CreateDIBSection(memory, info, 0, out var bits, 0, 0);
            if (bitmap == 0) throw new Win32Exception();
            old = Native.SelectObject(memory, bitmap);
            // Full content takes DirectX and browser windows from the compositor, not only what GDI draws.
            if (!Native.PrintWindow(window, memory, RenderFullContent)) throw new Win32Exception();
            var pixels = new byte[width * height * 4];
            Marshal.Copy(bits, pixels, 0, pixels.Length);
            return pixels;
        }
        finally
        {
            if (old != 0) Native.SelectObject(memory, old);
            if (bitmap != 0) Native.DeleteObject(bitmap);
            if (memory != 0) Native.DeleteDC(memory);
            if (screen != 0) Native.ReleaseDC(0, screen);
        }
    }

    /// <summary>Cuts <paramref name="part"/> (screen pixels) out of 32-bit pixels covering <paramref name="whole"/>.</summary>
    internal static byte[] Crop(byte[] pixels, PixelRect whole, PixelRect part)
    {
        if (Intersect(whole, part) != part) throw new ArgumentOutOfRangeException(nameof(part), part, $"Not inside {whole}.");
        var cut = new byte[part.Width * part.Height * 4];
        for (var row = 0; row < part.Height; row++)
            Buffer.BlockCopy(pixels, ((part.Y - whole.Y + row) * whole.Width + part.X - whole.X) * 4, cut, row * part.Width * 4, part.Width * 4);
        return cut;
    }

    /// <summary>A window that cannot be rendered comes out all black; a real window has at least a frame or a title.</summary>
    internal static bool IsBlank(byte[] pixels)
    {
        for (var i = 0; i < pixels.Length; i += 4)
            if ((pixels[i] | pixels[i + 1] | pixels[i + 2]) != 0) return false;
        return true;
    }
}

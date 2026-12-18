using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>Captures the desktop in physical pixels. Saves a copy only when the user turned that on.</summary>
public sealed class ScreenCapture(ISettingsStore settings) : IScreenCapture
{
    private readonly SemaphoreSlim _capturing = new(1, 1);
    private int _saveFailing;

    /// <summary>
    /// A copy could not be saved: a plain message for the user, and the cause for the log. The capture itself still succeeds.
    /// Raised once until a copy is saved again, so a full disk does not repeat it on every capture. Raised on the capture thread.
    /// </summary>
    public event Action<string, Exception>? SaveFailed;

    /// <summary>The process whose windows never count as covering a window. Tests that own the windows they capture change it.</summary>
    internal int OwnProcess { get; init; } = Environment.ProcessId;

    /// <summary>How long a window may take to draw itself before the capture gives up on it.</summary>
    internal TimeSpan Patience { get; init; } = TimeSpan.FromSeconds(5);

    /// <summary>Where copies go when the user has not chosen a folder.</summary>
    public static string DefaultFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyPictures), "Fuse");

    public Task<Screenshot> CaptureMonitorAsync(PixelPoint at, CancellationToken ct = default) => CaptureAsync(() => Screen(Native.MonitorAt(at)), ct);

    /// <summary>Parts of the region outside every monitor are left out; <see cref="Screenshot.ScreenBounds"/> says what was captured.</summary>
    public Task<Screenshot> CaptureRegionAsync(PixelRect region, CancellationToken ct = default) => CaptureAsync(() => Screen(Clip(region, Native.Desktop())), ct);

    /// <summary>
    /// Captures one window and nothing else: the part of its frame on its monitor, which <see cref="Screenshot.ScreenBounds"/>
    /// gives, so points map to the screen as for any capture. When no other window lies over it this is a screen copy, exactly
    /// what the user sees. When another window covers any of it, or what is behind it could show through, the window's own
    /// pixels are rendered instead, so another window never ends up in the image. Fuse's own windows are left out either way.
    /// </summary>
    /// <exception cref="WindowCaptureException">The window is gone, is not responding, or is covered and could not be rendered
    /// on its own. Never replaced by a screen copy. The message is fit for the user.</exception>
    public Task<Screenshot> CaptureWindowAsync(nint window, CancellationToken ct = default) => CaptureAsync(() =>
    {
        if (WindowCapture.VisibleBounds(window) is not { } visible) throw Failed(null);
        try
        {
            if (!WindowCapture.ScreenShowsOnlyIt(window, visible, OwnProcess)) return Own();
            var copy = Screen(visible);
            // Something may have come over it while copying, such as a notification.
            return WindowCapture.ScreenShowsOnlyIt(window, visible, OwnProcess) ? copy : Own();
        }
        catch (TimeoutException e)
        {
            throw new WindowCaptureException(Say(
                "Cửa sổ này đang không phản hồi nên Fuse không chụp được, và chưa gửi gì đi. Đợi ứng dụng đó chạy lại bình thường rồi thử lại.",
                "This window is not responding, so Fuse couldn't capture it and nothing was sent. Wait until that app works again, then try again."), e);
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException or ArgumentException)
        {
            throw Failed(e);
        }

        WindowCaptureException Failed(Exception? e) => new(MessageFor(WindowCapture.Obstacle(window, OwnProcess)), e);
        (PixelRect, byte[]) Own() => (visible, WindowCapture.OwnPixels(window, visible, Patience, ct));
    }, ct);

    private string MessageFor(CaptureObstacle obstacle) => obstacle switch
    {
        CaptureObstacle.ClosedOrMinimized => Say("Cửa sổ đã đóng hoặc thu nhỏ trước khi Fuse kịp chụp. Mở lại cửa sổ rồi thử lại.",
            "The window closed or was minimized before Fuse could capture it. Open it again and try again."),
        CaptureObstacle.OffScreen => Say("Cửa sổ này nằm ngoài mọi màn hình nên Fuse không chụp được. Kéo nó vào màn hình rồi thử lại.",
            "This window is outside every screen, so Fuse couldn't capture it. Move it onto a screen, then try again."),
        CaptureObstacle.Hidden => Say("Cửa sổ này đang ẩn hoặc ở màn hình ảo khác nên Fuse không chụp được, và chưa gửi gì đi. Chuyển sang cửa sổ đó rồi thử lại.",
            "This window is hidden or on another virtual desktop, so Fuse couldn't capture it and nothing was sent. Switch to it, then try again."),
        CaptureObstacle.Covered => Say(
            "Có cửa sổ khác đang đè lên cửa sổ này và Fuse không chụp riêng được nó, nên chưa gửi gì đi. Thu nhỏ hoặc kéo cửa sổ kia ra chỗ khác rồi thử lại.",
            "Another window is over this one and Fuse couldn't capture it on its own, so nothing was sent. Minimize or move the other window, then try again."),
        _ => Say("Fuse không chụp được cửa sổ này nên chưa gửi gì đi. Hãy khoanh vùng cần xem thay vì chụp cả cửa sổ.",
            "Fuse couldn't capture this window, so nothing was sent. Circle the part you want looked at instead."),
    };

    private string Say(string vietnamese, string english) => settings.Current.Language == UiLanguage.English ? english : vietnamese;

    private static (PixelRect, byte[]) Screen(PixelRect area) => (area, CopyWithoutFuse(area));

    internal static PixelRect Clip(PixelRect region, PixelRect desktop)
    {
        int left = Math.Max(region.X, desktop.X), top = Math.Max(region.Y, desktop.Y);
        int right = Math.Min(region.X + region.Width, desktop.X + desktop.Width), bottom = Math.Min(region.Y + region.Height, desktop.Y + desktop.Height);
        return right > left && bottom > top
            ? new(left, top, right - left, bottom - top)
            : throw new ArgumentOutOfRangeException(nameof(region), region, "The region is not on any monitor.");
    }

    private async Task<Screenshot> CaptureAsync(Func<(PixelRect Area, byte[] Pixels)> take, CancellationToken ct)
    {
        await _capturing.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            return await Task.Run(() => Capture(take, ct), ct).ConfigureAwait(false);
        }
        finally
        {
            _capturing.Release();
        }
    }

    private Screenshot Capture(Func<(PixelRect Area, byte[] Pixels)> take, CancellationToken ct)
    {
        PixelRect area;
        byte[] pixels;
        var previousDpi = Native.UsePhysicalPixels();
        try
        {
            (area, pixels) = take();
        }
        finally
        {
            Native.SetThreadDpiAwarenessContext(previousDpi);
        }
        ct.ThrowIfCancellationRequested();
        var (width, height) = ImageSizing.Fit(area.Width, area.Height);
        var png = ImageSizing.EncodePng(pixels, area.Width, area.Height, width, height);
        SaveIfEnabled(png);
        return new Screenshot(png, width, height, area);
    }

    /// <summary>Saving the copy is a side matter: it never fails the capture.</summary>
    internal void SaveIfEnabled(byte[] png)
    {
        var current = settings.Current;
        if (!current.SaveScreenshots) return;
        var folder = current.ScreenshotFolder ?? DefaultFolder;
        try
        {
            Directory.CreateDirectory(folder);
            File.WriteAllBytes(Path.Combine(folder, $"Fuse {DateTime.Now:yyyy-MM-dd HH-mm-ss-fff}.png"), png);
            _saveFailing = 0;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            if (Interlocked.Exchange(ref _saveFailing, 1) == 1) return;
            SaveFailed?.Invoke(current.Language == UiLanguage.English
                ? $"Could not save the screenshot to {folder}: {e.Message} Your question was still sent."
                : $"Không lưu được ảnh chụp vào {folder}: {e.Message} Câu hỏi vẫn được gửi.", e);
        }
    }

    /// <summary>Hides this process's windows only while copying, so the user can still record or share Fuse itself.</summary>
    private static byte[] CopyWithoutFuse(PixelRect area)
    {
        var changed = new List<(nint Hwnd, uint Affinity)>();
        try
        {
            foreach (var hwnd in OwnVisibleWindows())
            {
                if (Native.GetWindowDisplayAffinity(hwnd, out var affinity) && affinity == Native.WdaExcludeFromCapture) continue;
                if (Native.SetWindowDisplayAffinity(hwnd, Native.WdaExcludeFromCapture)) changed.Add((hwnd, affinity));
                // A window that closed meanwhile is fine; one still on screen would end up in the image.
                else if (Marshal.GetLastPInvokeError() is var error && Native.IsWindowVisible(hwnd)) throw new Win32Exception(error);
            }
            if (changed.Count > 0)
            {
                // The first flush may only finish a frame composed before the change.
                Marshal.ThrowExceptionForHR(Native.DwmFlush());
                Marshal.ThrowExceptionForHR(Native.DwmFlush());
            }
            return CopyPixels(area);
        }
        finally
        {
            foreach (var (hwnd, affinity) in changed) Native.SetWindowDisplayAffinity(hwnd, affinity);
        }
    }

    private static List<nint> OwnVisibleWindows()
    {
        var windows = new List<nint>();
        Native.EnumWindows((hwnd, _) =>
        {
            Native.GetWindowThreadProcessId(hwnd, out var process);
            if (process == Environment.ProcessId && Native.IsWindowVisible(hwnd)) windows.Add(hwnd);
            return true;
        }, 0);
        return windows;
    }

    private static byte[] CopyPixels(PixelRect area)
    {
        nint screen = Native.GetDC(0), memory = 0, bitmap = 0, old = 0;
        try
        {
            memory = Native.CreateCompatibleDC(screen);
            if (memory == 0) throw new Win32Exception();
            // Negative height: rows from top to bottom.
            var info = new Native.BitmapInfo { Size = 40, Width = area.Width, Height = -area.Height, Planes = 1, BitCount = 32 };
            bitmap = Native.CreateDIBSection(memory, info, 0, out var bits, 0, 0);
            if (bitmap == 0) throw new Win32Exception();
            old = Native.SelectObject(memory, bitmap);
            if (!Native.BitBlt(memory, 0, 0, area.Width, area.Height, screen, area.X, area.Y, Native.SrcCopy)) throw new Win32Exception();
            var pixels = new byte[area.Width * area.Height * 4];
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
}

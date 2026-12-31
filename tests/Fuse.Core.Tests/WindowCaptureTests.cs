using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Core.Tests;

public class WindowCaptureTests
{
    private static readonly PixelRect Visible = new(100, 100, 400, 300);

    private static WindowAbove Over(PixelRect bounds, bool visible = true, bool minimized = false, bool cloaked = false, bool fuse = false, bool owned = false) =>
        new(1, bounds, visible, minimized, cloaked, fuse, owned);

    [Fact]
    public void A_window_on_top_that_overlaps_covers()
    {
        Assert.True(WindowCapture.IsCovered(Visible, [Over(new(450, 350, 300, 300))]));
        Assert.False(WindowCapture.IsCovered(Visible, [Over(new(500, 100, 300, 300))])); // touches the edge only
        Assert.False(WindowCapture.IsCovered(Visible, []));
    }

    [Fact]
    public void Hidden_minimized_cloaked_Fuse_and_owned_windows_do_not_cover()
    {
        var all = new PixelRect(0, 0, 1920, 1080);
        Assert.False(WindowCapture.IsCovered(Visible,
            [Over(all, visible: false), Over(all, minimized: true), Over(all, cloaked: true), Over(all, fuse: true), Over(all, owned: true)]));
        Assert.True(WindowCapture.IsCovered(Visible, [Over(all, cloaked: true), Over(all)]));
    }

    [Fact]
    public void Crop_takes_the_visible_part_out_of_the_whole_window()
    {
        // A maximized window reaches past its monitor by its invisible border.
        var whole = new PixelRect(-8, -8, 6, 4);
        var pixels = new byte[6 * 4 * 4];
        for (var i = 0; i < 24; i++) pixels[i * 4] = (byte)i;
        var cut = WindowCapture.Crop(pixels, whole, new(-6, -7, 3, 2));
        Assert.Equal([8, 9, 10, 14, 15, 16], Enumerable.Range(0, 6).Select(i => (int)cut[i * 4]));
        Assert.Throws<ArgumentOutOfRangeException>(() => WindowCapture.Crop(pixels, whole, new(-6, -7, 30, 2)));
    }

    [Fact]
    public void An_all_black_render_counts_as_failed()
    {
        Assert.True(WindowCapture.IsBlank(new byte[16]));
        Assert.False(WindowCapture.IsBlank([0, 0, 0, 255, 0, 1, 0, 255]));
    }

    [Fact]
    public void Stretching_fills_the_whole_target_and_keeps_places()
    {
        // Left half red, right half blue, at 100%; the screen shows the window at 150%.
        var pixels = new byte[40 * 20 * 4];
        for (var y = 0; y < 20; y++)
            for (var x = 0; x < 40; x++) pixels[(y * 40 + x) * 4 + (x < 20 ? 2 : 0)] = 255;
        var big = WindowCapture.Stretch(pixels, 40, 20, 60, 30);
        Assert.Equal(60 * 30 * 4, big.Length);
        foreach (var y in new[] { 0, 15, 29 })
        {
            Assert.Equal((0, 255), At(big, 60, 0, y));
            Assert.Equal((0, 255), At(big, 60, 28, y));
            Assert.Equal((255, 0), At(big, 60, 31, y));
            Assert.Equal((255, 0), At(big, 60, 59, y));
        }
        Assert.Same(pixels, WindowCapture.Stretch(pixels, 40, 20, 40, 20));

        static (int Blue, int Red) At(byte[] p, int width, int x, int y) => (p[(y * width + x) * 4], p[(y * width + x) * 4 + 2]);
    }

    /// <summary>On a monitor at 100% this only shows that such a window still renders; above that it covers the scaling too.</summary>
    [Fact]
    public async Task A_window_that_ignores_the_monitors_scale_fills_its_capture()
    {
        using var desktop = new HiddenDesktop();
        var target = desktop.Window(Visible, Red, dpiContext: -1);
        await desktop.Ready();
        var shot = await new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse }.CaptureWindowAsync(target);
        Assert.Equal(shot.Width * shot.Height, Count(shot.Png).Red);
    }

    [Fact]
    public async Task A_frozen_window_fails_in_time_and_later_captures_still_work()
    {
        using var desktop = new HiddenDesktop();
        using var other = new HiddenDesktop();
        var frozen = desktop.Window(Visible, Red);
        var fine = other.Window(Visible, Red);
        await desktop.Ready();
        await other.Ready();
        var capture = new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse, Patience = TimeSpan.FromSeconds(1) };
        using (desktop.Freeze())
        {
            var e = await Assert.ThrowsAsync<WindowCaptureException>(() => capture.CaptureWindowAsync(frozen).WaitAsync(TimeSpan.FromSeconds(20)));
            Assert.Contains("not responding", e.Message);
            Assert.IsType<TimeoutException>(e.InnerException);

            using var cancel = new CancellationTokenSource(100);
            var patient = new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse, Patience = TimeSpan.FromMinutes(1) };
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => patient.CaptureWindowAsync(frozen, cancel.Token).WaitAsync(TimeSpan.FromSeconds(20)));

            var shot = await capture.CaptureWindowAsync(fine).WaitAsync(TimeSpan.FromSeconds(20));
            Assert.Equal(Visible.Width * Visible.Height, Count(shot.Png).Red);
        }
        var later = await capture.CaptureWindowAsync(frozen).WaitAsync(TimeSpan.FromSeconds(20));
        Assert.Equal(Visible.Width * Visible.Height, Count(later.Png).Red);
    }

    /// <summary>A window that is never met among the others, as when they keep changing places: nobody can say what is in front of it.</summary>
    [Fact]
    public void A_look_over_the_windows_that_does_not_reach_the_target_says_so()
    {
        const uint child = 5;
        var desktop = Native.GetThreadDesktop(Native.GetCurrentThreadId());
        nint inside = 0;
        for (var at = Native.FindWindowEx(0, 0, 0, 0); at != 0 && inside == 0; at = Native.FindWindowEx(0, at, 0, 0)) inside = Native.GetWindow(at, child);
        Assert.NotEqual(0, inside);
        Assert.Null(WindowCapture.UnlistedInFront(inside, desktop, []));
    }

    /// <summary>
    /// Real windows on a desktop of their own, so nothing shows on the user's screen: a red one and a blue one partly over it.
    /// Only the covered path runs here; a screen copy would read the user's own desktop.
    /// </summary>
    [Fact]
    public async Task A_covered_window_is_captured_without_the_window_over_it()
    {
        using var desktop = new HiddenDesktop();
        var target = desktop.Window(Visible, Red);
        // Raising an owned window raises its owner too, so the other app's window comes last.
        desktop.Window(new(150, 150, 100, 100), Blue, owner: target);
        desktop.Window(new(300, 200, 400, 300), Blue);
        await desktop.Ready();

        // Checked first: an uncovered window would be copied from the screen, which here is the user's own desktop.
        Assert.True(WindowCapture.IsCovered(target, Visible, NotFuse), string.Join("\n", WindowCapture.Above(target, NotFuse) ?? []));
        var shot = await new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse }.CaptureWindowAsync(target);

        Assert.Equal(Visible, shot.ScreenBounds);
        var (red, blue) = Count(shot.Png);
        Assert.Equal(0, blue);
        Assert.Equal(Visible.Width * Visible.Height, red);
    }

    [Fact]
    public async Task A_window_not_on_the_screen_is_rendered_on_its_own_even_when_uncovered()
    {
        using var desktop = new HiddenDesktop();
        var target = desktop.Window(Visible, Red);
        await desktop.Ready();

        Assert.False(WindowCapture.IsCovered(target, Visible, NotFuse));
        // A screen copy would show the user's desktop in its place.
        Assert.False(WindowCapture.OnInputDesktop(target));
        Assert.False(WindowCapture.ScreenShowsOnlyIt(target, Visible, NotFuse));
        var shot = await new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse }.CaptureWindowAsync(target);
        Assert.Equal(Visible.Width * Visible.Height, Count(shot.Png).Red);
    }

    /// <summary>Reads only the desktop's name, never what is on it.</summary>
    [Fact]
    public void A_window_on_the_users_screen_is_on_the_input_desktop()
    {
        var taskbar = FindWindowW("Shell_TrayWnd", null);
        Assert.NotEqual(0, taskbar);
        Assert.True(WindowCapture.OnInputDesktop(taskbar));
    }

    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint FindWindowW(string type, string? title);

    [Fact]
    public async Task A_layered_window_counts_as_showing_what_is_behind_it()
    {
        using var desktop = new HiddenDesktop();
        var plain = desktop.Window(Visible, Red);
        var layered = desktop.Window(new(600, 100, 100, 100), Red, exStyle: 0x80000);
        await desktop.Ready();
        Assert.False(WindowCapture.ShowsThrough(plain));
        Assert.True(WindowCapture.ShowsThrough(layered));
    }

    [Fact]
    public async Task Only_the_windows_own_dialogs_over_it_leave_it_uncovered()
    {
        using var desktop = new HiddenDesktop();
        var target = desktop.Window(Visible, Red);
        desktop.Window(new(150, 150, 100, 100), Blue, owner: target);
        desktop.Window(new(600, 100, 100, 100), Blue);
        await desktop.Ready();
        Assert.False(WindowCapture.IsCovered(target, Visible, NotFuse), string.Join("\n", WindowCapture.Above(target, NotFuse) ?? []));
    }

    [Fact]
    public async Task A_closed_window_fails_with_a_plain_message()
    {
        nint gone;
        using (var desktop = new HiddenDesktop())
        {
            gone = desktop.Window(Visible, Red);
            await desktop.Ready();
        }
        var e = await Assert.ThrowsAsync<WindowCaptureException>(() =>
            new ScreenCapture(new TestSettings()).CaptureWindowAsync(gone));
        Assert.Contains("closed", e.Message);
    }

    [Fact]
    public async Task A_failed_capture_says_what_is_really_in_the_way()
    {
        using var desktop = new HiddenDesktop();
        var offScreen = desktop.Window(new(-30000, -30000, 200, 200), Red);
        var hidden = desktop.Window(Visible, Black);
        desktop.Hide(hidden);
        var blank = desktop.Window(new(100, 500, 200, 200), Black);
        var covered = desktop.Window(new(600, 500, 200, 200), Black);
        desktop.Window(new(650, 550, 200, 200), Blue);
        await desktop.Ready();

        // All but the first draw only black, which counts as a failed capture.
        Assert.Contains("outside every screen", await Message(offScreen));
        Assert.Contains("hidden or on another virtual desktop", await Message(hidden));
        Assert.Contains("open what it shows in another window", await Message(blank));
        Assert.Contains("Another window is over", await Message(covered));

        static async Task<string> Message(nint window) => (await Assert.ThrowsAsync<WindowCaptureException>(() =>
            new ScreenCapture(new TestSettings()) { OwnProcess = NotFuse }.CaptureWindowAsync(window))).Message;
    }

    private const uint Red = 0x0000FF, Blue = 0xFF0000, Black = 0;
    /// <summary>The test owns these windows; Fuse would be another process.</summary>
    private const int NotFuse = -1;

    private static (int Red, int Blue) Count(byte[] png)
    {
        var frame = BitmapDecoder.Create(new MemoryStream(png), BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames[0];
        var bgra = new FormatConvertedBitmap(frame, PixelFormats.Bgra32, null, 0);
        var pixels = new byte[bgra.PixelWidth * bgra.PixelHeight * 4];
        bgra.CopyPixels(pixels, bgra.PixelWidth * 4, 0);
        int red = 0, blue = 0;
        for (var i = 0; i < pixels.Length; i += 4)
        {
            if (pixels[i + 2] > 200 && pixels[i] < 50) red++;
            if (pixels[i] > 200 && pixels[i + 2] < 50) blue++;
        }
        return (red, blue);
    }

    private sealed class TestSettings() : ISettingsStore
    {
        public FuseSettings Current { get; } = new();
        public event Action<FuseSettings>? Changed { add { } remove { } }
        public Task SaveAsync(FuseSettings settings, CancellationToken ct = default) => Task.CompletedTask;
    }

    /// <summary>A desktop the user never sees, with a thread that owns plain coloured windows and pumps their messages.</summary>
    private sealed class HiddenDesktop : IDisposable
    {
        private const uint WsPopup = 0x80000000, WsVisible = 0x10000000, WmQuit = 0x12, WmApp = 0x8000;
        private readonly nint _desktop;
        private readonly Thread _thread;
        private readonly BlockingQueue _work = new();
        private readonly WndProc _proc = (h, m, w, l) => DefWindowProcW(h, m, w, l);
        private uint _threadId;
        private readonly TaskCompletionSource _started = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public HiddenDesktop()
        {
            _desktop = CreateDesktopW("fuse-test-" + Guid.NewGuid().ToString("N"), 0, 0, 0, 0x10000000 /* GENERIC_ALL */, 0);
            if (_desktop == 0) throw new Win32Exception();
            _thread = new Thread(Run) { IsBackground = true };
            _thread.Start();
            _started.Task.Wait();
        }

        public nint Window(PixelRect at, uint color, nint owner = 0, uint exStyle = 0, nint dpiContext = -4) => _work.Call(() =>
        {
            SetThreadDpiAwarenessContext(dpiContext);
            var name = "FuseTest" + Guid.NewGuid().ToString("N");
            var type = new WndClass { Size = Marshal.SizeOf<WndClass>(), Proc = Marshal.GetFunctionPointerForDelegate(_proc), Background = CreateSolidBrush(color), Name = name };
            if (RegisterClassExW(ref type) == 0) throw new Win32Exception();
            var hwnd = CreateWindowExW(exStyle, name, "", WsPopup | WsVisible, at.X, at.Y, at.Width, at.Height, owner, 0, 0, 0);
            if (hwnd == 0) throw new Win32Exception();
            // Each new window goes on top of the ones before it.
            if (!SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)) throw new Win32Exception();
            return hwnd;
        }, this);

        public void Hide(nint window) => _work.Call(() =>
        {
            ShowWindow(window, 0);
            return 0;
        }, this);

        /// <summary>Stops the windows' thread from answering until disposed.</summary>
        public IDisposable Freeze()
        {
            var thaw = new ManualResetEventSlim();
            var frozen = new ManualResetEventSlim();
            _work.Post(() =>
            {
                frozen.Set();
                thaw.Wait();
                return 0;
            }, this);
            frozen.Wait();
            return new Thaw(thaw);
        }

        private sealed class Thaw(ManualResetEventSlim signal) : IDisposable
        {
            public void Dispose() => signal.Set();
        }

        /// <summary>Lets the windows paint once.</summary>
        public async Task Ready()
        {
            _work.Call(() => 0, this);
            await Task.Delay(200);
        }

        private void Run()
        {
            if (!SetThreadDesktop(_desktop))
            {
                _started.SetException(new Win32Exception());
                return;
            }
            _threadId = GetCurrentThreadId();
            PeekMessageW(out _, 0, 0, 0, 0); // creates the message queue
            _started.SetResult();
            while (GetMessageW(out var msg, 0, 0, 0) > 0)
            {
                if (msg.Message == WmApp) _work.RunOne();
                else
                {
                    TranslateMessage(msg);
                    DispatchMessageW(msg);
                }
            }
        }

        internal void Wake() => PostThreadMessageW(_threadId, WmApp, 0, 0);

        public void Dispose()
        {
            PostThreadMessageW(_threadId, WmQuit, 0, 0);
            _thread.Join();
            CloseDesktop(_desktop);
        }

        private sealed class BlockingQueue
        {
            private Func<nint>? _job;
            private TaskCompletionSource<nint>? _done;

            public nint Call(Func<nint> job, HiddenDesktop owner) => Post(job, owner).GetAwaiter().GetResult();

            public Task<nint> Post(Func<nint> job, HiddenDesktop owner)
            {
                var done = new TaskCompletionSource<nint>(TaskCreationOptions.RunContinuationsAsynchronously);
                lock (this) (_job, _done) = (job, done);
                owner.Wake();
                return done.Task;
            }

            public void RunOne()
            {
                Func<nint>? job;
                TaskCompletionSource<nint>? done;
                lock (this) (job, done) = (_job, _done);
                if (job is null || done is null) return;
                try { done.SetResult(job()); }
                catch (Exception e) { done.SetException(e); }
            }
        }

        private delegate nint WndProc(nint hwnd, uint message, nint wParam, nint lParam);

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct WndClass
        {
            public int Size;
            public uint Style;
            public nint Proc;
            public int ClassExtra, WindowExtra;
            public nint Instance, Icon, Cursor, Background;
            public string? Menu;
            public string Name;
            public nint SmallIcon;
        }

        [StructLayout(LayoutKind.Sequential)] private struct Msg { public nint Hwnd; public uint Message; public nint WParam, LParam; public uint Time; public int X, Y; }

        [DllImport("user32", SetLastError = true, CharSet = CharSet.Unicode)] private static extern nint CreateDesktopW(string name, nint device, nint mode, uint flags, uint access, nint security);
        [DllImport("user32")] private static extern bool ShowWindow(nint hwnd, int command);
        [DllImport("user32")] private static extern nint SetThreadDpiAwarenessContext(nint context);
        [DllImport("user32")] private static extern bool CloseDesktop(nint desktop);
        [DllImport("user32", SetLastError = true)] private static extern bool SetThreadDesktop(nint desktop);
        [DllImport("user32", SetLastError = true, CharSet = CharSet.Unicode)] private static extern ushort RegisterClassExW(ref WndClass type);
        [DllImport("user32", SetLastError = true, CharSet = CharSet.Unicode)] private static extern nint CreateWindowExW(uint exStyle, string type, string title, uint style, int x, int y, int w, int h, nint parent, nint menu, nint instance, nint param);
        [DllImport("user32")] private static extern nint DefWindowProcW(nint hwnd, uint message, nint wParam, nint lParam);
        [DllImport("user32")] private static extern int GetMessageW(out Msg msg, nint hwnd, uint min, uint max);
        [DllImport("user32")] private static extern bool PeekMessageW(out Msg msg, nint hwnd, uint min, uint max, uint remove);
        [DllImport("user32")] private static extern bool TranslateMessage(in Msg msg);
        [DllImport("user32")] private static extern nint DispatchMessageW(in Msg msg);
        [DllImport("user32")] private static extern bool PostThreadMessageW(uint thread, uint message, nint wParam, nint lParam);
        [DllImport("kernel32")] private static extern uint GetCurrentThreadId();
        [DllImport("gdi32")] private static extern nint CreateSolidBrush(uint color);
        [DllImport("user32", SetLastError = true)] private static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int w, int h, uint flags);
    }
}

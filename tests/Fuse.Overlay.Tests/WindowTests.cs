using System.Windows.Controls;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>Real windows, placed far outside every monitor so nothing appears in front of the user.</summary>
public class WindowTests
{
    internal static void OnOwnThread(Action<WindowStage> test)
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            Native.SetThreadDpiAwarenessContext(-4);
            try
            {
                using var stage = new WindowStage();
                test(stage);
            }
            catch (Exception e)
            {
                failure = e;
            }
            Dispatcher.CurrentDispatcher.InvokeShutdown();
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        Assert.True(thread.Join(TimeSpan.FromSeconds(20)));
        if (failure is not null) throw new InvalidOperationException("The window test failed.", failure);
    }

    internal static nint Handle(System.Windows.Media.Visual content) => ((System.Windows.Interop.HwndSource)System.Windows.PresentationSource.FromVisual(content)!).Handle;

    [Fact]
    public void Windows_land_on_exact_pixels_without_taking_focus() => OnOwnThread(stage =>
    {
        Assert.NotEmpty(stage.Monitors);
        Assert.All(stage.Monitors, m => Assert.InRange(m.Scale, 1, 5));
        foreach (var layer in Enum.GetValues<SurfaceLayer>())
        {
            var content = new Border();
            using var surface = stage.Create(content, layer);
            foreach (var bounds in new PixelRect[] { new(-20000, -20000, 173, 91), new(-21003, -20007, 500, 333) })
            {
                surface.Show(bounds);
                Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
                Assert.True(Native.GetWindowRect(Handle(content), out var now));
                Assert.Equal(bounds, now.ToPixels());
            }
            var style = Native.GetWindowLongPtr(Handle(content), Native.GwlExStyle);
            Assert.NotEqual(0, style & Native.ExToolWindow);
            // Drawings let clicks through; panels and Tia take them.
            Assert.Equal(layer is SurfaceLayer.Canvas or SurfaceLayer.Glow, (style & Native.ExTransparent) != 0);
            Assert.False(surface.IsActive);
            Assert.NotEqual(Handle(content), Native.GetForegroundWindow());
            surface.Hide();
            Assert.False(surface.IsVisible);
            surface.Show(new(-20000, -20000, 10, 10));
            Assert.True(surface.IsVisible);
        }
    });

    [Fact]
    public void A_window_closed_from_outside_is_hidden_and_says_so_once() => OnOwnThread(stage =>
    {
        const int close = 0x10;
        var content = new Border();
        using var surface = stage.Create(content, SurfaceLayer.Board);
        var putAway = 0;
        surface.PutAway += () => putAway++;
        surface.Show(new(-20000, -20000, 50, 50));
        // What Alt+F4 ends in.
        SendMessage(Handle(content), close, 0, 0);
        Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        Assert.False(surface.IsVisible);
        Assert.Equal(1, putAway);
        // Hidden by Fuse itself, there is nothing to say.
        surface.Show(new(-20000, -20000, 50, 50));
        surface.Hide();
        Assert.Equal(1, putAway);
    });

    [Fact]
    public void A_window_Windows_will_not_place_is_logged_once_and_tried_again_without_an_error() => OnOwnThread(stage =>
    {
        var notes = new List<string>();
        stage.Noted += notes.Add;
        var content = new Border();
        using var surface = stage.Create(content, SurfaceLayer.Tia);
        var real = stage.Move;
        var asked = 0;
        stage.Move = (_, _, _, _) =>
        {
            asked++;
            return 5;
        };
        surface.Show(new(-20000, -20000, 50, 50));
        for (var i = 0; i < 10; i++) surface.Show(new(-20000 + i, -20000, 50, 50));
        Assert.Contains("Tia", Assert.Single(notes));
        var before = asked;
        Pump(TimeSpan.FromSeconds(1.5));
        Assert.True(asked > before, "It is not tried again.");
        // The trouble is over: it goes where it was last wanted, and later trouble is said again.
        stage.Move = real;
        Pump(TimeSpan.FromSeconds(1.5));
        Assert.True(Native.GetWindowRect(Handle(content), out var now));
        Assert.Equal(new PixelRect(-19991, -20000, 50, 50), now.ToPixels());
        Assert.Single(notes);
        stage.Move = (_, _, _, _) => 5;
        surface.Show(new(-20000, -20000, 60, 50));
        Assert.Equal(2, notes.Count);
    });

    /// <summary>The panel's window reaches above the screen's edge and down to its bottom, which is more than Windows lets a window have by itself.</summary>
    [Fact]
    public void A_window_may_be_larger_than_every_screen_and_its_content_fills_it() => OnOwnThread(stage =>
    {
        var notes = new List<string>();
        stage.Noted += notes.Add;
        int width = stage.Monitors.Max(m => m.Bounds.X + m.Bounds.Width) - stage.Monitors.Min(m => m.Bounds.X) + 700;
        int height = stage.Monitors.Max(m => m.Bounds.Y + m.Bounds.Height) - stage.Monitors.Min(m => m.Bounds.Y) + 500;
        foreach (var layer in Enum.GetValues<SurfaceLayer>())
        {
            var content = new Border();
            using var surface = stage.Create(content, layer);
            foreach (var bounds in new PixelRect[] { new(-20000, -20000, 401, height), new(-20000, -20000, width, height + 1) })
            {
                surface.Show(bounds);
                Pump(TimeSpan.FromMilliseconds(100));
                Assert.True(Native.GetWindowRect(Handle(content), out var now));
                Assert.Equal(bounds, now.ToPixels());
                var scale = System.Windows.PresentationSource.FromVisual(content)!.CompositionTarget!.TransformToDevice.M11;
                Assert.Equal(bounds.Height, content.ActualHeight * scale, 1.0);
                Assert.Equal(bounds.Width, content.ActualWidth * scale, 1.0);
            }
        }
        Assert.Empty(notes);
    });

    [Fact]
    public void A_place_Windows_keeps_changing_is_left_after_a_second_try() => OnOwnThread(stage =>
    {
        var notes = new List<string>();
        stage.Noted += notes.Add;
        var content = new Border();
        using var surface = stage.Create(content, SurfaceLayer.Panel);
        var real = stage.Move;
        var asked = 0;
        // Taken without an error, and cut to 100 high, as Windows does with a window too tall for it.
        stage.Move = (hwnd, after, at, flags) =>
        {
            asked++;
            return real(hwnd, after, at with { Height = Math.Min(at.Height, 100) }, flags);
        };
        PixelRect tall = new(-20000, -20000, 50, 300);
        surface.Show(tall);
        Assert.Contains("Panel", Assert.Single(notes));
        Pump(TimeSpan.FromSeconds(1.5));
        Assert.Equal(2, notes.Count);
        var settled = asked;
        Pump(TimeSpan.FromSeconds(2.5));
        surface.Show(tall);
        Assert.Equal(settled, asked);
        Assert.Equal(2, notes.Count);
        // Another place is another matter.
        surface.Show(tall with { Height = 80 });
        Assert.True(Native.GetWindowRect(Handle(content), out var now));
        Assert.Equal(tall with { Height = 80 }, now.ToPixels());
        Assert.Equal(2, notes.Count);
    });

    internal static void Pump(TimeSpan time)
    {
        var frame = new DispatcherFrame();
        var timer = new DispatcherTimer(DispatcherPriority.Background) { Interval = time };
        timer.Tick += (_, _) => frame.Continue = false;
        timer.Start();
        Dispatcher.PushFrame(frame);
        timer.Stop();
    }

    [Fact]
    public void A_minimized_window_is_nowhere_on_the_screens() => OnOwnThread(_ =>
    {
        // Made minimized and never shown, so the user sees nothing of it.
        const int minimized = 0x20000000;
        System.Windows.Interop.HwndSource New(int style) => new(new System.Windows.Interop.HwndSourceParameters("Fuse test") { WindowStyle = style, ExtendedWindowStyle = (int)Native.ExToolWindow });
        using (var away = New(minimized)) Assert.True(Native.IsAway(away.Handle));
        using (var here = New(0)) Assert.False(Native.IsAway(here.Handle));
    });

    [Fact]
    public void A_thread_without_per_monitor_scaling_is_refused_with_the_reason() => Ui.Run(() =>
    {
        var old = Native.SetThreadDpiAwarenessContext(-1);
        try
        {
            Assert.Contains("PerMonitorV2", Assert.Throws<InvalidOperationException>(() => new WindowStage()).Message);
        }
        finally
        {
            Native.SetThreadDpiAwarenessContext(old);
        }
    });

    [Fact]
    public void A_click_on_the_menu_does_not_bring_Fuse_to_the_front() => OnOwnThread(stage =>
    {
        const int mouseActivate = 0x21, noActivate = 3;
        var content = new Border();
        using var surface = stage.Create(content, SurfaceLayer.Panel);
        surface.Show(new(-20000, -20000, 50, 50));
        surface.KeepsAppInFront = true;
        Assert.Equal(noActivate, SendMessage(Handle(content), mouseActivate, 0, 1 | 0x201 << 16));
    });

    [Fact]
    public void Borrowed_keys_are_given_back_and_a_taken_key_is_left_alone() => OnOwnThread(stage =>
    {
        // F24 is on no keyboard, so nothing the user types is caught.
        var first = stage.WatchKeys([System.Windows.Input.Key.F24], _ => { });
        stage.WatchKeys([System.Windows.Input.Key.F24], _ => { }).Dispose();
        Assert.False(Native.RegisterHotKey(0, 1, 0, 0x87));
        first.Dispose();
        Assert.True(Native.RegisterHotKey(0, 1, 0, 0x87));
        Native.UnregisterHotKey(0, 1);
        // With keys held to call Fuse: borrowed alone and with them, and both given back.
        var held = stage.WatchKeys([System.Windows.Input.Key.F24], _ => { }, System.Windows.Input.ModifierKeys.Control | System.Windows.Input.ModifierKeys.Alt);
        Assert.False(Native.RegisterHotKey(0, 1, 0, 0x87));
        Assert.False(Native.RegisterHotKey(0, 1, 3, 0x87));
        held.Dispose();
        Assert.True(Native.RegisterHotKey(0, 1, 3, 0x87));
        Native.UnregisterHotKey(0, 1);
        stage.WatchClicksElsewhere(() => { }).Dispose();
    });

    [System.Runtime.InteropServices.DllImport("user32", EntryPoint = "SendMessageW")] private static extern nint SendMessage(nint hwnd, int message, nint wParam, nint lParam);
}

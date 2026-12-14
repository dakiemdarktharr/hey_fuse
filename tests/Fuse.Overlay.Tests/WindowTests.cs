using System.Windows.Controls;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>Real windows, placed far outside every monitor so nothing appears in front of the user.</summary>
public class WindowTests
{
    private static void OnOwnThread(Action<WindowStage> test)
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

    private static nint Handle(System.Windows.Media.Visual content) => ((System.Windows.Interop.HwndSource)System.Windows.PresentationSource.FromVisual(content)!).Handle;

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
}

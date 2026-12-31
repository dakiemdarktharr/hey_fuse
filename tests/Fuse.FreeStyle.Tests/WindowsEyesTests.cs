using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using Fuse.Contracts;

namespace Fuse.FreeStyle.Tests;

/// <summary>With real windows of this process, shown for a moment and never clicked.</summary>
public class WindowsEyesTests
{
    [Fact]
    public async Task What_lies_under_the_clear_part_of_a_window_of_Fuse_is_what_a_click_would_reach()
    {
        var shown = new TaskCompletionSource<(PixelPoint At, nint Over)>();
        var ui = new Thread(() =>
        {
            Window Make(object? content, Brush background, bool isClear) => new()
            {
                WindowStyle = WindowStyle.None, AllowsTransparency = isClear, Background = background, Content = content, Title = isClear ? "over" : "under",
                ShowActivated = false, ShowInTaskbar = false, Topmost = true, Left = 40, Top = 300, Width = 160, Height = 90,
            };
            var under = Make(new System.Windows.Controls.Button { Content = "Below" }, Brushes.White, isClear: false);
            under.Show();
            var over = Make(null, Brushes.Transparent, isClear: true);
            over.Show();
            over.Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.ApplicationIdle, () =>
            {
                var at = under.PointToScreen(new(80, 45));
                shown.SetResult((new((int)at.X, (int)at.Y), new WindowInteropHelper(over).Handle));
            });
            System.Windows.Threading.Dispatcher.Run();
        });
        ui.SetApartmentState(ApartmentState.STA);
        ui.IsBackground = true;
        ui.Start();
        try
        {
            var (at, over) = await shown.Task.WaitAsync(TimeSpan.FromSeconds(20));
            Control? control = null;
            // The first answer of a new window may come too late.
            for (var i = 0; i < 5 && control is null; i++) control = await new WindowsEyes().ControlAtAsync(at, default);
            Assert.Equal(("Button", "Below"), (control?.Kind, control?.Name));
            Assert.Equal(0, GetWindowLongPtrW(over, -20) & 0x20);

            // A look so late that the clear window is solid again may have found that window, so it does not count.
            Assert.Equal("found", WindowsEyes.WhileSeenThrough(at, () => "found"));
            Assert.Null(WindowsEyes.WhileSeenThrough(at, () =>
            {
                Assert.True(SpinWait.SpinUntil(() => (GetWindowLongPtrW(over, -20) & 0x20) == 0, TimeSpan.FromSeconds(20)));
                return "over";
            }));
        }
        finally
        {
            System.Windows.Threading.Dispatcher.FromThread(ui)?.InvokeShutdown();
        }
    }

    [System.Runtime.InteropServices.DllImport("user32")] private static extern nint GetWindowLongPtrW(nint hwnd, int index);
}

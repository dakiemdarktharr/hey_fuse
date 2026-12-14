using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Core;

// Manual checks that need a real desktop. Not part of the automated tests.
//   hooks    Installs the real keyboard and mouse hooks and prints events until Enter is pressed here.
//   capture  Captures the primary monitor in memory, and checks that a window of this process is left out.
Console.OutputEncoding = System.Text.Encoding.UTF8;
var settings = new MemorySettings();
switch (args.FirstOrDefault())
{
    case "hooks": return Hooks(settings);
    case "capture": return Capture(settings);
    default:
        Console.WriteLine("Usage: Fuse.Core.Harness hooks | capture");
        return 1;
}

static int Hooks(ISettingsStore settings)
{
    using var source = new ActivationSource(settings);
    var trail = 0;
    source.Started += at => { trail = 0; Print($"Started at {at.X},{at.Y}"); };
    source.Drawing += _ => trail++;
    source.LassoCompleted += g => Print($"Loop closed: {g.Bounds.Width}x{g.Bounds.Height} at {g.Bounds.X},{g.Bounds.Y}, {g.ScreenFraction:P0} of the monitor{(g.IsLarge ? " -> board" : "")}");
    source.Ended += end => Print($"Ended: {end} ({trail} trail points)");
    source.Start();
    Console.WriteLine("Giữ Ctrl, rồi Win, rồi Alt (hoặc giữ phím Menu) và khoanh bằng chuột trái. Nhấn Enter tại đây để thoát.");
    Console.ReadLine();
    return 0;

    static void Print(string text) => Console.WriteLine($"{DateTime.Now:HH:mm:ss.fff}  {text}");
}

static int Capture(ISettingsStore settings)
{
    var capture = new ScreenCapture(settings);
    var clock = Stopwatch.StartNew();
    var full = capture.CaptureMonitorAsync(new(0, 0)).GetAwaiter().GetResult();
    Console.WriteLine($"Monitor {full.ScreenBounds} -> image {full.Width}x{full.Height}, {full.Png.Length / 1024} KB, {clock.ElapsedMilliseconds} ms");

    // A small see-through-capable window like the overlay's, which never takes focus. Shown for about a second.
    var ok = false;
    var thread = new Thread(() =>
    {
        var window = new Window
        {
            WindowStyle = WindowStyle.None, AllowsTransparency = true, Background = Brushes.Magenta, Topmost = true, ShowActivated = false,
            ShowInTaskbar = false, Width = 60, Height = 60, Left = 0, Top = 0, IsHitTestVisible = false,
        };
        window.Loaded += async (_, _) =>
        {
            await Task.Delay(700);
            var origin = window.PointToScreen(new(10, 10));
            var area = new PixelRect((int)origin.X, (int)origin.Y, 30, 30);
            var shot = await capture.CaptureRegionAsync(area);
            await Task.Delay(100);
            var leaked = IsMagenta(shot);
            // The control: the same pixels read without Fuse's exclusion must show the window, or the check proves nothing.
            var control = Control.IsMagenta(area);
            Console.WriteLine($"Own window in Fuse's capture: {(leaked ? "YES (wrong)" : "no")}; visible to an ordinary capture afterwards: {(control ? "yes" : "NO (check is not valid)")}");
            ok = !leaked && control;
            window.Close();
        };
        window.Closed += (_, _) => window.Dispatcher.InvokeShutdown();
        window.Show();
        System.Windows.Threading.Dispatcher.Run();
    });
    thread.SetApartmentState(ApartmentState.STA);
    thread.Start();
    thread.Join();
    return ok ? 0 : 1;
}

static bool IsMagenta(Screenshot shot)
{
    using var png = new MemoryStream(shot.Png);
    var image = new FormatConvertedBitmap(BitmapFrame.Create(png, BitmapCreateOptions.None, BitmapCacheOption.OnLoad), PixelFormats.Bgr32, null, 0);
    var pixel = new byte[4];
    image.CopyPixels(new Int32Rect(shot.Width / 2, shot.Height / 2, 1, 1), pixel, 4, 0);
    return pixel[..3] is [255, 0, 255];
}

static class Control
{
    [System.Runtime.InteropServices.DllImport("user32")] private static extern nint GetDC(nint hwnd);
    [System.Runtime.InteropServices.DllImport("user32")] private static extern int ReleaseDC(nint hwnd, nint dc);
    [System.Runtime.InteropServices.DllImport("gdi32")] private static extern uint GetPixel(nint dc, int x, int y);

    public static bool IsMagenta(PixelRect area)
    {
        var dc = GetDC(0);
        var color = GetPixel(dc, area.Center.X, area.Center.Y);
        ReleaseDC(0, dc);
        return color == 0xFF00FF;
    }
}

sealed class MemorySettings : ISettingsStore
{
    public FuseSettings Current { get; private set; } = new(UiLanguage.Vietnamese);
    public event Action<FuseSettings>? Changed;

    public Task SaveAsync(FuseSettings settings, CancellationToken ct = default)
    {
        Current = settings;
        Changed?.Invoke(settings);
        return Task.CompletedTask;
    }
}

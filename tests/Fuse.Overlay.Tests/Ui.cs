using System.Runtime.CompilerServices;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

[assembly: CollectionBehavior(DisableTestParallelization = true)]

namespace Fuse.Overlay.Tests;

/// <summary>One UI thread for all tests. No window is shown on it except in <see cref="WindowTests"/>.</summary>
internal static class Ui
{
    private static readonly Dispatcher Thread = Start();

    private static Dispatcher Start()
    {
        var ready = new TaskCompletionSource<Dispatcher>();
        var thread = new Thread(() =>
        {
            ready.SetResult(Dispatcher.CurrentDispatcher);
            Dispatcher.Run();
        }) { IsBackground = true };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return ready.Task.Result;
    }

    /// <summary>No test reads the keys the person at this machine is holding: none are held unless a test says so.</summary>
    [ModuleInitializer]
    internal static void LetGoOfKeys() => Fuse.Overlay.Windows.HeldKeys.Read = () => ModifierKeys.None;

    /// <summary>Holds keys until disposed. Tests run one at a time, so this touches no other test.</summary>
    public static IDisposable Hold(ModifierKeys keys)
    {
        Fuse.Overlay.Windows.HeldKeys.Read = () => keys;
        return new Release();
    }

    private sealed class Release : IDisposable
    {
        public void Dispose() => LetGoOfKeys();
    }

    public static void Run(Action test) => Thread.Invoke(test);

    public static Task RunAsync(Func<Task> test) => Thread.InvokeAsync(test).Task.Unwrap().WaitAsync(TimeSpan.FromSeconds(30));

    /// <summary>Lets everything already posted to the UI thread finish.</summary>
    public static async Task Settle() => await Dispatcher.Yield(DispatcherPriority.ApplicationIdle);

    public static byte[] Pixels(BitmapSource image)
    {
        var converted = new FormatConvertedBitmap(image, PixelFormats.Bgra32, null, 0);
        var pixels = new byte[image.PixelWidth * image.PixelHeight * 4];
        converted.CopyPixels(pixels, image.PixelWidth * 4, 0);
        return pixels;
    }

    public static Color At(BitmapSource image, int x, int y)
    {
        var pixel = new byte[4];
        new FormatConvertedBitmap(image, PixelFormats.Bgra32, null, 0).CopyPixels(new System.Windows.Int32Rect(x, y, 1, 1), pixel, 4, 0);
        return Color.FromArgb(pixel[3], pixel[2], pixel[1], pixel[0]);
    }
}

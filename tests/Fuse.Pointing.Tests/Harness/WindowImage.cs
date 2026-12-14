using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

/// <summary>What a window has drawn, in screen pixels. Works while other windows cover it, so nothing has to come to the front.</summary>
sealed class WindowImage
{
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapInfo { public int Size, Width, Height; public short Planes, BitCount; public int Compression, SizeImage, X, Y, Used, Important, Colors; }

    [DllImport("user32")] private static extern bool GetWindowRect(nint hwnd, out Rect rect);
    [DllImport("user32")] private static extern bool PrintWindow(nint hwnd, nint dc, uint flags);
    [DllImport("user32")] public static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int w, int h, uint flags);
    [DllImport("user32")] public static extern bool ShowWindow(nint hwnd, int command);
    [DllImport("gdi32")] private static extern nint CreateCompatibleDC(nint dc);
    [DllImport("gdi32")] private static extern nint CreateDIBSection(nint dc, in BitmapInfo info, uint usage, out nint bits, nint section, uint offset);
    [DllImport("gdi32")] private static extern nint SelectObject(nint dc, nint obj);
    [DllImport("gdi32")] private static extern bool DeleteObject(nint obj);
    [DllImport("gdi32")] private static extern bool DeleteDC(nint dc);

    private readonly byte[] _pixels;
    public PixelRect Bounds { get; }

    public WindowImage(nint hwnd)
    {
        GetWindowRect(hwnd, out var r);
        Bounds = new(r.Left, r.Top, r.Right - r.Left, r.Bottom - r.Top);
        _pixels = new byte[Bounds.Width * Bounds.Height * 4];
        var info = new BitmapInfo { Size = 40, Width = Bounds.Width, Height = -Bounds.Height, Planes = 1, BitCount = 32 };
        var dc = CreateCompatibleDC(0);
        var bitmap = CreateDIBSection(dc, info, 0, out var bits, 0, 0);
        var old = SelectObject(dc, bitmap);
        if (!PrintWindow(hwnd, dc, 2)) throw new InvalidOperationException("PrintWindow failed.");
        Marshal.Copy(bits, _pixels, 0, _pixels.Length);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }

    /// <summary>The box around an area of exactly this color. Smoothed text elsewhere may hit the color by chance, so thin rows and columns do not count.</summary>
    public PixelRect? Find(Color color)
    {
        const int Enough = 8;
        var columns = new int[Bounds.Width];
        var rows = new int[Bounds.Height];
        for (var y = 0; y < Bounds.Height; y++)
            for (var x = 0; x < Bounds.Width; x++)
            {
                var i = (y * Bounds.Width + x) * 4;
                if (_pixels[i] != color.B || _pixels[i + 1] != color.G || _pixels[i + 2] != color.R) continue;
                columns[x]++;
                rows[y]++;
            }
        int left = Array.FindIndex(columns, n => n >= Enough), right = Array.FindLastIndex(columns, n => n >= Enough);
        int top = Array.FindIndex(rows, n => n >= Enough), bottom = Array.FindLastIndex(rows, n => n >= Enough);
        return left < 0 || top < 0 ? null : new(Bounds.X + left, Bounds.Y + top, right - left + 1, bottom - top + 1);
    }

    public void SaveWithBoxes(string path, IEnumerable<UiElement> elements)
    {
        var image = BitmapSource.Create(Bounds.Width, Bounds.Height, 96, 96, PixelFormats.Bgr32, null, _pixels, Bounds.Width * 4);
        var drawing = new DrawingVisual();
        using (var dc = drawing.RenderOpen())
        {
            dc.DrawImage(image, new System.Windows.Rect(0, 0, Bounds.Width, Bounds.Height));
            foreach (var e in elements)
                dc.DrawRectangle(null, new Pen(ControlBrush(e.Kind), 1), new System.Windows.Rect(e.Bounds.X - Bounds.X + .5, e.Bounds.Y - Bounds.Y + .5, e.Bounds.Width - 1, e.Bounds.Height - 1));
        }
        var target = new RenderTargetBitmap(Bounds.Width, Bounds.Height, 96, 96, PixelFormats.Pbgra32);
        target.Render(drawing);
        var png = new PngBitmapEncoder();
        png.Frames.Add(BitmapFrame.Create(target));
        using var file = File.Create(path);
        png.Save(file);
    }

    private static Brush ControlBrush(string kind) => kind is "Text" or "Image" or "Custom" ? Brushes.DodgerBlue : Brushes.Red;
}

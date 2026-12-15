using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Fuse.Overlay.Drawing;

/// <summary>Ways a designer looks at their work again: without color, without detail, at phone size, and the other way round.</summary>
internal enum FreshView { Normal, Gray, Blurred, Small, Mirrored }

/// <summary>Makes the views from a picture, here and at once: nothing is sent anywhere.</summary>
internal static class FreshEyes
{
    public static FreshView Next(FreshView view) => (FreshView)(((int)view + 1) % Enum.GetValues<FreshView>().Length);

    /// <returns>A picture of the same size in pixels, so it covers exactly what it came from.</returns>
    public static BitmapSource Apply(BitmapSource source, FreshView view)
    {
        int w = source.PixelWidth, h = source.PixelHeight;
        BitmapSource result = view switch
        {
            FreshView.Normal => source,
            FreshView.Gray => new FormatConvertedBitmap(source, PixelFormats.Gray8, null, 0),
            FreshView.Mirrored => new TransformedBitmap(source, new ScaleTransform(-1, 1)),
            FreshView.Blurred => Blur(source, w, h),
            FreshView.Small => Small(source, w, h),
            _ => throw new ArgumentOutOfRangeException(nameof(view), view, "Unknown view."),
        };
        if (result.CanFreeze) result.Freeze();
        return result;
    }

    /// <summary>Shrunk to a few pixels and smoothly stretched back: shapes and contrast survive, text does not.</summary>
    private static BitmapSource Blur(BitmapSource source, int w, int h)
    {
        var factor = Math.Max(1 / 14.0, 6.0 / Math.Min(w, h));
        var tiny = new TransformedBitmap(source, new ScaleTransform(factor, factor));
        return Draw(w, h, dc => dc.DrawImage(tiny, new Rect(0, 0, w, h)));
    }

    /// <summary>The size it would have as a thumbnail in a feed, on a dark ground.</summary>
    private static BitmapSource Small(BitmapSource source, int w, int h)
    {
        var scale = Math.Clamp(160.0 / Math.Max(w, h), .12, .35);
        double sw = w * scale, sh = h * scale;
        return Draw(w, h, dc =>
        {
            dc.DrawRectangle(Ink.Iron, null, new Rect(0, 0, w, h));
            dc.DrawImage(source, new Rect((w - sw) / 2, (h - sh) / 2, sw, sh));
        });
    }

    private static RenderTargetBitmap Draw(int w, int h, Action<DrawingContext> draw)
    {
        var visual = new DrawingVisual();
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.HighQuality);
        using (var dc = visual.RenderOpen()) draw(dc);
        var image = new RenderTargetBitmap(w, h, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        return image;
    }
}

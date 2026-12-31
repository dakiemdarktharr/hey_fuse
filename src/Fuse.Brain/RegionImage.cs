using System.IO;
using System.Windows;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Cuts the circled area out of a screenshot. The app shows reviews over this same crop, so both use one mapping.</summary>
public static class RegionImage
{
    /// <param name="region">Screen pixels. Parts outside the screenshot are ignored.</param>
    public static Screenshot Crop(Screenshot source, PixelRect region)
    {
        var (left, top, right, bottom) = Edges(source, region);
        var crop = new CroppedBitmap(Decode(source.Png), new Int32Rect(left, top, right - left, bottom - top));
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(crop));
        using var png = new MemoryStream();
        encoder.Save(png);

        // Where the kept image pixels sit on the desktop, so the crop maps back exactly even when the source was scaled down.
        double sx = (double)source.ScreenBounds.Width / source.Width, sy = (double)source.ScreenBounds.Height / source.Height;
        int x = (int)Math.Round(left * sx), y = (int)Math.Round(top * sy);
        var bounds = new PixelRect(source.ScreenBounds.X + x, source.ScreenBounds.Y + y,
            (int)Math.Round(right * sx) - x, (int)Math.Round(bottom * sy) - y);
        return new Screenshot(png.ToArray(), right - left, bottom - top, bounds);
    }

    /// <summary>Screen pixels to the pixels of an image, cut to its edges. Null when the rectangle is not in the image.</summary>
    internal static PixelRect? ToImage(Screenshot image, PixelRect screen)
    {
        if (screen.X >= image.ScreenBounds.X + image.ScreenBounds.Width || screen.X + screen.Width <= image.ScreenBounds.X
            || screen.Y >= image.ScreenBounds.Y + image.ScreenBounds.Height || screen.Y + screen.Height <= image.ScreenBounds.Y) return null;
        var (left, top, right, bottom) = Edges(image, screen);
        return new PixelRect(left, top, right - left, bottom - top);
    }

    private static (int Left, int Top, int Right, int Bottom) Edges(Screenshot image, PixelRect screen)
    {
        double sx = (double)image.Width / image.ScreenBounds.Width, sy = (double)image.Height / image.ScreenBounds.Height;
        var left = Math.Clamp((int)Math.Floor((screen.X - image.ScreenBounds.X) * sx), 0, image.Width - 1);
        var top = Math.Clamp((int)Math.Floor((screen.Y - image.ScreenBounds.Y) * sy), 0, image.Height - 1);
        var right = Math.Clamp((int)Math.Ceiling((screen.X + screen.Width - image.ScreenBounds.X) * sx), left + 1, image.Width);
        var bottom = Math.Clamp((int)Math.Ceiling((screen.Y + screen.Height - image.ScreenBounds.Y) * sy), top + 1, image.Height);
        return (left, top, right, bottom);
    }

    /// <summary>
    /// Photographic screens can exceed the API's image limit as PNG; those are sent as JPEG at the same pixel size.
    /// The user's own pictures come in other types too: one the API does not take is sent as PNG.
    /// </summary>
    /// <exception cref="BrainException">It is no picture.</exception>
    internal static (string MediaType, byte[] Bytes) ForModel(byte[] image, int limit = Attachments.MaxImageBytes)
    {
        var type = image.AsSpan() switch
        {
            [0x89, (byte)'P', (byte)'N', (byte)'G', ..] => "image/png",
            [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
            [(byte)'R', (byte)'I', (byte)'F', (byte)'F', _, _, _, _, (byte)'W', (byte)'E', (byte)'B', (byte)'P', ..] => "image/webp",
            _ => null,
        };
        if (type is null) return ForModel(As(new PngBitmapEncoder()), limit);
        return image.Length <= limit ? (type, image) : ("image/jpeg", As(new JpegBitmapEncoder { QualityLevel = 88 }));

        byte[] As(BitmapEncoder encoder)
        {
            try { encoder.Frames.Add(BitmapFrame.Create(Decode(image))); }
            catch (Exception e) when (e is NotSupportedException or FileFormatException or IOException or ArgumentException)
            {
                throw new BrainException("Fuse can't read this picture. Save it as PNG or JPEG, then try again.", e.Message, e);
            }
            using var stream = new MemoryStream();
            encoder.Save(stream);
            return stream.ToArray();
        }
    }

    private static BitmapSource Decode(byte[] bytes)
    {
        using var stream = new MemoryStream(bytes);
        return BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
    }
}

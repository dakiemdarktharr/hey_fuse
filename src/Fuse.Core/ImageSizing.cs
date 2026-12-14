using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Fuse.Core;

/// <summary>Keeps screenshots within what the model sees without resizing them again, so its coordinates match our pixels.</summary>
internal static class ImageSizing
{
    private const int MaxSide = 2576, MaxTokens = 4784, TokenSide = 28;

    public static int Tokens(int width, int height) => ((width + TokenSide - 1) / TokenSide) * ((height + TokenSide - 1) / TokenSide);

    /// <summary>The largest size with the same shape that fits. Never enlarges.</summary>
    public static (int Width, int Height) Fit(int width, int height)
    {
        int longSide = Math.Max(width, height), shortSide = Math.Min(width, height);
        for (var side = Math.Min(longSide, MaxSide); ; side--)
        {
            var other = Math.Max(1, (int)Math.Round((double)shortSide * side / longSide));
            if (Tokens(side, other) <= MaxTokens) return width >= height ? (side, other) : (other, side);
        }
    }

    public static byte[] EncodePng(byte[] bgr32, int width, int height, int targetWidth, int targetHeight)
    {
        BitmapSource image = BitmapSource.Create(width, height, 96, 96, PixelFormats.Bgr32, null, bgr32, width * 4);
        if ((width, height) != (targetWidth, targetHeight))
        {
            image = new TransformedBitmap(image, new ScaleTransform((double)targetWidth / width, (double)targetHeight / height));
            if ((image.PixelWidth, image.PixelHeight) != (targetWidth, targetHeight))
                throw new InvalidOperationException($"Scaling gave {image.PixelWidth}x{image.PixelHeight} instead of {targetWidth}x{targetHeight}.");
        }
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var png = new MemoryStream();
        encoder.Save(png);
        return png.ToArray();
    }
}

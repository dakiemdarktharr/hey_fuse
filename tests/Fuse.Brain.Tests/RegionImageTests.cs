using System.IO;
using System.Windows;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

public class RegionImageTests
{
    [Fact]
    public void A_crop_holds_the_right_pixels_and_maps_back_to_the_screen()
    {
        var crop = RegionImage.Crop(TestData.Screen().Screenshot, new PixelRect(-200, 300, 100, 60));
        Assert.Equal((50, 30), (crop.Width, crop.Height));
        Assert.Equal(new PixelRect(-200, 300, 100, 60), crop.ScreenBounds);
        var first = new byte[4];
        Decode(crop.Png).CopyPixels(new Int32Rect(0, 0, 1, 1), first, 4, 0);
        Assert.Equal((300, 100), (first[0] | first[2] << 8, first[1]));
    }

    [Fact]
    public void A_region_past_the_monitor_is_cut_to_it()
    {
        var crop = RegionImage.Crop(TestData.Screen().Screenshot, new PixelRect(-100, 600, 500, 500));
        Assert.Equal(new PixelRect(-100, 600, 100, 100), crop.ScreenBounds);
    }

    [Fact]
    public void Images_too_large_for_the_api_become_jpeg_at_the_same_size()
    {
        var png = TestData.Png(400, 300);
        Assert.Equal("image/png", RegionImage.ForModel(png).MediaType);
        var (type, bytes) = RegionImage.ForModel(png, limit: 100);
        Assert.Equal("image/jpeg", type);
        Assert.Equal((400, 300), (Decode(bytes).PixelWidth, Decode(bytes).PixelHeight));
    }

    [Fact]
    public void A_picture_is_sent_as_the_type_it_is_or_as_png()
    {
        static byte[] As(BitmapEncoder encoder)
        {
            encoder.Frames.Add(Decode(TestData.Png(20, 20)));
            using var stream = new MemoryStream();
            encoder.Save(stream);
            return stream.ToArray();
        }
        var jpeg = As(new JpegBitmapEncoder());
        Assert.Equal(("image/jpeg", jpeg), RegionImage.ForModel(jpeg));
        byte[] webp = [.. "RIFF"u8, 4, 0, 0, 0, .. "WEBP"u8];
        Assert.Equal(("image/webp", webp), RegionImage.ForModel(webp));

        // A kind Claude does not take.
        var (type, bytes) = RegionImage.ForModel(As(new BmpBitmapEncoder()));
        Assert.Equal("image/png", type);
        Assert.Equal([0x89, (byte)'P', (byte)'N', (byte)'G'], bytes[..4]);
        Assert.Equal((20, 20), (Decode(bytes).PixelWidth, Decode(bytes).PixelHeight));
    }

    [Fact]
    public void A_file_that_is_no_picture_says_what_to_do() =>
        Assert.Contains("PNG or JPEG", Assert.Throws<BrainException>(() => RegionImage.ForModel([1, 2, 3])).UserMessage);

    private static BitmapFrame Decode(byte[] bytes)
    {
        using var stream = new MemoryStream(bytes);
        return BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
    }
}

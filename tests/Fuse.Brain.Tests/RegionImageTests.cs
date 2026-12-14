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

    private static BitmapFrame Decode(byte[] bytes)
    {
        using var stream = new MemoryStream(bytes);
        return BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
    }
}

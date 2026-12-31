using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Core.Tests;

public class ScreenCaptureTests
{
    [Theory]
    [InlineData(1920, 1200, 1920, 1200)]
    [InlineData(1200, 1920, 1200, 1920)]
    [InlineData(2560, 1440, 2560, 1440)]
    [InlineData(3840, 2160, 2576, 1449)]
    [InlineData(50, 1, 50, 1)]
    public void Known_screen_sizes(int width, int height, int expectedWidth, int expectedHeight) =>
        Assert.Equal((expectedWidth, expectedHeight), ImageSizing.Fit(width, height));

    [Theory]
    [InlineData(2560, 1600)]
    [InlineData(2880, 1800)]
    [InlineData(3440, 1440)]
    [InlineData(5120, 1440)]
    [InlineData(7680, 4320)]
    [InlineData(2160, 3840)]
    [InlineData(9000, 20)]
    public void Larger_screens_shrink_within_both_limits_and_keep_their_shape(int width, int height)
    {
        var (w, h) = ImageSizing.Fit(width, height);
        Assert.True(Math.Max(w, h) <= 2576);
        Assert.True(ImageSizing.Tokens(w, h) <= 4784);
        Assert.InRange(h, (double)w * height / width - 1, (double)w * height / width + 1);
        // Not needlessly small: one of the limits is close.
        Assert.True(Math.Max(w, h) == 2576 || ImageSizing.Tokens(w, h) > 4784 * 0.95);
    }

    /// <summary>Scaled captures of 4K monitors, including one left of and above the primary.</summary>
    [Theory]
    [InlineData(0, 0)]
    [InlineData(-3840, -300)]
    public void Points_on_a_scaled_capture_map_back_to_the_screen(int x, int y)
    {
        var bounds = new PixelRect(x, y, 3840, 2160);
        var (w, h) = ImageSizing.Fit(bounds.Width, bounds.Height);
        var shot = new Screenshot([], w, h, bounds);
        foreach (var screen in new PixelPoint[] { new(x, y), new(x + 1234, y + 987), new(x + 3839, y + 2159) })
        {
            var back = shot.ToScreen(shot.ToImage(screen));
            Assert.InRange(back.X, screen.X - 2, screen.X + 2);
            Assert.InRange(back.Y, screen.Y - 2, screen.Y + 2);
        }
    }

    [Theory]
    [InlineData(300, 200, 300, 200)]
    [InlineData(300, 200, 151, 101)]
    [InlineData(2880, 1800, 2576, 1610)]
    public void Png_has_the_promised_size_and_the_right_pixels(int width, int height, int targetWidth, int targetHeight)
    {
        // Left half red, right half blue.
        var pixels = new byte[width * height * 4];
        for (var i = 0; i < width * height; i++) pixels[i * 4 + (i % width < width / 2 ? 2 : 0)] = 255;

        using var png = new MemoryStream(ImageSizing.EncodePng(pixels, width, height, targetWidth, targetHeight));
        var image = new FormatConvertedBitmap(BitmapFrame.Create(png, BitmapCreateOptions.None, BitmapCacheOption.OnLoad), PixelFormats.Bgr32, null, 0);
        Assert.Equal((targetWidth, targetHeight), (image.PixelWidth, image.PixelHeight));
        var row = new byte[targetWidth * 4];
        image.CopyPixels(new(0, targetHeight / 2, targetWidth, 1), row, row.Length, 0);
        Assert.Equal([0, 0, 255], row[40..43]);
        Assert.Equal([255, 0, 0], row[^40..^37]);
    }

    /// <summary>Scaling throws when the codec rounds differently from us, so check the real range of screen sizes.</summary>
    [Fact]
    public void Scaling_gives_the_exact_size_for_common_monitors()
    {
        foreach (var (w, h) in new[] { (2560, 1600), (2880, 1620), (2880, 1800), (3000, 2000), (3072, 1920), (3200, 2000), (3440, 1440), (3456, 2160), (3840, 1600), (3840, 2160), (3840, 2400), (5120, 1440), (5120, 2880), (2160, 3840) })
        {
            var (tw, th) = ImageSizing.Fit(w, h);
            Assert.NotEmpty(ImageSizing.EncodePng(new byte[w * h * 4], w, h, tw, th));
        }
    }

    [Fact]
    public void Regions_are_cut_to_the_desktop()
    {
        var desktop = new PixelRect(-1920, 0, 3840, 1200);
        Assert.Equal(new PixelRect(-1920, 0, 100, 50), ScreenCapture.Clip(new(-2000, -50, 180, 100), desktop));
        Assert.Throws<ArgumentOutOfRangeException>(() => ScreenCapture.Clip(new(5000, 0, 10, 10), desktop));
        Assert.Throws<ArgumentOutOfRangeException>(() => ScreenCapture.Clip(new(0, 0, 0, 10), desktop));
    }

    [Fact]
    public async Task Screenshots_are_saved_only_when_the_user_turned_it_on()
    {
        using var folder = new TempFolder();
        var settings = new SettingsStore(folder.File("settings.json"));
        var shots = folder.File("shots");
        var capture = new ScreenCapture(settings);

        await settings.SaveAsync(new(ScreenshotFolder: shots));
        capture.SaveIfEnabled([1, 2, 3]);
        Assert.False(Directory.Exists(shots));

        await settings.SaveAsync(new(SaveScreenshots: true, ScreenshotFolder: shots));
        capture.SaveIfEnabled([1, 2, 3]);
        Assert.Equal([1, 2, 3], File.ReadAllBytes(Directory.GetFiles(shots).Single()));

    }

    [Fact]
    public async Task A_copy_that_cannot_be_saved_is_reported_once_and_fails_nothing()
    {
        using var folder = new TempFolder();
        var settings = new SettingsStore(folder.File("settings.json"));
        var capture = new ScreenCapture(settings);
        var reports = new List<(string Message, Exception Cause)>();
        capture.SaveFailed += (message, cause) => reports.Add((message, cause));

        // A file where the folder should be.
        var blocked = folder.File("settings.json");
        await settings.SaveAsync(new(SaveScreenshots: true, ScreenshotFolder: blocked));
        capture.SaveIfEnabled([1]);
        capture.SaveIfEnabled([1]);
        var (message, cause) = Assert.Single(reports);
        Assert.StartsWith($"Could not save the screenshot to {blocked}: ", message);
        // True in both editions: the launch edition has no question and sends nothing.
        Assert.EndsWith("Fuse goes on without the copy.", message);
        Assert.IsAssignableFrom<IOException>(cause);

        // Once saving works again, the next failure is news.
        await settings.SaveAsync(new(SaveScreenshots: true, ScreenshotFolder: folder.File("shots")));
        capture.SaveIfEnabled([1]);
        await settings.SaveAsync(new(SaveScreenshots: true, ScreenshotFolder: blocked));
        capture.SaveIfEnabled([1]);
        Assert.Equal(2, reports.Count);
        Assert.EndsWith("Fuse goes on without the copy.", reports[1].Message);
    }
}

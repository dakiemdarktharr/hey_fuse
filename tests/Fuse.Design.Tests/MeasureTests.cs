using System.IO;
using System.Text.Json;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Xunit.Abstractions;

namespace Fuse.Design.Tests;

public class MeasureTests(ITestOutputHelper output)
{
    [Fact]
    public void SamplesCanBeRedrawn()
    {
        var drawn = SampleSet.Draw();
        if (Environment.GetEnvironmentVariable("FUSE_REGEN_SAMPLES") != "1") return;
        var folder = SampleSet.SourceFolder();
        Directory.CreateDirectory(folder);
        foreach (var (sample, png) in drawn) File.WriteAllBytes(Path.Combine(folder, sample.File), png);
        File.WriteAllText(Path.Combine(folder, "samples.json"), JsonSerializer.Serialize(drawn.Select(d => d.Sample), SampleSet.Json) + "\n");
    }

    [Fact]
    public void CommittedManifestMatchesItsPicturesAndCode()
    {
        var committed = SampleSet.Load();
        Assert.Equal(SampleSet.Draw().Select(d => d.Sample.File), committed.Select(s => s.File));
        foreach (var sample in committed)
        {
            var shot = SampleSet.Screenshot(File.ReadAllBytes(Path.Combine(SampleSet.Folder, sample.File)));
            foreach (var flaw in sample.Flaws)
            {
                var b = flaw.Bounds;
                Assert.True(b[0] >= 0 && b[1] >= 0 && b[2] > 0 && b[3] > 0 && b[0] + b[2] <= shot.Width && b[1] + b[3] <= shot.Height,
                    $"{sample.File}: {flaw.Id} is outside the picture.");
            }
        }
    }

    [Fact]
    public void FindsEveryMeasurableFlawInTheSamples()
    {
        var checkedFlaws = 0;
        foreach (var sample in SampleSet.Load())
        {
            var measured = PixelMeasure.Analyze(File.ReadAllBytes(Path.Combine(SampleSet.Folder, sample.File)));
            output.WriteLine($"== {sample.File}\n{PixelMeasure.Describe(measured)}");
            foreach (var flaw in sample.Flaws.Where(f => f.Measurable is not null))
            {
                checkedFlaws++;
                var where = new PixelRect(flaw.Bounds[0], flaw.Bounds[1], flaw.Bounds[2], flaw.Bounds[3]);
                var found = flaw.Measurable == "contrast"
                    ? measured.Text.Any(l => l.Contrast < 4.5 && Overlaps(l.Bounds, where))
                    : measured.Alignment.Any(m => Overlaps(m.First, where) || Overlaps(m.Second, where));
                Assert.True(found, $"{sample.File}: {flaw.Id} was not measured.");
            }
        }
        Assert.True(checkedFlaws >= 4);
    }

    [Fact]
    public void ReportsNoProblemOnTheCleanSample()
    {
        var measured = PixelMeasure.Analyze(File.ReadAllBytes(Path.Combine(SampleSet.Folder, "ui-clean.png")));

        Assert.True(measured.Text.Count >= 5, "The five lines of text should be found.");
        Assert.DoesNotContain(measured.Text, l => l.Contrast < 4.5);
        Assert.Empty(measured.Alignment);
    }

    [Fact]
    public void MeasuresTextLinesNotWordsOrButtons()
    {
        var clean = PixelMeasure.Analyze(File.ReadAllBytes(Path.Combine(SampleSet.Folder, "ui-clean.png")));
        var poster = PixelMeasure.Analyze(File.ReadAllBytes(Path.Combine(SampleSet.Folder, "poster-crowded.png")));

        // The 56 px button is not a line of text, and its label is.
        Assert.All(clean.Text, l => Assert.True(l.Bounds.Height < 50, $"{l.Bounds} is too tall."));
        Assert.Contains(clean.Text, l => l.Bounds.Y > 340 && l.Bounds.Y < 396 && l.Text.Hex == "#FFFFFF");
        // The first headline is one line, not one box per word.
        Assert.Contains(poster.Text, l => l.Bounds.Y < 60 && l.Bounds.Width > 450);
    }

    [Theory]
    [InlineData(14, 16, 17)]
    [InlineData(24, 24, 29)]
    public void ReportsGapsThatAreAlmostEqual(int first, int second, int third)
    {
        var facts = Facts(Cards(first, second, third));

        Assert.Contains($"gaps {first}, {second}, {third} px", facts);
        Assert.Contains($"{second} px would even them", facts);
    }

    [Theory]
    [InlineData(16, 16, 16)]
    [InlineData(16, 17, 16)] // rounding when a screen is scaled
    [InlineData(12, 12, 40)] // a group set apart on purpose
    public void SaysNothingAboutEvenOrPlainlyDifferentGaps(int first, int second, int third) =>
        Assert.DoesNotContain("almost", Facts(Cards(first, second, third)));

    [Theory]
    [InlineData("vi")]
    [InlineData("en")]
    public void ReportsALineSizedAlmostLikeItsNeighbours(string language)
    {
        string[] lines = language == "vi"
            ? ["Giao hàng trong hai ngày", "Đổi trả miễn phí mọi đơn", "Hỗ trợ khách hàng mỗi ngày", "Thanh toán khi nhận hàng"]
            : ["Delivery within two days", "Free returns on every order", "Support available every day", "Pay when your parcel arrives"];

        Assert.DoesNotContain("almost", Facts(Lines(lines, [24, 24, 24, 24], [40, 40, 40])));
        Assert.Contains("Text sizes almost equal", Facts(Lines(lines, [24, 24, 29, 24], [40, 40, 40])));
        Assert.Contains("Line spacing almost even", Facts(Lines(lines, [24, 24, 24, 24], [40, 48, 40])));
    }

    [Fact]
    public void PointsAtTheLineOfAnotherSizeAndNotAtTheOneWithCapitals()
    {
        var facts = Facts(Lines(["Audit log here", "Custom domains", "Export PDF or PNG now", "Email support"], [28, 28, 28, 32], [40, 40, 40]));
        var other = System.Text.RegularExpressions.Regex.Match(facts, "the line at ([0-9]+),([0-9]+)");
        Assert.True(other.Success, facts);
        // The fourth line stands on 60 + 3 * 40.
        Assert.InRange(int.Parse(other.Groups[2].Value, System.Globalization.CultureInfo.InvariantCulture), 150, 180);
    }

    [Fact]
    public void SaysNothingAboutEqualLinesWithCapitalsOrDigits()
    {
        Assert.DoesNotContain("almost", Facts(Lines(["Dành cho một người mới bắt đầu.", "Lưu tối đa 20 dự án.", "Xuất PNG và PDF không giới hạn."], [18, 18, 18], [34, 34])));
        Assert.DoesNotContain("almost", Facts(Lines(["Email support", "24/7 SLA for USA and EU", "Custom domains", "Audit log here"], [20, 20, 20, 20], [32, 32, 32])));
    }

    [Fact]
    public void SaysNothingAboutSizesOrSpacingOnTheSamples()
    {
        foreach (var name in new[] { "ui-clean.png", "ui-form.png", "slide-dense.png" })
            Assert.DoesNotContain("almost even", PixelMeasure.Describe(PixelMeasure.Analyze(File.ReadAllBytes(Path.Combine(SampleSet.Folder, name)))));
    }

    [Theory]
    [InlineData(4, false)]  // what the side spacing of large letters can add up to
    [InlineData(12, true)]
    public void LargeLetteringNeedsAClearerOffsetToCountAsMisaligned(int offset, bool reported)
    {
        var facts = Facts(Draw(draw =>
        {
            FormattedText Big(string text) => new(text, System.Globalization.CultureInfo.InvariantCulture, System.Windows.FlowDirection.LeftToRight,
                new Typeface("Segoe UI"), 56, Brushes.Black, 1.0);
            draw.DrawText(Big("Nhạc bên sông"), new System.Windows.Point(30, 40));
            draw.DrawText(Big("Nhạc bên sông"), new System.Windows.Point(30 + offset, 130));
        }));

        Assert.Equal(reported, facts.Contains("almost aligned"));
    }

    private static string Facts(byte[] png) => PixelMeasure.Describe(PixelMeasure.Analyze(png));

    private static byte[] Cards(params int[] gaps) => Draw(draw =>
    {
        var y = 20;
        foreach (var gap in gaps.Prepend(0))
        {
            y += gap;
            draw.DrawRectangle(Brushes.SteelBlue, null, new System.Windows.Rect(40, y, 300, 56));
            y += 56;
        }
    });

    private static byte[] Lines(string[] lines, int[] sizes, int[] pitches) => Draw(draw =>
    {
        var baseline = 60.0;
        for (var i = 0; i < lines.Length; i++)
        {
            var text = new FormattedText(lines[i], System.Globalization.CultureInfo.InvariantCulture, System.Windows.FlowDirection.LeftToRight,
                new Typeface("Segoe UI"), sizes[i], Brushes.Black, 1.0);
            draw.DrawText(text, new System.Windows.Point(40, baseline - text.Baseline));
            if (i < pitches.Length) baseline += pitches[i];
        }
    });

    private static byte[] Draw(Action<DrawingContext> paint)
    {
        var visual = new DrawingVisual();
        using (var draw = visual.RenderOpen())
        {
            draw.DrawRectangle(Brushes.White, null, new System.Windows.Rect(0, 0, 400, 400));
            paint(draw);
        }
        var bitmap = new RenderTargetBitmap(400, 400, 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(visual);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var png = new MemoryStream();
        encoder.Save(png);
        return png.ToArray();
    }

    [Theory]
    [InlineData(0, 0, 0, 21.0)]
    [InlineData(0x76, 0x76, 0x76, 4.54)]
    [InlineData(255, 255, 255, 1.0)]
    public void ContrastFollowsWcag(int r, int g, int b, double expected) =>
        Assert.Equal(expected, Rgb.Contrast(new Rgb((byte)r, (byte)g, (byte)b), new Rgb(255, 255, 255)), 2);

    [Fact]
    public async Task ReportsColorsOfTheImage()
    {
        // Left three quarters red, the rest blue.
        var png = Png(40, 20, (x, _) => x < 30 ? (byte[])[0, 0, 255, 255] : [255, 0, 0, 255]);

        var text = await new DesignAdvisor().MeasureAsync(SampleSet.Screenshot(png));

        Assert.Contains("Image 40x20", text);
        Assert.Contains("#FF0000 75%", text);
        Assert.Contains("#0000FF 25%", text);
    }

    [Fact]
    public void ReadsTransparencyAsWhiteAndAFlatImageAsEmpty()
    {
        var measured = PixelMeasure.Analyze(Png(32, 32, (_, _) => [0, 0, 0, 0]));

        Assert.Equal("#FFFFFF", Assert.Single(measured.Colors).Color.Hex);
        Assert.Empty(measured.Text);
        Assert.Null(measured.Margins);
        Assert.Equal(1.0, measured.EmptyShare);
    }

    [Fact]
    public async Task CanBeCancelled()
    {
        var shot = SampleSet.Screenshot(Png(8, 8, (_, _) => [9, 9, 9, 255]));

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => new DesignAdvisor().MeasureAsync(shot, new CancellationToken(true)));
    }

    private static bool Overlaps(PixelRect a, PixelRect b) =>
        a.X < b.X + b.Width && b.X < a.X + a.Width && a.Y < b.Y + b.Height && b.Y < a.Y + a.Height;

    private static byte[] Png(int width, int height, Func<int, int, byte[]> bgra)
    {
        var bytes = new byte[width * height * 4];
        for (var y = 0; y < height; y++)
            for (var x = 0; x < width; x++) bgra(x, y).CopyTo(bytes, (y * width + x) * 4);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(BitmapSource.Create(width, height, 96, 96, PixelFormats.Bgra32, null, bytes, width * 4)));
        using var png = new MemoryStream();
        encoder.Save(png);
        return png.ToArray();
    }
}

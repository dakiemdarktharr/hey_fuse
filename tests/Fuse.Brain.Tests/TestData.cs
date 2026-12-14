using System.IO;
using System.Text.Json;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

internal static class TestData
{
    public const string DesignGuide = "CRITERIA\n{\"flaws\":[{\"title\":\"\"}]}";

    public static ClaudeBrain Brain(Func<BrainOptions, BrainOptions>? options = null, IReadOnlyDictionary<DesignApp, string>? guides = null, FakeAdvisor? advisor = null)
    {
        var o = new BrainOptions
        {
            ClaudePath = Path.Combine(AppContext.BaseDirectory, "FakeClaude.exe"),
            WorkingDirectory = Path.Combine(AppContext.BaseDirectory, "brain-cwd"),
            SilenceTimeout = TimeSpan.FromSeconds(20),
        };
        return new ClaudeBrain(advisor ?? new FakeAdvisor(), DesignGuide, guides, options?.Invoke(o) ?? o);
    }

    public static BrainRequest Ask(string text, RequestKind kind = RequestKind.Question, ScreenContext? screen = null, PixelRect? region = null, params string[] files) =>
        new(kind, text, screen, region, files, UiLanguage.Vietnamese);

    /// <summary>A 400x300 picture of an 800x600 area left of the primary monitor, so image and screen pixels never coincide.</summary>
    public static ScreenContext Screen(DesignApp app = DesignApp.PowerPoint, params UiElement[] elements) =>
        new(new Screenshot(Png(400, 300), 400, 300, new PixelRect(-800, 100, 800, 600)),
            new ForegroundApp(0, "POWERPNT", "Deck.pptx", app, null), elements);

    /// <summary>Each pixel holds its own position, so a crop can be checked exactly.</summary>
    public static byte[] Png(int width, int height)
    {
        var pixels = new byte[width * height * 4];
        for (var i = 0; i < width * height; i++)
        {
            pixels[i * 4] = (byte)(i % width);
            pixels[i * 4 + 1] = (byte)(i / width);
            pixels[i * 4 + 2] = (byte)(i % width >> 8);
            pixels[i * 4 + 3] = 255;
        }
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(BitmapSource.Create(width, height, 96, 96, PixelFormats.Bgra32, null, pixels, width * 4)));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return stream.ToArray();
    }

    public static async Task<List<BrainEvent>> AllAsync(this IBrain brain, BrainRequest request, CancellationToken ct = default)
    {
        var events = new List<BrainEvent>();
        await foreach (var e in brain.AskAsync(request, ct)) events.Add(e);
        return events;
    }

    public static string TextOf(this IEnumerable<BrainEvent> events) => string.Concat(events.OfType<BrainEvent.TextDelta>().Select(t => t.Text));
}

internal sealed class FakeAdvisor : IDesignAdvisor
{
    public Screenshot? Measured { get; private set; }

    public Task<string> MeasureAsync(Screenshot region, CancellationToken ct = default)
    {
        Measured = region;
        return Task.FromResult("CONTRAST 2.1:1");
    }

    public DesignReview ParseReview(string json, Screenshot region)
    {
        try { using var _ = JsonDocument.Parse(json); }
        catch (JsonException e) { throw new FormatException(e.Message); }
        return new DesignReview([], [], []);
    }
}

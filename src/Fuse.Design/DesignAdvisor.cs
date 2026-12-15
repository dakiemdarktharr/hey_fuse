using System.IO;
using Fuse.Contracts;

namespace Fuse.Design;

public sealed class DesignAdvisor : IDesignAdvisor
{
    /// <summary>Design criteria and review format, written to go into the model's system prompt.</summary>
    public static string Guide { get; } = Resource("design-guide.txt");

    /// <summary>The only values of <see cref="DesignFlaw.Principle"/> besides "". Stored by the skill log, so keys are never renamed.</summary>
    public static IReadOnlyList<string> Principles { get; } =
        ["contrast", "readability", "hierarchy", "alignment", "spacing", "type", "colour", "consistency", "balance", "clarity", "accuracy"];

    /// <summary>JSON schema of the review that <see cref="ParseReview"/> reads.</summary>
    public static string ReviewSchema { get; } = Resource("review.schema.json");

    /// <summary>Reports everything that was dropped or repaired in a model's review.</summary>
    public event Action<string>? Diagnostic;

    public Task<string> MeasureAsync(Screenshot region, CancellationToken ct = default) =>
        Task.Run(() => PixelMeasure.Describe(PixelMeasure.Analyze(region.Png, ct)), ct);

    public DesignReview ParseReview(string json, Screenshot region) =>
        ReviewParser.Parse(json, region.Width, region.Height, note => Diagnostic?.Invoke(note));

    private static string Resource(string name)
    {
        using var stream = typeof(DesignAdvisor).Assembly.GetManifestResourceStream(name)
            ?? throw new InvalidOperationException($"Missing embedded file {name}.");
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }
}

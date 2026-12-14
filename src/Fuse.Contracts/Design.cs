namespace Fuse.Contracts;

public sealed record PaletteColor(string Hex, string Role);
public sealed record Palette(string Name, IReadOnlyList<PaletteColor> Colors, string Why);

public enum FlawSeverity { Minor, Major, Critical }

/// <summary>A design problem and where it is, in image pixels of the reviewed region's crop, not the full screenshot.</summary>
public sealed record DesignFlaw(string Title, string Fix, FlawSeverity Severity, PixelRect Bounds);

/// <param name="PreviewSvg">Rendered locally as the thumbnail, so suggestions cost no image credits.</param>
public sealed record LayoutIdea(string Title, string Why, string PreviewSvg);

public sealed record DesignReview(IReadOnlyList<LayoutIdea> Ideas, IReadOnlyList<Palette> Palettes, IReadOnlyList<DesignFlaw> Flaws);

public interface IDesignAdvisor
{
    /// <summary>Facts measured from pixels (contrast, dominant colors, alignment), so the model does not have to guess them.</summary>
    Task<string> MeasureAsync(Screenshot region, CancellationToken ct = default);
    /// <summary>Validates and repairs model output. Throws <see cref="FormatException"/> when it cannot be used.</summary>
    DesignReview ParseReview(string json, Screenshot region);
}

/// <summary>Draft is the cheap default; Final is used only when the user keeps a result.</summary>
public enum ImageTier { Draft, Final }
public sealed record ImageRequest(string Prompt, ImageTier Tier, IReadOnlyList<byte[]> References, byte[]? Mask, bool Portrait);
/// <param name="CostUsd">Null when the source does not report a price, such as a signed-in Codex account.</param>
public sealed record GeneratedImage(byte[] Png, decimal? CostUsd);

public interface IImageGenerator
{
    bool IsConfigured { get; }
    Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default);
}

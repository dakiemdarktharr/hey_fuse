namespace Fuse.Contracts;

public sealed record PaletteColor(string Hex, string Role);
public sealed record Palette(string Name, IReadOnlyList<PaletteColor> Colors, string Why);

public enum FlawSeverity { Minor, Major, Critical }

/// <summary>A design problem and where it is, in image pixels of the reviewed region's crop, not the full screenshot.</summary>
/// <param name="Why">One short line: the principle and who it fails, shown when the user taps the flaw. Empty when the model gave none.</param>
/// <param name="Principle">A short stable name such as "contrast" or "alignment", used to count repeats in the private skill log. Empty when unknown.</param>
public sealed record DesignFlaw(string Title, string Fix, FlawSeverity Severity, PixelRect Bounds, string Why = "", string Principle = "")
{
    /// <summary>Current page members of a row or column check, including those away from its pin.</summary>
    [System.Text.Json.Serialization.JsonIgnore]
    public IReadOnlyList<string> ArrangementIds { get; init; } = [];
}

/// <param name="PreviewSvg">Rendered locally as the thumbnail, so suggestions cost no image credits.</param>
public sealed record LayoutIdea(string Title, string Why, string PreviewSvg);

public sealed record DesignReview(IReadOnlyList<LayoutIdea> Ideas, IReadOnlyList<Palette> Palettes, IReadOnlyList<DesignFlaw> Flaws);

/// <summary>What the user typed in the review's objection box to argue against one or more flaws, as written.</summary>
public sealed record Objection(string Text);

/// <summary>One message of the objection thread under a review, oldest first.</summary>
public sealed record ObjectionTurn(bool FromUser, string Text);

/// <param name="Text">Fuse's answer: one or two short sentences in English.</param>
/// <param name="Kept">Flaws the user may keep, numbered from 1 in the review's order. Fix leaves them out from now on.</param>
/// <param name="Confirm">A flaw Fuse still thinks should change; the box asks Keep or Fix for it, and the user's choice stays in the box.</param>
public sealed record ObjectionReply(string Text, IReadOnlyList<int> Kept, int? Confirm = null);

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

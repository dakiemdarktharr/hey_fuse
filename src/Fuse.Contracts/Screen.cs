namespace Fuse.Contracts;

public enum DesignApp { Unknown, PowerPoint, Blender, FigmaWeb, Canva }

public sealed record ForegroundApp(nint WindowHandle, string ProcessName, string WindowTitle, DesignApp App, string? ActiveTool)
{
    /// <summary>The web page shown in a browser or web app; null for other apps, or when it could not be read.</summary>
    public WebPage? Page { get; init; }
}

/// <param name="Bounds">The part of the page that shows, in screen pixels, without the browser's own bars.</param>
/// <param name="Pictures">Pictures on it that have no name, so they are not among the controls.</param>
public sealed record WebPage(PixelRect Bounds, IReadOnlyList<PixelRect> Pictures)
{
    /// <summary>Only the role and position, for checking a cleared label without adding empty names to the control list.</summary>
    public IReadOnlyList<(string Kind, PixelRect Bounds)> UnnamedControls { get; init; } = [];
}


/// <summary>A control reported by Windows UI Automation. Ids are only valid within the snapshot that produced them.</summary>
public sealed record UiElement(int Id, string Kind, string Name, PixelRect Bounds);

public sealed record ScreenContext(Screenshot Screenshot, ForegroundApp App, IReadOnlyList<UiElement> Elements);

public interface IScreenCapture
{
    /// <summary>Captures the monitor containing the point. Fuse's own windows are never in the image.</summary>
    Task<Screenshot> CaptureMonitorAsync(PixelPoint at, CancellationToken ct = default);
    Task<Screenshot> CaptureRegionAsync(PixelRect region, CancellationToken ct = default);
}

public interface IScreenReader
{
    /// <summary>Returns whatever was found within the budget; a huge web page must not stall an answer.</summary>
    Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> ReadAsync(PixelPoint at, TimeSpan budget, CancellationToken ct = default);
}

/// <summary>Turns a model's answer into an exact place: a listed control when one matches, otherwise the image point.</summary>
public interface IPointResolver
{
    PixelRect Resolve(ScreenContext context, PointTarget target);
}

/// <param name="ElementId">Preferred when the model named a listed control.</param>
public sealed record PointTarget(int? ElementId, PixelPoint ImagePoint, string Label);

namespace Fuse.Contracts;

public enum RequestKind { Question, RegionSuggestions, LiveGuidance, EditPlan }

/// <param name="Region">The circled area in screen pixels, if any.</param>
/// <param name="Attachments">Files the user dropped in, such as interview transcripts or references.</param>
public sealed record BrainRequest(
    RequestKind Kind, string Text, ScreenContext? Screen, PixelRect? Region,
    IReadOnlyList<string> Attachments, UiLanguage Language);

public abstract record BrainEvent
{
    public sealed record TextDelta(string Text) : BrainEvent;
    public sealed record Point(PointTarget Target) : BrainEvent;
    public sealed record Mark(ScreenMark Value) : BrainEvent;
    public sealed record Suggestions(DesignReview Review) : BrainEvent;
    public sealed record Plan(EditPlan Value) : BrainEvent;
    public sealed record Completed : BrainEvent;
    /// <param name="UserMessage">Plain and specific: what failed and what the user can do.</param>
    public sealed record Failed(string UserMessage, string Detail) : BrainEvent;
}

public enum MarkKind { Circle, Box, Arrow, Underline, Highlight, Note }

/// <summary>A drawing over the screen. Bounds are image pixels of the request's screenshot.</summary>
public sealed record ScreenMark(MarkKind Kind, PixelRect Bounds, string? Text, string? ColorHex);

public interface IBrain : IAsyncDisposable
{
    /// <summary>Streams events as they arrive. Failures arrive as <see cref="BrainEvent.Failed"/>; only cancellation throws.</summary>
    IAsyncEnumerable<BrainEvent> AskAsync(BrainRequest request, CancellationToken ct = default);
}

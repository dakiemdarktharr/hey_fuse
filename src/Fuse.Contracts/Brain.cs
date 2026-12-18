namespace Fuse.Contracts;

/// <summary><see cref="Objection"/>: the user argues against flaws of <see cref="BrainRequest.Review"/>; the answer is one <see cref="BrainEvent.ObjectionAnswered"/>.</summary>
public enum RequestKind { Question, RegionSuggestions, LiveGuidance, EditPlan, Objection }

/// <param name="Region">The circled area in screen pixels, if any.</param>
/// <param name="Attachments">Files the user dropped in, such as interview transcripts or references.</param>
/// <param name="Document">What the app's editor described, from <see cref="IAppEditor.DescribeAsync"/>.</param>
/// <param name="Review">For an objection: the review being argued about. Its flaws are numbered from 1 in this order.</param>
/// <param name="Thread">For an objection: the earlier messages about this review, oldest first, without the new one in Text.</param>
/// <param name="Brand">What was learned earlier about this project's brand, such as "Xanh #1D4ED8 là màu chính". Suggestions keep it unless the user asks otherwise.</param>
/// <param name="Findings">What Text refers to and Claude wrote earlier from the screen: flaws to fix, or a chosen layout. Data only, never the user's own words.</param>
public sealed record BrainRequest(
    RequestKind Kind, string Text, ScreenContext? Screen, PixelRect? Region,
    IReadOnlyList<string> Attachments, UiLanguage Language, string? Document = null, IReadOnlyList<string>? Brand = null,
    DesignReview? Review = null, IReadOnlyList<ObjectionTurn>? Thread = null, string? Findings = null);

public abstract record BrainEvent
{
    public sealed record TextDelta(string Text) : BrainEvent;
    public sealed record Point(PointTarget Target) : BrainEvent;
    public sealed record Mark(ScreenMark Value) : BrainEvent;
    public sealed record Suggestions(DesignReview Review) : BrainEvent;
    public sealed record Plan(EditPlan Value) : BrainEvent;
    /// <summary>The answer to an objection. Flaw numbers outside the review are dropped before this is raised.</summary>
    public sealed record ObjectionAnswered(ObjectionReply Reply) : BrainEvent;
    /// <summary>The answer needs a generated picture. The app turns this into an <see cref="ImageRequest"/>.</summary>
    /// <param name="UsesScreen">Send the circled area as the reference image.</param>
    public sealed record ImageNeeded(string Prompt, bool Portrait, bool UsesScreen) : BrainEvent;
    /// <summary>
    /// Claude wants to search the web after seeing the user's screen. The query may carry private text, so the user decides.
    /// The answer waits until <paramref name="Decide"/> is called once; cancelling the request counts as Deny.
    /// </summary>
    public sealed record SearchApproval(string Query, Action<SearchPermission> Decide) : BrainEvent;
    public sealed record Completed : BrainEvent;
    /// <param name="UserMessage">Plain and specific: what failed and what the user can do.</param>
    public sealed record Failed(string UserMessage, string Detail) : BrainEvent;
}

public enum SearchPermission { Deny, Once, Conversation }

public enum MarkKind { Circle, Box, Arrow, Underline, Highlight, Note }

/// <summary>
/// A drawing over the screen. Bounds are image pixels of the request's screenshot and always cover the thing being marked:
/// for an arrow, what it points at. The overlay chooses where the tail starts.
/// </summary>
public sealed record ScreenMark(MarkKind Kind, PixelRect Bounds, string? Text, string? ColorHex);

public interface IBrain : IAsyncDisposable
{
    /// <summary>Streams events as they arrive. Failures arrive as <see cref="BrainEvent.Failed"/>; only cancellation throws.</summary>
    IAsyncEnumerable<BrainEvent> AskAsync(BrainRequest request, CancellationToken ct = default);
}

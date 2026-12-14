namespace Fuse.Contracts;

public enum MascotMood { Hidden, Idle, Listening, Thinking, Talking, Pointing, Happy, Confused }

/// <summary>Everything Fuse draws. Safe to call from any thread. Never takes focus unless the user types or clicks in it.</summary>
public interface IOverlay
{
    void SetCursorGlow(bool on);
    void AddTrailPoint(PixelPoint point);
    void ClearTrail();
    void SetMood(MascotMood mood);
    Task PointAtAsync(PixelRect target, string label, CancellationToken ct = default);
    void ShowMarks(Screenshot source, IReadOnlyList<ScreenMark> marks);
    void ClearMarks();
    void AppendReply(string text);
    void ShowReview(DesignReview review, Screenshot region);
    /// <summary>Small text box by the cursor. Null when dismissed.</summary>
    Task<string?> AskForTextAsync(PixelPoint near, CancellationToken ct = default);
    /// <summary>One approval for the whole plan.</summary>
    Task<bool> ConfirmPlanAsync(EditPlan plan, CancellationToken ct = default);
    /// <summary>The recreate-and-annotate board for large loops. Null when dismissed.</summary>
    Task<ReferenceBoardResult?> OpenBoardAsync(ScreenContext context, PixelRect region, CancellationToken ct = default);
    void ShowError(string userMessage);
}

/// <param name="Image">The arranged and annotated reference.</param>
/// <param name="Changes">Plain-language list of what was moved, deleted or noted.</param>
public sealed record ReferenceBoardResult(Screenshot Image, IReadOnlyList<string> Changes);

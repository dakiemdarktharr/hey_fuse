namespace Fuse.Contracts;

public enum MascotMood { Hidden, Idle, Listening, Thinking, Talking, Pointing, Happy, Confused, Wink, Surprised }

/// <summary>
/// Fuse's three functions are Adjust, Ask and Terms. Review, which looks at the window the user is working in, and Region, which lets them
/// draw a loop without holding keys, are commands in the box that Ask opens.
/// </summary>
public enum MenuChoice { Ask, Review, Region, Adjust, Terms }

/// <summary>Everything Fuse draws. Safe to call from any thread. Never takes focus unless the user types or clicks in it.</summary>
public interface IOverlay
{
    void SetCursorGlow(bool on);
    void AddTrailPoint(PixelPoint point);
    void ClearTrail();
    /// <summary>The user drew but did not close the loop, so nothing happens: the trail fades with a short hint instead of vanishing.</summary>
    void ShowMissedLoop() => ClearTrail();
    void SetMood(MascotMood mood);
    Task PointAtAsync(PixelRect target, string label, CancellationToken ct = default);
    void ShowMarks(Screenshot source, IReadOnlyList<ScreenMark> marks);
    void ClearMarks();
    /// <summary>Clears the previous reply and shows that Fuse is working until text arrives.</summary>
    void BeginReply();
    void AppendReply(string text);
    /// <summary>Longer work with a cancel button, such as making a picture. Null hides it.</summary>
    void ShowProgress(string? message);
    /// <summary>Like <see cref="ShowProgress(string?)"/> when the share done is known, from 0 to 1, such as a download.</summary>
    void ShowProgress(string message, double done);
    void ShowReview(DesignReview review, Screenshot region);
    /// <summary>
    /// Fuse's answer under the user's objection, in the box below the review. The flaws in <see cref="ObjectionReply.Kept"/> are marked
    /// kept and left out of Fix. The thread stays until a new review replaces it.
    /// </summary>
    void ShowObjectionReply(ObjectionReply reply);
    /// <summary>Small text box by the cursor that also accepts dropped files. Null when dismissed.</summary>
    Task<TypedRequest?> AskForTextAsync(PixelPoint near, CancellationToken ct = default);
    /// <summary>One approval for the whole plan.</summary>
    Task<bool> ConfirmPlanAsync(EditPlan plan, CancellationToken ct = default);
    /// <summary>Shows progress while a plan runs. When every step is finished, offers one undo for the whole plan.</summary>
    void ShowPlanProgress(EditPlan plan, int finishedSteps);
    /// <summary>Shows the exact query before anything is sent. Dismissing means Deny.</summary>
    Task<SearchPermission> ConfirmSearchAsync(string query, CancellationToken ct = default);
    /// <summary>
    /// Before a picture of the screen goes to the picture maker, another company than Claude's: shows exactly that picture and the words
    /// sent with it. Dismissing means no. An overlay that cannot ask never lets it go.
    /// </summary>
    Task<bool> ConfirmPictureAsync(Screenshot picture, string prompt, CancellationToken ct = default) => Task.FromResult(false);
    /// <summary>One plain question before Fuse does something that reaches other people or loses something. Dismissing means no; an overlay that cannot ask never agrees.</summary>
    Task<bool> ConfirmAsync(string question, CancellationToken ct = default) => Task.FromResult(false);
    /// <summary>Dismissing means Discard.</summary>
    Task<ImageChoice> ShowImageAsync(GeneratedImage image, CancellationToken ct = default);
    /// <summary>The recreate-and-annotate board for large loops. Null when dismissed.</summary>
    Task<ReferenceBoardResult?> OpenBoardAsync(ScreenContext context, PixelRect region, CancellationToken ct = default);
    void ShowError(string userMessage);
    /// <summary>After a plan finished: the same area before and after, offered from the done bubble next to Undo. Both are crops in the same image pixels.</summary>
    void OfferComparison(Screenshot before, Screenshot after);
    /// <summary>While true, Tia's menu offers Undo for the last plan (raising <see cref="UndoRequested"/>), even after the done bubble has closed.</summary>
    void SetUndoAvailable(bool available);
    /// <summary>Once, after the first-launch language choice: how to call Fuse. <paramref name="problems"/> lists what is not ready (such as Claude Code missing), plainly, or is empty.</summary>
    void ShowWelcome(IReadOnlyList<string> problems);
    /// <summary>What the text box can do besides asking: matched as the user types, and the first ones offered in an empty box. Replaces the previous list.</summary>
    void SetCommands(IReadOnlyList<CommandEntry> commands);
    /// <summary>Like <see cref="SetCommands(IReadOnlyList{CommandEntry})"/>; with <paramref name="listAll"/> an empty box lists every command instead of two, for someone new to Fuse.</summary>
    void SetCommands(IReadOnlyList<CommandEntry> commands, bool listAll) => SetCommands(commands);

    /// <summary>The panel that connects Fuse to Claude Code, step by step. Calling it again moves it to the given step; null closes it.</summary>
    void ShowClaudeSetup(ClaudeSetup? setup);
    /// <summary>The first-launch practice on a sample picture, one step at a time; null ends it.</summary>
    void ShowTutorial(TutorialStep? step);
    /// <summary>Tia appears for a few seconds with one line, such as after an update, then goes back to rest.</summary>
    void ShowHello(string text);
    /// <summary>The diagnostics panel. Rows with an action act when clicked; the panel has two buttons, copy report and open log.</summary>
    void ShowDiagnostics(IReadOnlyList<DiagnosticRow> rows);
    /// <summary>What was found out since, for the diagnostics panel. Nothing happens when the user has closed it or is looking at something else.</summary>
    void UpdateDiagnostics(IReadOnlyList<DiagnosticRow> rows);
    /// <summary>
    /// Opens the editor on a rebuilt screen: elements can be moved, resized, retyped and given a motion; a loop drawn in it marks an
    /// area and opens the note box, which takes text and pasted pictures. Enter in the note box raises <see cref="MockupRevisionRequested"/>
    /// and shows the fuse cord until <see cref="UpdateMockup"/> or <see cref="ShowMockupProblem"/>.
    /// </summary>
    void ShowMockup(Mockup mockup);
    /// <summary>
    /// The editor on a rebuild of a reviewed area, with the review's flaws pinned where they are (their bounds are in the same image
    /// pixels as the mockup's source) so the user can fix them by hand. The pins are notes only and never part of the copied picture.
    /// </summary>
    void ShowMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws) => ShowMockup(mockup);
    /// <param name="say">One line in the editor's strip, such as how many changes landed; null for none.</param>
    void ShowMockup(Mockup mockup, IReadOnlyList<DesignFlaw> flaws, string? say) => ShowMockup(mockup, flaws);
    /// <summary>As <see cref="ShowMockup(Mockup, IReadOnlyList{DesignFlaw}, string?)"/>, and says whether it worked.</summary>
    /// <returns>
    /// True once the editor is on the screen; false when it could not be drawn, which the user has then been told. Any other failure is
    /// thrown, and so is a cancellation that came before the editor was opened, which then stays shut.
    /// </returns>
    Task<bool> ShowMockupAsync(Mockup mockup, IReadOnlyList<DesignFlaw> flaws, string? say, CancellationToken ct = default);
    /// <summary>Replaces the editor's mockup with the changed one and shows the summary; the user's earlier version stays one undo away.</summary>
    void UpdateMockup(MockupChange change);
    /// <summary>Ends the wait in the editor with a message; the mockup stays as it was.</summary>
    void ShowMockupProblem(string userMessage);

    /// <summary>These may be raised on the UI thread; handlers must return quickly.</summary>
    event Action<LayoutIdea>? IdeaChosen;
    /// <summary>The user picked an entry in the menu opened by clicking Tia.</summary>
    event Action<MenuChoice>? MenuChosen;
    /// <summary>The user approved fixing these flaws from the review. No further confirmation is needed.</summary>
    event Action<IReadOnlyList<DesignFlaw>>? FixRequested;
    /// <summary>The user wants the review on the screen as a rebuild they can adjust. The panel is closed by then.</summary>
    event Action? RebuildRequested;
    /// <summary>The user finished the step being pointed at and wants the next one.</summary>
    event Action? NextStepRequested;
    event Action? CancelRequested;
    event Action? UndoRequested;
    event Action? NewConversationRequested;
    /// <summary>The user chose a command from the text box, by its <see cref="CommandEntry.Id"/>. The typed text is discarded.</summary>
    event Action<string>? CommandChosen;
    /// <summary>A diagnostics row was clicked, by its <see cref="DiagnosticRow.ActionId"/>.</summary>
    event Action<string>? DiagnosticAction;
    event Action? CopyReportRequested;
    event Action? OpenLogRequested;
    event Action<MockupRevision>? MockupRevisionRequested;
    /// <summary>An editor closed; counts only, raised whether or not usage stats are on.</summary>
    event Action<MockupSession>? MockupClosed;
    /// <summary>The user copied a live page for their own AI: the page as it was, and as they want it. Fuse can check later whether it got there.</summary>
    event Action<Mockup, Mockup>? MockupCopied { add { } remove { } }
    /// <summary>A button in the Claude setup panel.</summary>
    event Action<ClaudeSetupAction>? ClaudeSetupChosen;
    /// <summary>The user left the practice before its end.</summary>
    event Action? TutorialSkipped;
    /// <summary>The user sent text from the objection box under the open review.</summary>
    event Action<Objection>? ObjectionSent;
}

/// <param name="Files">Full paths of files dropped into the box.</param>
public sealed record TypedRequest(string Text, IReadOnlyList<string> Files);

public enum ImageChoice { Use, TryAgain, Discard }

/// <param name="Image">The arranged and annotated reference.</param>
/// <param name="Changes">Plain-language list of what was moved, deleted or noted.</param>
public sealed record ReferenceBoardResult(Screenshot Image, IReadOnlyList<string> Changes);

/// <param name="Label">Shown on the chip.</param>
/// <param name="Words">What the user may type for it, Vietnamese and English; matched accent- and case-blind from the start of a word.</param>
/// <param name="EmptyBoxRank">Offered in an empty box when greater than 0, lower first, at most two. 0 means only when typed.</param>
public sealed record CommandEntry(string Id, string Label, IReadOnlyList<string> Words, int EmptyBoxRank = 0);

/// <param name="Text">One plain line, such as "Claude Code 2.1, signed in".</param>
/// <param name="ActionId">Raised by <see cref="IOverlay.DiagnosticAction"/> when the row is clicked; null for a row that only informs.</param>
public sealed record DiagnosticRow(string Id, string Text, bool IsProblem, string? ActionId = null);

public enum ClaudeSetupStage { Checking, NotInstalled, Installing, NotSignedIn, SigningIn, Ready, Failed }

/// <summary>What the setup panel shows: one stage, its one action, and for <see cref="ClaudeSetupStage.Failed"/> what went wrong.</summary>
/// <param name="Done">Share of an install that is done, 0 to 1, when known.</param>
/// <param name="Problem">What failed and what to do.</param>
/// <param name="Version">Claude Code's version once found.</param>
public sealed record ClaudeSetup(ClaudeSetupStage Stage, double? Done = null, string? Problem = null, string? Version = null);

/// <summary>Install runs Anthropic's official installer; SignIn opens Claude's sign-in in the browser; Later closes the panel, which "kết nối claude" reopens.</summary>
public enum ClaudeSetupAction { Install, SignIn, Retry, Later }

/// <summary>The practice: hold the keys, circle on the sample, then read the review. Done says where to find everything else.</summary>
public enum TutorialStep { HoldKeys, Circle, ReadReview, Done }

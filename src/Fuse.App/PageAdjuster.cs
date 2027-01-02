using Fuse.Contracts;
using Fuse.Overlay.Mockups;

namespace Fuse.App;

/// <summary>What one attempt to adjust came to. For usage stats, which send the word in snake case, such as "no_window".</summary>
internal enum AdjustOutcome
{
    /// <summary>First, so that anything not said otherwise is one.</summary>
    Error,
    NoWindow,
    Covered,
    NoParts,
    Cancelled,
    /// <summary>The editor is on the screen. Says nothing about what the user then did in it.</summary>
    Success,
}

/// <summary>
/// The page in front, at once as parts to drag, without any AI. When the user copied changes of this same page before, it also says which
/// of them their AI has made, with what is left pinned on the page.
/// </summary>
internal sealed class PageAdjuster : IDisposable
{
    internal const string SaysNothing = "This window doesn't tell Windows what is in it, so Fuse can't take it apart.";
    private const int MostCopied = 8;
    /// <summary>Longer than for a question: here every part counts, and nothing else is waited for.</summary>
    private static readonly TimeSpan PageBudget = TimeSpan.FromMilliseconds(1500);

    private readonly IOverlay _overlay;
    private readonly IScreenReader _reader;
    private readonly Func<nint> _window;
    private readonly Func<PixelRect?> _bounds;
    private readonly Func<nint, PixelRect, CancellationToken, Task<Screenshot>> _capture;
    private readonly Action<string> _log;
    private readonly Action<string, IReadOnlyDictionary<string, object?>?> _track;
    /// <summary>What the user copied for their own AI and Fuse has not yet seen done: the page before, and as they want it.</summary>
    private readonly List<Copy> _copied = [];

    private sealed record Copy(Mockup Before, Mockup Wanted)
    {
        /// <summary>Parts that a later copy, done and gone from the list, asked something else of.</summary>
        public HashSet<string> Overtaken { get; } = [];
        public Dictionary<string, string> Labels { get; } = LiveCheck.RequestedLabels(Before, Wanted);
    }

    public PageAdjuster(IOverlay overlay, IScreenReader reader, Func<nint> window, Func<PixelRect?> bounds,
        Func<nint, PixelRect, CancellationToken, Task<Screenshot>> capture, Action<string> log, Action<string, IReadOnlyDictionary<string, object?>?> track)
    {
        (_overlay, _reader, _window, _bounds, _capture, _log, _track) = (overlay, reader, window, bounds, capture, log, track);
        overlay.MockupCopied += OnCopied;
    }

    /// <summary>Said of a window that cannot be taken apart: why, and what to do instead.</summary>
    public required string NoParts { get; init; }

    /// <summary>The main window a window belongs to, which is how the reader names a dialog.</summary>
    internal Func<nint, nint> MainWindow { get; init; } = Desktop.MainWindow;

    private void OnCopied(Mockup before, Mockup wanted)
    {
        lock (_copied)
        {
            // The same editor copied again: the newer wish counts.
            _copied.RemoveAll(c => ReferenceEquals(c.Before, before));
            _copied.Add(new(before, wanted));
            if (_copied.Count > MostCopied) _copied.RemoveAt(0);
        }
    }

    /// <summary>
    /// Which way of counting an "adjust" event follows. Events without it come from 1.0.0 and before: their "ok" also covers failures, and
    /// an attempt without a window is missing. The app version can't tell them apart, since a build made without -p:Version said 1.0.0 too,
    /// and neither can the day of arrival, since unsent events wait on the PC. Raise it when an outcome or what counts as an attempt changes.
    /// </summary>
    internal const int Counting = 2;

    /// <summary>One attempt. However it ends, it is counted once, also when it was called off before it began.</summary>
    public async Task AdjustAsync(CancellationToken ct)
    {
        var started = Environment.TickCount64;
        var outcome = AdjustOutcome.Error;
        var parts = 0;
        try
        {
            ct.ThrowIfCancellationRequested();
            var handle = _window();
            if (_bounds() is not { } window)
            {
                _overlay.ShowError("No window is open to adjust. Open your page, then try again.");
                outcome = AdjustOutcome.NoWindow;
                return;
            }
            var shooting = _capture(handle, window, ct);
            var reading = _reader.ReadAsync(window.Center, PageBudget, ct);
            await Task.WhenAll(shooting, reading);
            var (app, elements) = await reading;
            if (handle != 0 && app.WindowHandle != handle && app.WindowHandle == MainWindow(handle))
                // A dialog. Only it is in the picture, so what is visible of the window behind it stays out.
                (app, elements) = (app with { Page = null }, [.. elements.Where(e => window.Contains(e.Bounds.Center))]);
            else if (handle != 0 && app.WindowHandle != handle)
            {
                _overlay.ShowError("Another window lies over your page. Move it away, then try again.");
                outcome = AdjustOutcome.Covered;
                return;
            }
            var shot = await shooting;
            var page = await Task.Run(() => LivePage.Build(shot, app, elements), ct);
            if (page is null)
            {
                _overlay.ShowError(NoParts);
                outcome = AdjustOutcome.NoParts;
                return;
            }
            parts = page.Elements.Count;
            (Copy Copy, HashSet<string> Overtaken, Dictionary<string, string> Labels)[] copied;
            lock (_copied) copied = [.. _copied.Select(c => (c, c.Overtaken.ToHashSet(), new Dictionary<string, string>(c.Labels)))];
            var checks = await Task.Run(() => copied.Select(c => (c.Copy, Result: Check(c.Copy, c.Overtaken, c.Labels, copied.Select(l => l.Copy), page))).Where(c => c.Result is not null).ToArray(), ct);
            int landed = checks.Sum(c => c.Result!.Landed), wanted = checks.Sum(c => c.Result!.Wanted), unknown = checks.Sum(c => c.Result!.Unknown);
            // Two copies miss the same lost button.
            DesignFlaw[] left = [.. checks.SelectMany(c => c.Result!.Left).Distinct()];
            var say = Say(landed, wanted, unknown, left.Length > 0);
            if (!await _overlay.ShowMockupAsync(page, left, say, ct))
            {
                _log($"Page taken apart into {parts} parts, but its editor could not be opened.");
                return;
            }
            outcome = AdjustOutcome.Success;
            // Notes are judged by the user, once; what is measured stays until it is there. Only now that it was seen.
            lock (_copied)
                foreach (var done in checks.Where(c => c.Result!.Landed == c.Result.Wanted && c.Result.OutOfView == 0 && c.Result.Left.All(l => l.Severity != FlawSeverity.Critical)))
                {
                    // An older wish must not come back because the one that replaced it is done.
                    foreach (var older in _copied.TakeWhile(c => c != done.Copy)) older.Overtaken.UnionWith(LiveCheck.Overtaken(older.Before, older.Wanted, done.Copy.Before, done.Copy.Wanted, older.Labels));
                    foreach (var other in _copied.Where(c => c != done.Copy))
                        LiveCheck.RememberChanges(other.Before, done.Copy.Before, done.Copy.Wanted, other.Labels, other.Overtaken);
                    _copied.Remove(done.Copy);
                }
            _log($"Page taken apart: {parts} parts in {Environment.TickCount64 - started} ms{(checks.Length > 0 ? $", {landed} of {wanted} changes landed" : "")}.");
        }
        // One nobody asked for is a part of Fuse that gave up: an error, as the user is told.
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            outcome = AdjustOutcome.Cancelled;
            throw;
        }
        finally
        {
            _track("adjust", new Dictionary<string, object?> { ["parts"] = parts, ["ms"] = Environment.TickCount64 - started, ["outcome"] = outcome, ["counting"] = Counting });
        }
    }

    private static LiveCheck.Result? Check(Copy copy, HashSet<string> overtaken, Dictionary<string, string> labels, IEnumerable<Copy> copies, Mockup page)
    {
        var later = false;
        foreach (var other in copies)
        {
            if (ReferenceEquals(copy, other)) { later = true; continue; }
            if (later) overtaken.UnionWith(LiveCheck.Overtaken(copy.Before, copy.Wanted, other.Before, other.Wanted, labels));
            LiveCheck.RememberChanges(copy.Before, other.Before, other.Wanted, labels, overtaken);
        }
        return LiveCheck.Compare(copy.Before, copy.Wanted, page, overtaken, labels);
    }

    /// <summary>What the check came to, in one line; null when there is nothing to say.</summary>
    internal static string? Say(int landed, int wanted, int unknown, bool isSomethingLeft)
    {
        var cannot = unknown == 0 ? null : unknown == 1 ? "1 change can't be checked." : $"{unknown} changes can't be checked.";
        if (wanted == 0) return cannot ?? (isSomethingLeft ? "What to look at is pinned on the page." : null);
        if (landed == wanted && !isSomethingLeft && cannot is null) return "Every change is there.";
        return $"{landed} of {wanted} changes are there." + (cannot is null ? "" : " " + cannot);
    }

    public void Dispose() => _overlay.MockupCopied -= OnCopied;
}

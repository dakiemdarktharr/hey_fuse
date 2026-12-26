using Fuse.Contracts;
using Fuse.Overlay.Mockups;

namespace Fuse.App;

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
    private readonly List<(Mockup Before, Mockup Wanted)> _copied = [];

    public PageAdjuster(IOverlay overlay, IScreenReader reader, Func<nint> window, Func<PixelRect?> bounds,
        Func<nint, PixelRect, CancellationToken, Task<Screenshot>> capture, Action<string> log, Action<string, IReadOnlyDictionary<string, object?>?> track)
    {
        (_overlay, _reader, _window, _bounds, _capture, _log, _track) = (overlay, reader, window, bounds, capture, log, track);
        overlay.MockupCopied += OnCopied;
    }

    /// <summary>Said of a window that cannot be taken apart: why, and what to do instead.</summary>
    public required string NoParts { get; init; }

    private void OnCopied(Mockup before, Mockup wanted)
    {
        lock (_copied)
        {
            // The same editor copied again: the newer wish counts.
            _copied.RemoveAll(c => ReferenceEquals(c.Before, before));
            _copied.Add((before, wanted));
            if (_copied.Count > MostCopied) _copied.RemoveAt(0);
        }
    }

    public async Task AdjustAsync(CancellationToken ct)
    {
        var handle = _window();
        if (_bounds() is not { } window)
        {
            _overlay.ShowError("No window is open to adjust. Open your page, then try again.");
            return;
        }
        var started = Environment.TickCount64;
        var outcome = "ok";
        var parts = 0;
        try
        {
            var shooting = _capture(handle, window, ct);
            var reading = _reader.ReadAsync(window.Center, PageBudget, ct);
            await Task.WhenAll(shooting, reading);
            var (app, elements) = await reading;
            if (handle != 0 && app.WindowHandle != handle)
            {
                outcome = "covered";
                _overlay.ShowError("Another window lies over your page. Move it away, then try again.");
                return;
            }
            var shot = await shooting;
            var page = await Task.Run(() => LivePage.Build(shot, app, elements), ct);
            if (page is null)
            {
                outcome = "no_parts";
                _overlay.ShowError(NoParts);
                return;
            }
            parts = page.Elements.Count;
            (Mockup Before, Mockup Wanted)[] copied;
            lock (_copied) copied = [.. _copied];
            var checks = await Task.Run(() => copied.Select(c => (Copy: c, Result: LiveCheck.Compare(c.Before, c.Wanted, page))).Where(c => c.Result is not null).ToArray(), ct);
            int landed = checks.Sum(c => c.Result!.Landed), wanted = checks.Sum(c => c.Result!.Wanted);
            DesignFlaw[] left = [.. checks.SelectMany(c => c.Result!.Left)];
            // Notes are judged by the user, once; what is measured stays until it is there.
            lock (_copied)
                foreach (var done in checks.Where(c => c.Result!.Landed == c.Result.Wanted && c.Result.Left.All(l => l.Severity != FlawSeverity.Critical))) _copied.Remove(done.Copy);
            _overlay.ShowMockup(page, left, checks.Length == 0 ? null : landed == wanted && left.Length == 0 ? "Every change is there." : $"{landed} of {wanted} changes are there.");
            _log($"Page taken apart: {parts} parts in {Environment.TickCount64 - started} ms{(checks.Length > 0 ? $", {landed} of {wanted} changes landed" : "")}.");
        }
        catch (OperationCanceledException)
        {
            outcome = "cancelled";
            throw;
        }
        finally
        {
            _track("adjust", new Dictionary<string, object?> { ["parts"] = parts, ["ms"] = Environment.TickCount64 - started, ["outcome"] = outcome });
        }
    }

    public void Dispose() => _overlay.MockupCopied -= OnCopied;
}

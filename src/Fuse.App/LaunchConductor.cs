using Fuse.Contracts;

namespace Fuse.App;

/// <summary>
/// All the launch edition does: a click on the island, or the summon keys held and let go, takes the page in front apart to adjust it.
/// One page at a time; asking again starts over, and while the editor is open asking does nothing.
/// </summary>
internal sealed class LaunchConductor : IDisposable
{
    internal const string NoParts = PageAdjuster.SaysNothing + " Open the page in a browser such as Chrome or Edge, then try again.";
    private static readonly TimeSpan WarmUp = TimeSpan.FromMilliseconds(800);

    private readonly IActivationSource _keys;
    private readonly IOverlay _overlay;
    private readonly IScreenReader _reader;
    private readonly PageAdjuster _adjuster;
    private readonly Func<bool> _isEditing;
    private readonly Func<Exception, string?> _userMessage;
    private readonly Action<string> _log;
    private readonly Action<string, IReadOnlyDictionary<string, object?>?> _track;
    private readonly Lock _lock = new();
    private CancellationTokenSource? _stop;
    private Task _job = Task.CompletedTask;
    private bool _isDisposed;

    /// <param name="isEditing">The editor is open.</param>
    /// <param name="userMessage">Turns a failure of the parts into a message for the user, or null when it has none.</param>
    public LaunchConductor(IActivationSource keys, IOverlay overlay, IScreenReader reader, PageAdjuster adjuster, Func<bool> isEditing,
        Func<Exception, string?> userMessage, Action<string> log, Action<string, IReadOnlyDictionary<string, object?>?> track)
    {
        (_keys, _overlay, _reader, _adjuster, _isEditing, _userMessage, _log, _track) = (keys, overlay, reader, adjuster, isEditing, userMessage, log, track);
        keys.Started += OnStarted;
        keys.Ended += OnEnded;
        overlay.MenuChosen += OnChosen;
        overlay.MockupClosed += OnClosed;
    }

    /// <summary>The newest job. Never faults.</summary>
    internal Task Job { get { lock (_lock) return _job; } }

    private void OnStarted(PixelPoint at)
    {
        _track("summoned", null);
        _overlay.SetMood(MascotMood.Listening);
        _ = WarmUpAsync(at);
    }

    /// <summary>Browsers list their page only once somebody has asked, so the asking starts while the keys are still held.</summary>
    private async Task WarmUpAsync(PixelPoint at)
    {
        try
        {
            await _reader.ReadAsync(at, WarmUp);
        }
        catch (Exception e)
        {
            // Adjusting runs into the same problem and tells the user.
            _log($"Preparing failed: {e.Message}");
        }
    }

    private void OnEnded(ActivationEnd end)
    {
        if (end == ActivationEnd.Cancelled) _overlay.SetMood(Job.IsCompleted ? MascotMood.Idle : MascotMood.Thinking);
        else Adjust();
    }

    private void OnChosen(MenuChoice choice)
    {
        if (choice == MenuChoice.Adjust) Adjust();
    }

    /// <summary>"copies_for_ai" counts what reached the clipboard. Whether it was pasted anywhere, or the page then changed, Fuse cannot know.</summary>
    private void OnClosed(MockupSession m) => _track("editor_closed", new Dictionary<string, object?>
    {
        ["moves"] = m.Moves, ["resizes"] = m.Resizes, ["retypes"] = m.Retypes, ["motions"] = m.MotionsSet, ["notes"] = m.Notes,
        ["pins_done"] = m.PinsDone, ["copies_for_ai"] = m.Copies, ["open_s"] = (long)m.Open.TotalSeconds,
    });

    private void Adjust()
    {
        // Fuse's own editor lies over the page: there is nothing new to take apart until it is closed.
        if (_isEditing())
        {
            _overlay.SetMood(MascotMood.Idle);
            return;
        }
        lock (_lock)
        {
            if (_isDisposed) return;
            _stop?.Cancel();
            var stop = _stop = new CancellationTokenSource();
            var before = _job;
            _job = Task.Run(() => RunAsync(before, stop));
        }
    }

    private async Task RunAsync(Task before, CancellationTokenSource stop)
    {
        await before; // another RunAsync, so it never throws
        var mood = MascotMood.Idle;
        try
        {
            if (!stop.IsCancellationRequested) _overlay.SetMood(MascotMood.Thinking);
            // Also when called off already: every attempt is counted, and that is done there.
            await _adjuster.AdjustAsync(stop.Token);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested)
        {
        }
        catch (Exception e)
        {
            _log(e.ToString());
            _track("error_shown", new Dictionary<string, object?> { ["type"] = Usage.Name(e.GetType().Name) });
            _overlay.ShowError(_userMessage(e) ?? "Something went wrong and Fuse couldn't take the page apart. Try again.");
            mood = MascotMood.Confused;
        }
        finally
        {
            _overlay.SetMood(mood);
            lock (_lock)
            {
                if (_stop == stop) _stop = null;
                stop.Dispose();
            }
        }
    }

    public void Dispose()
    {
        lock (_lock)
        {
            _isDisposed = true;
            _stop?.Cancel();
        }
        _keys.Started -= OnStarted;
        _keys.Ended -= OnEnded;
        _overlay.MenuChosen -= OnChosen;
        // Not MockupClosed: Fuse puts its parts away in the reverse order of making them, so an editor still open closes, and is counted, after this.
        _adjuster.Dispose();
    }
}

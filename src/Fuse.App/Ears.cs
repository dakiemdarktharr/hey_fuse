using Fuse.Contracts;

namespace Fuse.App;

/// <summary>
/// Keeps voice in step with the settings and lets one listener at a time use the microphone. Calls reach the voice module
/// strictly in order, but a new listener does not wait for the words of the one before it to be worked out.
/// </summary>
internal sealed class Ears(IVoice voice, Action<Exception> onFailed)
{
    private readonly Lock _lock = new();
    private Task _queue = Task.CompletedTask;
    private CancellationTokenSource? _enabling;
    private UiLanguage? _wanted;
    private Listener? _listener;
    private volatile bool _isReady;

    private sealed class Listener { public required Task Begun { get; init; } }

    public bool IsReady => _isReady;
    /// <summary>The last queued call, for tests.</summary>
    internal Task Queue { get { lock (_lock) return _queue; } }

    /// <param name="language">Null turns voice off.</param>
    public void Set(UiLanguage? language)
    {
        lock (_lock)
        {
            if (_wanted == language) return;
            _wanted = language;
            _isReady = false;
            _listener = null;
            _enabling?.Cancel();
            var stop = _enabling = new CancellationTokenSource();
            Enqueue(async () =>
            {
                await voice.DisableAsync();
                if (language is null) return;
                try
                {
                    await voice.EnableAsync(language.Value, stop.Token);
                    lock (_lock) _isReady = !stop.IsCancellationRequested;
                }
                catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
                catch (Exception e)
                {
                    // Turning it off and on again in the settings tries again.
                    onFailed(e);
                }
            });
        }
    }

    /// <summary>Starts listening and takes over from whoever was. Null when voice is off or still loading.</summary>
    public object? Begin()
    {
        lock (_lock)
        {
            if (!_isReady) return null;
            var replaces = _listener is not null;
            return _listener = new() { Begun = Enqueue(async () =>
            {
                if (replaces) _ = DropAsync(voice.StopListeningAsync());
                await voice.StartListeningAsync();
            }) };
        }
    }

    /// <summary>Stops listening and returns what was said. Empty when nothing was, or when another listener took over.</summary>
    public Task<string> EndAsync(object? listener, CancellationToken ct = default)
    {
        lock (_lock)
        {
            if (listener is not Listener mine || _listener != mine) return Task.FromResult("");
            _listener = null;
            Task<string>? heard = null;
            return Finish(Enqueue(async () =>
            {
                await mine.Begun;
                heard = voice.StopListeningAsync(ct); // not awaited here: working out the words takes seconds, and the next hold is queued behind this
            }));

            async Task<string> Finish(Task stopped)
            {
                await stopped;
                try
                {
                    return (await heard!).Trim();
                }
                catch (OperationCanceledException) when (!ct.IsCancellationRequested)
                {
                    return ""; // voice was turned off while the words were being worked out
                }
            }
        }
    }

    /// <summary>For words nobody waits for any more.</summary>
    private async Task DropAsync(Task<string> heard)
    {
        try
        {
            await heard;
        }
        catch (OperationCanceledException) { }
        catch (Exception e)
        {
            onFailed(e);
        }
    }

    private Task Enqueue(Func<Task> call)
    {
        var before = _queue;
        return _queue = Task.Run(async () =>
        {
            await before.ContinueWith(_ => { }, TaskScheduler.Default); // its own caller sees its failure
            await call();
        });
    }
}

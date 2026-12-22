using Fuse.Contracts;

namespace Fuse.FreeStyle;

/// <summary>
/// Notices the user reaching for the mouse or keyboard while Fuse works. A key, a click or the wheel counts at once; the mouse only once
/// it really moves, so a bumped desk stops nothing. After freefall's InputArbiter (MIT).
/// </summary>
internal sealed class Takeover : IDisposable
{
    private const int WindowMs = 300, MinMoves = 3, MinPixels = 12;

    private readonly IUserInputWatch _watch;
    private readonly Action<string> _taken;
    private readonly Func<long> _now;
    private readonly Lock _lock = new();
    private readonly Queue<(long T, PixelPoint At)> _moves = [];
    private long _quietUntil;
    private bool _paused;

    /// <param name="taken">Called with why; may be called more than once.</param>
    /// <param name="graceMs">Movement is ignored this long at the start: the user's hand is still leaving the mouse.</param>
    public Takeover(IUserInputWatch watch, Action<string> taken, Func<long>? now = null, int graceMs = 700)
    {
        (_watch, _taken, _now) = (watch, taken, now ?? (() => Environment.TickCount64));
        _quietUntil = _now() + graceMs;
        _watch.UserActed += OnInput;
    }

    /// <summary>While Fuse asks something, the answer is given with the mouse, so nothing counts.</summary>
    public void Pause()
    {
        lock (_lock) _paused = true;
    }

    public void Resume(int graceMs = 700)
    {
        lock (_lock)
        {
            _paused = false;
            _quietUntil = _now() + graceMs;
            _moves.Clear();
        }
    }

    private void OnInput(UserInput input)
    {
        string? why;
        lock (_lock)
        {
            if (_paused) return;
            var t = _now();
            why = input.Kind switch
            {
                UserInputKind.Escape => "Esc",
                _ when t < _quietUntil => null,
                UserInputKind.Key => "a key",
                UserInputKind.Button => "a click",
                UserInputKind.Wheel => "the wheel",
                _ => Moved(t, input.At) ? "the mouse" : null,
            };
        }
        if (why is not null) _taken(why);
    }

    private bool Moved(long t, PixelPoint at)
    {
        while (_moves.TryPeek(out var old) && t - old.T > WindowMs) _moves.Dequeue();
        _moves.Enqueue((t, at));
        var first = _moves.Peek().At;
        return _moves.Count >= MinMoves && Math.Abs(at.X - first.X) + Math.Abs(at.Y - first.Y) >= MinPixels;
    }

    public void Dispose() => _watch.UserActed -= OnInput;
}

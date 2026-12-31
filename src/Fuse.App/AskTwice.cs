namespace Fuse.App;

/// <summary>A command that says what it does the first time and does it when it is given again soon.</summary>
internal sealed class AskTwice(Func<long>? now = null)
{
    private const long Soon = 30_000;
    private readonly Func<long> _now = now ?? (() => Environment.TickCount64);
    private long? _askedAt;

    /// <summary>True when it was already asked for in the last 30 seconds. After that it starts over.</summary>
    public bool IsAgain()
    {
        var now = _now();
        var isAgain = _askedAt is { } asked && now - asked <= Soon;
        _askedAt = isAgain ? null : now;
        return isAgain;
    }
}

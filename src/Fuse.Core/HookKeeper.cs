namespace Fuse.Core;

/// <summary>How the keyboard and mouse hooks are doing, for the diagnostics panel.</summary>
/// <param name="HooksInstalled">False when Windows refused them or they were dropped and could not be put back.</param>
/// <param name="LastEvent">When the hooks last saw any key or mouse event; null before the first.</param>
/// <param name="Reinstalls">How often the hooks had to be put back since Fuse started, because Windows had dropped them.</param>
/// <param name="Problem">Why they are not installed, for the log; null when they are.</param>
public sealed record ActivationHealth(bool HooksInstalled, DateTimeOffset? LastEvent, int Reinstalls, string? Problem);

/// <summary>Installs the hooks, puts them back when Windows drops them, and counts it. Runs on the hook thread only.</summary>
/// <param name="install">Installs both hooks; throws when Windows refuses.</param>
/// <param name="remove">Removes whatever is installed.</param>
/// <param name="reset">Forgets the state machine's keys, since events were missed.</param>
/// <param name="lastInput">Tick of the user's last input as Windows saw it, or null when Windows does not say.</param>
/// <param name="now">Current tick, in milliseconds like <see cref="Environment.TickCount"/>.</param>
internal sealed class HookKeeper(Action install, Action remove, Action reset, Func<int?> lastInput, Func<int> now)
{
    /// <summary>Input this much newer than the last event the hooks saw means Windows dropped them.</summary>
    public const int SilenceMs = 1000;

    private volatile bool _installed;
    private volatile string? _problem;
    private int _reinstalls;
    private int _lastSeen;
    private bool _seenAny;

    public ActivationHealth Health
    {
        get
        {
            var seen = Volatile.Read(ref _lastSeen);
            DateTimeOffset? last = Volatile.Read(ref _seenAny) ? DateTimeOffset.Now.AddMilliseconds(-(now() - seen)) : null;
            return new(_installed, last, Volatile.Read(ref _reinstalls), _problem);
        }
    }

    /// <summary>Called by both hooks for every event. Kept tiny: hooks must answer fast.</summary>
    public void Seen()
    {
        Volatile.Write(ref _lastSeen, now());
        _seenAny = true;
    }

    /// <summary>Installs the hooks. Throws when Windows refuses, leaving them marked as not installed.</summary>
    public void Install()
    {
        try
        {
            install();
            _lastSeen = now();
            _installed = true;
            _problem = null;
        }
        catch (Exception e)
        {
            remove();
            _installed = false;
            _problem = e.Message;
            throw;
        }
    }

    public void Remove()
    {
        remove();
        _installed = false;
    }

    /// <summary>The watchdog: puts the hooks back when the user typed or moved the mouse and they did not hear it.</summary>
    public void CheckDropped()
    {
        if (_installed && (lastInput() is not { } input || input - _lastSeen < SilenceMs)) return;
        if (_installed) Interlocked.Increment(ref _reinstalls);
        Reinstall();
    }

    /// <summary>Takes the hooks off and puts them back, as the diagnostics panel asks. Throws when Windows refuses.</summary>
    public void Restart()
    {
        remove();
        reset();
        Install();
    }

    /// <summary>Like <see cref="Restart"/> but never throws, because it runs inside the message loop; a refusal is kept in <see cref="Health"/>.</summary>
    private void Reinstall()
    {
        try
        {
            Restart();
        }
        catch (Exception)
        {
            // Install has recorded why; the next watchdog tick tries again.
        }
    }
}

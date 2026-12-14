using Fuse.Contracts;

namespace Fuse.Core;

internal readonly record struct KeyStroke(int Vk, int Scan, bool Extended, bool Up);

/// <summary>What the state machine needs from Windows, so tests can stand in for it.</summary>
internal interface IActivationHost
{
    bool MenuKeyEnabled { get; }
    PixelPoint Cursor { get; }
    /// <summary>The state apps see: keys hidden by the hook read as up.</summary>
    bool IsKeyDown(int vk);
    PixelRect MonitorAt(PixelPoint point);
    void Inject(params KeyStroke[] keys);
    void Started(PixelPoint at);
    void Drawing(PixelPoint at);
    void LassoCompleted(LassoGesture gesture);
    void Ended(ActivationEnd end);
}

/// <summary>
/// Decides what each key and mouse event means. The On* methods return true when the event must be hidden from other apps.
/// Single-threaded: everything runs on the hook thread.
/// </summary>
/// <remarks>
/// Ctrl and Win reach apps normally, because at that point they may belong to any shortcut. The final Alt is hidden, along with
/// its release, so no app ever sees half of it. A harmless key is injected while Win is down so releasing Win does not open Start.
/// </remarks>
internal sealed class ActivationMachine(IActivationHost host)
{
    private enum Phase { Idle, MenuPending, Active }
    private enum Step { None, Ctrl, CtrlWin, Other }

    private const int MinPointDistance = 2;

    /// <summary>Modifiers apps know are down.</summary>
    private readonly HashSet<int> _held = [];
    /// <summary>Keys whose press was hidden, so their repeats and release must be hidden too.</summary>
    private readonly Dictionary<int, KeyStroke> _hidden = [];
    private Phase _phase;
    private Step _step;
    private int _trigger;
    private bool _leftHidden;
    private bool _completed;
    /// <summary>Active without held keys: ends after one stroke, and only Esc is taken from other apps.</summary>
    private bool _keyless;
    private List<PixelPoint>? _stroke;
    private PixelRect _monitor;

    public bool IsActive => _phase == Phase.Active;
    /// <summary>The Menu key is down and it is not yet known whether this is a tap or a hold.</summary>
    public bool IsMenuPending => _phase == Phase.MenuPending;

    public bool OnKey(KeyStroke key) => key.Up ? OnKeyUp(key) : OnKeyDown(key);

    private bool OnKeyDown(KeyStroke key)
    {
        if (_hidden.ContainsKey(key.Vk)) return true;
        if (_phase == Phase.Idle) return OnIdleKeyDown(key);
        if (_held.Contains(key.Vk)) return !_keyless;

        if (_phase == Phase.Active && key.Vk == Vk.Escape)
        {
            _hidden[key.Vk] = key;
            Finish(ActivationEnd.Cancelled);
            return true;
        }
        if (_phase == Phase.Active && _keyless) return false;

        // Any other key means the user wanted a shortcut, so give back the key we hid, in the original order.
        // A Menu key that already activated Fuse stays hidden: returning it would pop up a context menu.
        var giveBack = _phase == Phase.MenuPending || _trigger == Vk.LeftAlt;
        if (_phase == Phase.Active) Finish(ActivationEnd.Cancelled);
        _phase = Phase.Idle;
        _step = Step.Other;
        if (Vk.IsModifier(key.Vk)) _held.Add(key.Vk);
        if (!giveBack) return false;

        _hidden.Remove(_trigger, out var trigger);
        if (Vk.IsModifier(_trigger)) _held.Add(_trigger);
        host.Inject(trigger, key);
        return true;
    }

    private bool OnIdleKeyDown(KeyStroke key)
    {
        // Releases can be missed while the lock screen or an elevated window has the keyboard.
        _held.RemoveWhere(vk => !host.IsKeyDown(vk));
        if (_held.Count == 0) _step = Step.None;
        if (_held.Contains(key.Vk)) return false;

        if (key.Vk == Vk.Menu && _held.Count == 0 && host.MenuKeyEnabled)
        {
            _hidden[key.Vk] = key;
            _trigger = key.Vk;
            _phase = Phase.MenuPending;
            return true;
        }

        // Right Alt is left out on purpose: on many layouts it is AltGr.
        if (_step == Step.CtrlWin && key.Vk == Vk.LeftAlt)
        {
            _hidden[key.Vk] = key;
            _trigger = key.Vk;
            host.Inject(new(Vk.Mask, 0, false, false), new(Vk.Mask, 0, false, true));
            Activate();
            return true;
        }

        _step = _step switch
        {
            Step.None when Vk.IsCtrl(key.Vk) => Step.Ctrl,
            Step.Ctrl when Vk.IsWin(key.Vk) => Step.CtrlWin,
            _ => Step.Other,
        };
        if (Vk.IsModifier(key.Vk)) _held.Add(key.Vk);
        return false;
    }

    private bool OnKeyUp(KeyStroke key)
    {
        var wasHeld = _held.Remove(key.Vk);
        var wasHidden = _hidden.Remove(key.Vk, out var press);

        if (_phase == Phase.MenuPending && key.Vk == _trigger)
        {
            _phase = Phase.Idle;
            host.Inject(press, key);
        }
        else if (_phase == Phase.Active && !_keyless && (wasHeld || key.Vk == _trigger))
        {
            if (_stroke is not null) EndStroke();
            if (_phase == Phase.Active) Finish(_completed ? ActivationEnd.LassoCompleted : ActivationEnd.ReleasedWithoutDrawing);
        }
        else if (wasHeld)
        {
            _step = _step == Step.CtrlWin && Vk.IsWin(key.Vk) ? Step.Ctrl : Step.Other;
        }
        return wasHidden;
    }

    /// <summary>Called once the Menu key has been down long enough to count as a hold.</summary>
    public void OnMenuHeld()
    {
        if (_phase == Phase.MenuPending) Activate();
    }

    /// <summary>Lets the user draw one loop without holding the keys.</summary>
    public void StartDrawing()
    {
        if (_phase == Phase.Idle) Activate(keyless: true);
    }

    public bool OnLeftDown(PixelPoint at)
    {
        _leftHidden = _phase == Phase.Active;
        if (_leftHidden && !_completed)
        {
            _monitor = host.MonitorAt(at);
            at = KeepOnMonitor(at);
            _stroke = [at];
            host.Drawing(at);
        }
        return _leftHidden;
    }

    public void OnMove(PixelPoint at)
    {
        if (_stroke is null) return;
        at = KeepOnMonitor(at);
        var last = _stroke[^1];
        if (Math.Abs(at.X - last.X) < MinPointDistance && Math.Abs(at.Y - last.Y) < MinPointDistance) return;
        _stroke.Add(at);
        host.Drawing(at);
    }

    /// <summary>The hook reports positions slightly past the screen edge, and a loop belongs to the monitor it started on.</summary>
    private PixelPoint KeepOnMonitor(PixelPoint at) => new(
        Math.Clamp(at.X, _monitor.X, _monitor.X + _monitor.Width - 1),
        Math.Clamp(at.Y, _monitor.Y, _monitor.Y + _monitor.Height - 1));

    public bool OnLeftUp(PixelPoint at)
    {
        OnMove(at);
        if (_stroke is not null) EndStroke();
        var hide = _leftHidden;
        _leftHidden = false;
        return hide;
    }

    /// <summary>Ends a hold whose key release never reached the hook.</summary>
    public void CheckStillHeld()
    {
        if (_phase == Phase.Active && !_keyless && _held.Any(vk => !host.IsKeyDown(vk))) Reset();
    }

    /// <summary>Forgets all state, for when events were certainly missed.</summary>
    public void Reset()
    {
        if (_phase == Phase.Active) Finish(ActivationEnd.Cancelled);
        _phase = Phase.Idle;
        _step = Step.None;
        _held.Clear();
        _hidden.Clear();
        _leftHidden = false;
    }

    private void Activate(bool keyless = false)
    {
        _keyless = keyless;
        _phase = Phase.Active;
        _completed = false;
        host.Started(host.Cursor);
    }

    private void EndStroke()
    {
        var loop = LassoDetector.Detect(_stroke!, _monitor);
        _stroke = null;
        if (loop is null)
        {
            Finish(ActivationEnd.Cancelled);
            return;
        }
        // The hold continues until the keys are released, so the user can keep talking about what was circled.
        _completed = true;
        host.LassoCompleted(loop);
        if (_keyless) Finish(ActivationEnd.LassoCompleted);
    }

    private void Finish(ActivationEnd end)
    {
        _phase = Phase.Idle;
        _step = Step.Other;
        _stroke = null;
        _keyless = false;
        host.Ended(end);
    }
}

internal static class Vk
{
    public const int Escape = 0x1B, LeftWin = 0x5B, RightWin = 0x5C, Menu = 0x5D;
    public const int LeftShift = 0xA0, LeftCtrl = 0xA2, RightCtrl = 0xA3, LeftAlt = 0xA4, RightAlt = 0xA5;
    /// <summary>Unassigned key that no app reacts to.</summary>
    public const int Mask = 0xE8;

    public static bool IsCtrl(int vk) => vk is LeftCtrl or RightCtrl;
    public static bool IsWin(int vk) => vk is LeftWin or RightWin;
    public static bool IsModifier(int vk) => vk is >= LeftShift and <= RightAlt || IsWin(vk);
}

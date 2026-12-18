using Fuse.Contracts;

namespace Fuse.Core;

internal readonly record struct KeyStroke(int Vk, int Scan, bool Extended, bool Up);

/// <summary>What the state machine needs from Windows, so tests can stand in for it.</summary>
internal interface IActivationHost
{
    bool MenuKeyEnabled { get; }
    /// <summary>Read on every key, so a change in Settings applies at once.</summary>
    SummonKey SummonKey { get; }
    PixelPoint Cursor { get; }
    /// <summary>The state apps see: keys hidden by the hook read as up.</summary>
    bool IsKeyDown(int vk);
    PixelRect MonitorAt(PixelPoint point);
    void Inject(params KeyStroke[] keys);
    /// <summary>Sends the mouse event being handled again, after keys injected just before.</summary>
    void ReplayMouse();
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
/// <para>
/// A single key (the Menu key, or the summon key from Settings) pressed with nothing else down is hidden while it is not yet
/// known what it is for. Released before the hold time, it is given back as a normal tap, so Caps Lock still toggles. Any other
/// key or a mouse button before that gives it back too, in the original order, so Ctrl+C with right Ctrl and AltGr typing work.
/// Held past the hold time it summons Fuse. Pause cannot be held (the keyboard sends its release at once), so it latches:
/// one press starts, the next ends.
/// </para>
/// </remarks>
internal sealed class ActivationMachine(IActivationHost host)
{
    private enum Phase { Idle, Pending, Active }
    private enum Step { None, Ctrl, CtrlWin, Other }

    private const int MinPointDistance = 2;
    /// <summary>AltGr reaches the hook as a left Ctrl with this scan code, followed by right Alt.</summary>
    internal const int AltGrCtrlScan = 0x21D;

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
    /// <summary>Active from a Pause press: ends on the next press, not on a release.</summary>
    private bool _latched;
    /// <summary>Pending on AltGr's left Ctrl, waiting for the right Alt that follows it.</summary>
    private bool _awaitingAltGr;
    private List<PixelPoint>? _stroke;
    private PixelRect _monitor;

    public bool IsActive => _phase == Phase.Active;
    /// <summary>A single key is down and it is not yet known whether this is a tap, a combination or a hold.</summary>
    public bool IsPending => _phase == Phase.Pending;

    public bool OnKey(KeyStroke key) => key.Up ? OnKeyUp(key) : OnKeyDown(key);

    private bool OnKeyDown(KeyStroke key)
    {
        if (_hidden.ContainsKey(key.Vk)) return true;
        if (_phase == Phase.Idle) return OnIdleKeyDown(key);
        if (_held.Contains(key.Vk)) return !_keyless;

        if (_phase == Phase.Pending && _awaitingAltGr && key.Vk == Vk.RightAlt)
        {
            // The left Ctrl stays hidden with it, as AltGr's other half.
            _awaitingAltGr = false;
            _hidden[key.Vk] = key;
            _trigger = key.Vk;
            return true;
        }
        if (_phase == Phase.Active && (key.Vk == Vk.Escape || _latched && key.Vk == _trigger))
        {
            _hidden[key.Vk] = key;
            if (key.Vk == Vk.Escape) Finish(ActivationEnd.Cancelled);
            else Release();
            return true;
        }
        if (_phase == Phase.Active && _keyless) return false;

        // Any other key means the user wanted a shortcut, so give back the key we hid, in the original order.
        // A Menu, Caps Lock, Scroll Lock or Pause key that already summoned Fuse stays hidden: returning it late would
        // pop up a context menu or flip a lock. Modifiers are given back, so a long Ctrl or AltGr hold still types.
        var giveBack = _phase == Phase.Pending || Vk.IsModifier(_trigger) && !_latched;
        if (_phase == Phase.Active) Finish(ActivationEnd.Cancelled);
        if (!giveBack)
        {
            _phase = Phase.Idle;
            _step = Step.Other;
            if (Vk.IsModifier(key.Vk)) _held.Add(key.Vk);
            return false;
        }
        var back = GiveBack();
        _step = _trigger == Vk.LeftAlt ? Step.Other : Advance(_step, key.Vk);
        if (Vk.IsModifier(key.Vk)) _held.Add(key.Vk);
        host.Inject([.. back, key]);
        return true;
    }

    /// <summary>Ends a pending or held single key and returns what apps must now receive, in order.</summary>
    private List<KeyStroke> GiveBack()
    {
        _phase = Phase.Idle;
        _awaitingAltGr = false;
        _step = Step.None;
        List<KeyStroke> back = [];
        if (_trigger != Vk.LeftCtrl && _hidden.TryGetValue(Vk.LeftCtrl, out var ctrl) && ctrl.Scan == AltGrCtrlScan)
        {
            _hidden.Remove(Vk.LeftCtrl);
            back.Add(ctrl);
            _held.Add(Vk.LeftCtrl);
            _step = Advance(_step, Vk.LeftCtrl);
        }
        if (_hidden.Remove(_trigger, out var trigger))
        {
            back.Add(trigger);
            if (Vk.IsModifier(_trigger)) _held.Add(_trigger);
            _step = Advance(_step, _trigger);
        }
        return back;
    }

    private static Step Advance(Step step, int vk) => step switch
    {
        Step.None when Vk.IsCtrl(vk) => Step.Ctrl,
        Step.Ctrl when Vk.IsWin(vk) => Step.CtrlWin,
        _ => Step.Other,
    };

    private bool Summons(int vk) => vk == Vk.Menu && host.MenuKeyEnabled || vk != 0 && vk == Vk.Of(host.SummonKey);

    private bool OnIdleKeyDown(KeyStroke key)
    {
        // Releases can be missed while the lock screen or an elevated window has the keyboard.
        _held.RemoveWhere(vk => !host.IsKeyDown(vk));
        if (_held.Count == 0) _step = Step.None;
        if (_held.Contains(key.Vk)) return false;

        if (_held.Count == 0 && Summons(key.Vk))
        {
            _hidden[key.Vk] = key;
            _trigger = key.Vk;
            if (key.Vk == Vk.Pause) Activate(latched: true);
            else _phase = Phase.Pending;
            return true;
        }
        if (_held.Count == 0 && key.Vk == Vk.LeftCtrl && key.Scan == AltGrCtrlScan && host.SummonKey == SummonKey.RightAlt)
        {
            _hidden[key.Vk] = key;
            _trigger = key.Vk;
            _awaitingAltGr = true;
            _phase = Phase.Pending;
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

        _step = Advance(_step, key.Vk);
        if (Vk.IsModifier(key.Vk)) _held.Add(key.Vk);
        return false;
    }

    private bool OnKeyUp(KeyStroke key)
    {
        var wasHeld = _held.Remove(key.Vk);
        var wasHidden = _hidden.Remove(key.Vk, out var press);

        if (_phase == Phase.Pending && key.Vk == _trigger)
        {
            // A tap: the key does its own job after all. AltGr's hidden left Ctrl is dropped with it, so nothing is left down.
            _phase = Phase.Idle;
            _awaitingAltGr = false;
            host.Inject(press, key);
        }
        else if (_phase == Phase.Active && !_keyless && !_latched && (wasHeld || key.Vk == _trigger))
        {
            Release();
        }
        else if (wasHeld)
        {
            _step = _step == Step.CtrlWin && Vk.IsWin(key.Vk) ? Step.Ctrl : Step.Other;
        }
        return wasHidden;
    }

    /// <summary>Called once a single key has been down for the hold time without anything else happening.</summary>
    public void OnHoldElapsed()
    {
        if (_phase == Phase.Pending && !_awaitingAltGr) Activate();
    }

    private void Release()
    {
        if (_stroke is not null) EndStroke();
        if (_phase == Phase.Active) Finish(_completed ? ActivationEnd.LassoCompleted : ActivationEnd.ReleasedWithoutDrawing);
    }

    /// <summary>Lets the user draw one loop without holding the keys.</summary>
    public void StartDrawing()
    {
        if (_phase == Phase.Idle) Activate(keyless: true);
    }

    /// <summary>
    /// A right, middle or side button, or the wheel. While a single key is pending it belongs to that key (Ctrl+wheel,
    /// Ctrl+right-click), so the key is given back first and the event is sent again after it; true hides the original.
    /// </summary>
    public bool OnOtherMouse() => _phase == Phase.Pending && GiveBackBeforeMouse();

    private bool GiveBackBeforeMouse()
    {
        var back = GiveBack();
        if (back.Count > 0) host.Inject([.. back]);
        host.ReplayMouse();
        return true;
    }

    public bool OnLeftDown(PixelPoint at)
    {
        if (_phase == Phase.Pending)
        {
            _leftHidden = false;
            return GiveBackBeforeMouse();
        }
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
        _awaitingAltGr = false;
    }

    private void Activate(bool keyless = false, bool latched = false)
    {
        _keyless = keyless;
        _latched = latched;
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
            Finish(ActivationEnd.MissedLoop);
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
        _latched = false;
        host.Ended(end);
    }
}

internal static class Vk
{
    public const int Pause = 0x13, CapsLock = 0x14, Escape = 0x1B, LeftWin = 0x5B, RightWin = 0x5C, Menu = 0x5D, ScrollLock = 0x91;
    public const int LeftShift = 0xA0, LeftCtrl = 0xA2, RightCtrl = 0xA3, LeftAlt = 0xA4, RightAlt = 0xA5;
    /// <summary>Unassigned key that no app reacts to.</summary>
    public const int Mask = 0xE8;

    /// <summary>The key a setting names; 0 for none. The hook reports right Ctrl and right Alt apart from the left ones.</summary>
    public static int Of(SummonKey key) => key switch
    {
        SummonKey.CapsLock => CapsLock,
        SummonKey.RightCtrl => RightCtrl,
        SummonKey.RightAlt => RightAlt,
        SummonKey.ScrollLock => ScrollLock,
        SummonKey.Pause => Pause,
        _ => 0,
    };

    public static bool IsCtrl(int vk) => vk is LeftCtrl or RightCtrl;
    public static bool IsWin(int vk) => vk is LeftWin or RightWin;
    public static bool IsModifier(int vk) => vk is >= LeftShift and <= RightAlt || IsWin(vk);
}

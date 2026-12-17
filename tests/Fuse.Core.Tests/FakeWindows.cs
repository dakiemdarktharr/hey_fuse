using Fuse.Contracts;

namespace Fuse.Core.Tests;

/// <summary>
/// Plays the part of Windows: feeds physical input through the state machine and records what the other apps receive,
/// including when the Start menu or a context menu would open.
/// </summary>
internal sealed class FakeWindows : IActivationHost
{
    public const int Ctrl = Vk.LeftCtrl, Win = Vk.LeftWin, Alt = Vk.LeftAlt, Esc = Vk.Escape, K = 'K';

    private readonly HashSet<int> _physical = [];
    private readonly HashSet<int> _seenByApps = [];
    private bool _startArmed;

    public FakeWindows() => Machine = new(this);

    public ActivationMachine Machine { get; }
    public PixelRect Monitor { get; set; } = new(0, 0, 1920, 1200);
    public bool MenuKeyEnabled { get; set; } = true;
    public SummonKey SummonKey { get; set; }
    /// <summary>The Caps Lock light, flipped by each press that reaches apps.</summary>
    public bool CapsLockOn { get; private set; }
    /// <summary>Keys and mouse events in the order apps got them. Mouse events read "mouse".</summary>
    public List<string> AppInput { get; } = [];
    public PixelPoint Cursor { get; set; } = new(500, 500);

    /// <summary>What Fuse raised, in order.</summary>
    public List<string> Events { get; } = [];
    public List<LassoGesture> Loops { get; } = [];
    public List<PixelPoint> Trail { get; } = [];
    /// <summary>Key presses (+) and releases (-) the other apps saw, without the masking key.</summary>
    public List<string> AppKeys { get; } = [];
    public List<string> AppMouse { get; } = [];
    public bool StartMenuOpened { get; private set; }
    public int ContextMenusOpened { get; private set; }
    public IReadOnlyCollection<int> KeysAppsThinkAreDown => _seenByApps;

    public void Press(params int[] keys)
    {
        foreach (var vk in keys)
        {
            _physical.Add(vk);
            Send(new(vk, 1, false, false));
        }
    }

    public void Release(params int[] keys)
    {
        foreach (var vk in keys)
        {
            Assert.True(_physical.Remove(vk), $"Test bug: {vk:X} was not down");
            Send(new(vk, 1, false, true));
        }
    }

    /// <summary>AltGr on a layout that has it: Windows sends a left Ctrl with a special scan code, then right Alt.</summary>
    public void PressAltGr()
    {
        _physical.Add(Vk.LeftCtrl);
        Send(new(Vk.LeftCtrl, ActivationMachine.AltGrCtrlScan, false, false));
        _physical.Add(Vk.RightAlt);
        Send(new(Vk.RightAlt, 0x38, true, false));
    }

    public void ReleaseAltGr()
    {
        _physical.Remove(Vk.LeftCtrl);
        Send(new(Vk.LeftCtrl, ActivationMachine.AltGrCtrlScan, false, true));
        _physical.Remove(Vk.RightAlt);
        Send(new(Vk.RightAlt, 0x38, true, true));
    }

    /// <summary>The Pause key: the keyboard sends its release with the press, however long it is held.</summary>
    public void PressPause()
    {
        Send(new(Vk.Pause, 0x45, false, false));
        Send(new(Vk.Pause, 0x45, false, true));
    }

    /// <summary>A click away from any drawing: a left press and release, or another button or the wheel.</summary>
    public void Click(bool left = true)
    {
        if (left)
        {
            if (!Machine.OnLeftDown(Cursor)) Mouse("down");
            if (!Machine.OnLeftUp(Cursor)) Mouse("up");
        }
        else if (!Machine.OnOtherMouse()) Mouse("other");
    }

    private void Mouse(string what)
    {
        AppMouse.Add(what);
        AppInput.Add("mouse");
    }

    /// <summary>A release Fuse never hears about, as on the lock screen.</summary>
    public void ReleaseUnseen(params int[] keys)
    {
        foreach (var vk in keys)
        {
            _physical.Remove(vk);
            _seenByApps.Remove(vk);
        }
    }

    public void Draw(IReadOnlyList<PixelPoint> points, bool release = true)
    {
        if (!Machine.OnLeftDown(points[0])) Mouse("down");
        foreach (var p in points) Machine.OnMove(p);
        if (release) MouseUp(points[^1]);
    }

    public void MouseUp(PixelPoint at)
    {
        if (!Machine.OnLeftUp(at)) Mouse("up");
    }

    private void Send(KeyStroke key)
    {
        if (!Machine.OnKey(key)) Deliver(key);
    }

    private void Deliver(KeyStroke key)
    {
        if (key.Vk != Vk.Mask)
        {
            AppKeys.Add((key.Up ? "-" : "+") + Name(key.Vk));
            AppInput.Add(AppKeys[^1]);
        }
        if (!key.Up)
        {
            var repeat = !_seenByApps.Add(key.Vk);
            if (key.Vk == Vk.CapsLock && !repeat) CapsLockOn = !CapsLockOn;
            if (Vk.IsWin(key.Vk)) _startArmed = !repeat || _startArmed;
            else _startArmed = false;
            return;
        }
        var wasDown = _seenByApps.Remove(key.Vk);
        if (Vk.IsWin(key.Vk) && _startArmed) StartMenuOpened = true;
        if (key.Vk == Vk.Menu && wasDown) ContextMenusOpened++;
    }

    private static string Name(int vk) => vk switch
    {
        Vk.LeftCtrl => "Ctrl",
        Vk.RightCtrl => "RCtrl",
        Vk.CapsLock => "Caps",
        Vk.ScrollLock => "Scroll",
        Vk.Pause => "Pause",
        Vk.LeftWin => "Win",
        Vk.LeftAlt => "Alt",
        Vk.RightAlt => "AltGr",
        Vk.LeftShift => "Shift",
        Vk.Menu => "Menu",
        Vk.Escape => "Esc",
        _ => ((char)vk).ToString(),
    };

    public bool IsKeyDown(int vk) => _seenByApps.Contains(vk);
    public PixelRect MonitorAt(PixelPoint point) => Monitor;
    public void Inject(params KeyStroke[] keys) => Array.ForEach(keys, Deliver);
    /// <summary>The fake replays only clicks and wheel turns made through <see cref="Click"/>.</summary>
    public void ReplayMouse() => Mouse("replayed");
    public void Started(PixelPoint at) => Events.Add("Started");
    public void Drawing(PixelPoint at) => Trail.Add(at);

    public void LassoCompleted(LassoGesture gesture)
    {
        Events.Add("Lasso");
        Loops.Add(gesture);
    }

    public void Ended(ActivationEnd end) => Events.Add(end.ToString());
}

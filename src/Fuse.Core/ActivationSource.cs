using System.Collections.Concurrent;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>
/// Global keyboard and mouse hooks around <see cref="ActivationMachine"/>. Events are raised in order on one background thread,
/// never inside the hook, because Windows drops hooks that answer slowly.
/// </summary>
public sealed class ActivationSource(ISettingsStore settings) : IActivationSource, IActivationHost, IUserInputWatch
{
    /// <summary>
    /// How long a single key (Menu, or the summon key) must be held alone to summon Fuse. A Caps Lock tap is about 100 ms;
    /// shorter than this, the key does its own job.
    /// </summary>
    internal const uint HoldMs = 350;
    private const uint HeldCheckMs = 100, WatchdogMs = 5000;
    /// <summary>Marks our own injected keys so the hook lets them through.</summary>
    private const nint InjectedMarker = OwnInput.Marker;

    private readonly BlockingCollection<Action> _events = [];
    private ActivationMachine _machine = null!;
    // Kept in fields so the garbage collector does not free them while Windows holds the pointers.
    private Native.HookProc _keyProc = null!, _mouseProc = null!;
    private Native.WinEventProc _desktopProc = null!;
    private nint _keyHook, _mouseHook, _holdTimer, _heldTimer;
    /// <summary>The mouse event the hook is handling, for <see cref="IActivationHost.ReplayMouse"/>.</summary>
    private (int Message, Native.MouseHookData Data) _mouse;
    private Thread? _hookThread, _eventThread;
    private uint _hookThreadId;
    private HookKeeper? _keeper;
    private RestartRequest _restart = null!;
    private bool _disposed;

    /// <summary>First step on the hook thread. Tests make it fail, to see a failed start without installing hooks.</summary>
    internal Action Prepare { get; init; } = () => Native.UsePhysicalPixels();

    public event Action<PixelPoint>? Started;
    public event Action<PixelPoint>? Drawing;
    public event Action<LassoGesture>? LassoCompleted;
    /// <summary>
    /// Raised once per hold, when the keys are released or the hold is cancelled. After a completed loop the hold goes on, so
    /// Cancelled can still follow <see cref="LassoCompleted"/> when the user presses Esc.
    /// </summary>
    public event Action<ActivationEnd>? Ended;
    public event Action<UserInput>? UserActed;

    /// <summary>How the hooks are doing. Safe to read from any thread.</summary>
    public ActivationHealth Health => _keeper?.Health ?? new(false, null, 0, _hookThread is null ? "Not started." : null);

    /// <summary>
    /// Takes the hooks off and puts them back, or starts them if they never started. Any hold in progress is cancelled.
    /// </summary>
    /// <exception cref="InvalidOperationException">Windows refused the hooks. The message is fit for the user.</exception>
    public void RestartHooks()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_hookThread is null)
        {
            Start();
            return;
        }
        try
        {
            _restart.Ask();
        }
        catch (Exception e)
        {
            throw new InvalidOperationException(CannotListen, e);
        }
    }

    private string CannotListen => 
        "Fuse could not listen for its shortcut keys. Restart Fuse; if that fails, check whether security software is blocking it.";

    /// <exception cref="InvalidOperationException">The hooks could not be installed. The message is fit for the user.</exception>
    public void Start()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_hookThread is not null) throw new InvalidOperationException("Already started.");
        _machine = new ActivationMachine(this);
        _keeper = new HookKeeper(InstallHooks, RemoveHooks, () => _machine.Reset(), LastInput, () => Environment.TickCount, Integrity.FrontWindowIsAboveUs);
        _restart = new RestartRequest(() =>
        {
            if (!Native.PostThreadMessage(_hookThreadId, Native.WmApp + 1, 0, 0)) throw new Win32Exception();
        }, TimeSpan.FromSeconds(5));
        var ready = new TaskCompletionSource();
        _hookThread = new Thread(() => RunHooks(ready)) { IsBackground = true, Name = "Fuse hooks", Priority = ThreadPriority.Highest };
        try
        {
            _hookThread.Start();
            ready.Task.GetAwaiter().GetResult();
        }
        catch (Exception e)
        {
            // Whatever went wrong, the thread is gone; without this a later try would say it is already running.
            _hookThread = null;
            throw new InvalidOperationException(CannotListen, e);
        }
        _eventThread = new Thread(RaiseEvents) { IsBackground = true, Name = "Fuse activation events" };
        _eventThread.Start();
    }

    public void StartDrawing()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_hookThread is null) throw new InvalidOperationException("Start has not been called.");
        if (!Native.PostThreadMessage(_hookThreadId, Native.WmApp, 0, 0)) throw new Win32Exception();
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        if (_hookThread is not null)
        {
            Native.PostThreadMessage(_hookThreadId, Native.WmQuit, 0, 0);
            _hookThread.Join();
        }
        _events.CompleteAdding();
    }

    private void RaiseEvents()
    {
        foreach (var raise in _events.GetConsumingEnumerable()) raise();
    }

    private void RunHooks(TaskCompletionSource ready)
    {
        nint desktopHook, watchdog;
        try
        {
            Prepare();
            _hookThreadId = Native.GetCurrentThreadId();
            _keyProc = OnKeyHook;
            _mouseProc = OnMouseHook;
            // Lock screen, Ctrl+Alt+Del and elevation prompts: releases made there never reach us.
            _desktopProc = (_, _, _, _, _, _, _) => _machine.Reset();
            _keeper!.Install();
            desktopHook = Native.SetWinEventHook(Native.EventSystemDesktopSwitch, Native.EventSystemDesktopSwitch, 0, _desktopProc, 0, 0, 0);
            if (desktopHook == 0) throw new Win32Exception("SetWinEventHook failed.");
            watchdog = Native.SetTimer(0, 0, WatchdogMs, 0);
        }
        catch (Exception e)
        {
            _keeper!.Remove(e.Message);
            ready.SetException(e);
            return;
        }
        ready.SetResult();

        while (Native.GetMessage(out var msg, 0, 0, 0) > 0)
        {
            if (msg.Message == Native.WmApp) _machine.StartDrawing();
            else if (msg.Message == Native.WmApp + 1) _restart.Answer(_keeper.Restart);
            else if (msg.Message != Native.WmTimer) Native.DispatchMessage(msg);
            else if (msg.WParam == _holdTimer) _machine.OnHoldElapsed();
            else if (msg.WParam == _heldTimer) _machine.CheckStillHeld();
            else if (msg.WParam == watchdog) _keeper.CheckDropped();
            SyncTimers();
        }

        _keeper.Remove();
        Native.UnhookWinEvent(desktopHook);
        _machine.Reset();
    }

    private void InstallHooks()
    {
        var module = Native.GetModuleHandle(null);
        _keyHook = Native.SetWindowsHookEx(Native.WhKeyboardLl, _keyProc, module, 0);
        if (_keyHook == 0) throw new Win32Exception();
        _mouseHook = Native.SetWindowsHookEx(Native.WhMouseLl, _mouseProc, module, 0);
        if (_mouseHook == 0) throw new Win32Exception();
    }

    private void RemoveHooks()
    {
        if (_keyHook != 0) Native.UnhookWindowsHookEx(_keyHook);
        if (_mouseHook != 0) Native.UnhookWindowsHookEx(_mouseHook);
        _keyHook = _mouseHook = 0;
    }

    /// <summary>Windows removes a slow hook without telling anyone. User input the hooks did not see is the only sign.</summary>
    private static int? LastInput()
    {
        var input = new Native.LastInput { Size = Marshal.SizeOf<Native.LastInput>() };
        return Native.GetLastInputInfo(ref input) ? input.Time : null;
    }

    private void SyncTimers()
    {
        Sync(ref _holdTimer, _machine.IsPending, HoldMs);
        Sync(ref _heldTimer, _machine.IsActive, HeldCheckMs);

        static void Sync(ref nint timer, bool wanted, uint ms)
        {
            if (wanted == (timer != 0)) return;
            if (wanted)
            {
                timer = Native.SetTimer(0, 0, ms, 0);
                return;
            }
            Native.KillTimer(0, timer);
            timer = 0;
        }
    }

    private nint OnKeyHook(int code, nint wParam, nint lParam)
    {
        _keeper!.Seen();
        if (code >= 0)
        {
            var data = Marshal.PtrToStructure<Native.KeyboardHookData>(lParam);
            if (data.ExtraInfo != InjectedMarker)
            {
                const int escape = 0x1B;
                if ((data.Flags & Native.LlkhfUp) == 0) Tell(data.Vk == escape ? UserInputKind.Escape : UserInputKind.Key, default);
                var hide = _machine.OnKey(new(data.Vk, data.Scan, (data.Flags & Native.LlkhfExtended) != 0, (data.Flags & Native.LlkhfUp) != 0));
                SyncTimers();
                if (hide) return 1;
            }
        }
        return Native.CallNextHookEx(0, code, wParam, lParam);
    }

    private nint OnMouseHook(int code, nint wParam, nint lParam)
    {
        _keeper!.Seen();
        if (code >= 0 && (int)wParam is Native.WmMouseMove or Native.WmLButtonDown or Native.WmLButtonUp or Native.WmRButtonDown
                or Native.WmMButtonDown or Native.WmMouseWheel or Native.WmXButtonDown or Native.WmMouseHWheel)
        {
            var data = Marshal.PtrToStructure<Native.MouseHookData>(lParam);
            if (data.ExtraInfo == InjectedMarker) return Native.CallNextHookEx(0, code, wParam, lParam);
            _mouse = ((int)wParam, data);
            var at = new PixelPoint(data.Pt.X, data.Pt.Y);
            if ((int)wParam != Native.WmLButtonUp)
                Tell((int)wParam switch { Native.WmMouseMove => UserInputKind.Move, Native.WmMouseWheel or Native.WmMouseHWheel => UserInputKind.Wheel, _ => UserInputKind.Button }, at);
            var hide = (int)wParam switch
            {
                Native.WmMouseMove => Move(at),
                Native.WmLButtonDown => _machine.OnLeftDown(at),
                Native.WmLButtonUp => _machine.OnLeftUp(at),
                _ => _machine.OnOtherMouse(),
            };
            SyncTimers();
            if (hide) return 1;
        }
        return Native.CallNextHookEx(0, code, wParam, lParam);
    }

    /// <summary>Costs the hook nothing while nobody listens.</summary>
    private void Tell(UserInputKind kind, PixelPoint at)
    {
        if (UserActed is not null) _events.Add(() => UserActed?.Invoke(new(kind, at)));
    }

    private bool Move(PixelPoint at)
    {
        _machine.OnMove(at);
        return false;
    }

    bool IActivationHost.MenuKeyEnabled => settings.Current.MenuKeyEnabled;
    SummonKey IActivationHost.SummonKey => settings.Current.SummonKey;

    PixelPoint IActivationHost.Cursor
    {
        get
        {
            Native.GetCursorPos(out var p);
            return new(p.X, p.Y);
        }
    }

    bool IActivationHost.IsKeyDown(int vk) => Native.GetAsyncKeyState(vk) < 0;
    PixelRect IActivationHost.MonitorAt(PixelPoint point) => Native.MonitorAt(point);

    void IActivationHost.Inject(params KeyStroke[] keys)
    {
        var inputs = Array.ConvertAll(keys, k => new Native.Input
        {
            Type = 1,
            Key = new()
            {
                Vk = (ushort)k.Vk,
                Scan = (ushort)k.Scan,
                Flags = (k.Extended ? Native.KeyEventExtended : 0) | (k.Up ? Native.KeyEventUp : 0),
                ExtraInfo = InjectedMarker,
            },
        });
        if (Native.SendInput((uint)inputs.Length, inputs, Marshal.SizeOf<Native.Input>()) != inputs.Length)
            Trace.TraceError($"Fuse could not send keys to Windows (error {Marshal.GetLastPInvokeError()}).");
    }

    void IActivationHost.ReplayMouse()
    {
        var (flags, amount) = ReplayOf(_mouse.Message, _mouse.Data.Data, Native.GetSystemMetrics(Native.SmSwapButton) != 0);
        if (flags == 0) return;
        Native.Input[] input = [new() { Type = 0, Mouse = new() { Data = amount, Flags = flags, ExtraInfo = InjectedMarker } }];
        if (Native.SendInput(1, input, Marshal.SizeOf<Native.Input>()) != 1)
            Trace.TraceError($"Fuse could not send a mouse event to Windows (error {Marshal.GetLastPInvokeError()}).");
    }

    /// <summary>Messages name the button after the user's swap, SendInput the one before it, so with swapped buttons left and right change places.</summary>
    internal static (uint Flags, int Amount) ReplayOf(int message, int data, bool isSwapped) => message switch
    {
        Native.WmLButtonDown => (isSwapped ? Native.MouseEventRightDown : Native.MouseEventLeftDown, 0),
        Native.WmRButtonDown => (isSwapped ? Native.MouseEventLeftDown : Native.MouseEventRightDown, 0),
        Native.WmMButtonDown => (Native.MouseEventMiddleDown, 0),
        Native.WmXButtonDown => (Native.MouseEventXDown, data >> 16),
        Native.WmMouseWheel => (Native.MouseEventWheel, data >> 16),
        Native.WmMouseHWheel => (Native.MouseEventHWheel, data >> 16),
        _ => (0u, 0),
    };

    void IActivationHost.Started(PixelPoint at) => _events.Add(() => Started?.Invoke(at));
    void IActivationHost.Drawing(PixelPoint at) => _events.Add(() => Drawing?.Invoke(at));
    void IActivationHost.LassoCompleted(LassoGesture gesture) => _events.Add(() => LassoCompleted?.Invoke(gesture));
    void IActivationHost.Ended(ActivationEnd end) => _events.Add(() => Ended?.Invoke(end));
}

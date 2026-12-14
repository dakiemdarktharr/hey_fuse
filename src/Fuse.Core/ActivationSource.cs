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
public sealed class ActivationSource(ISettingsStore settings) : IActivationSource, IActivationHost
{
    private const uint MenuHoldMs = 350, HeldCheckMs = 100, WatchdogMs = 5000;
    /// <summary>Marks our own injected keys so the hook lets them through.</summary>
    private const nint InjectedMarker = 0x46555345;

    private readonly BlockingCollection<Action> _events = [];
    private ActivationMachine _machine = null!;
    // Kept in fields so the garbage collector does not free them while Windows holds the pointers.
    private Native.HookProc _keyProc = null!, _mouseProc = null!;
    private Native.WinEventProc _desktopProc = null!;
    private nint _keyHook, _mouseHook, _menuTimer, _heldTimer;
    private Thread? _hookThread, _eventThread;
    private uint _hookThreadId;
    private int _lastHookTime;
    private bool _disposed;

    public event Action<PixelPoint>? Started;
    public event Action<PixelPoint>? Drawing;
    public event Action<LassoGesture>? LassoCompleted;
    /// <summary>
    /// Raised once per hold, when the keys are released or the hold is cancelled. After a completed loop the hold goes on, so
    /// Cancelled can still follow <see cref="LassoCompleted"/> when the user presses Esc.
    /// </summary>
    public event Action<ActivationEnd>? Ended;

    /// <exception cref="InvalidOperationException">The hooks could not be installed. The message is fit for the user.</exception>
    public void Start()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_hookThread is not null) throw new InvalidOperationException("Already started.");
        _machine = new ActivationMachine(this);
        var ready = new TaskCompletionSource();
        _hookThread = new Thread(() => RunHooks(ready)) { IsBackground = true, Name = "Fuse hooks", Priority = ThreadPriority.Highest };
        _hookThread.Start();
        try
        {
            ready.Task.GetAwaiter().GetResult();
        }
        catch (Win32Exception e)
        {
            _hookThread = null;
            throw new InvalidOperationException(settings.Current.Language == UiLanguage.English
                ? "Fuse could not listen for its shortcut keys. Restart Fuse; if that fails, check whether security software is blocking it."
                : "Fuse không nhận được phím tắt. Hãy mở lại Fuse; nếu vẫn lỗi, kiểm tra xem phần mềm bảo mật có đang chặn không.", e);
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
            Native.UsePhysicalPixels();
            _hookThreadId = Native.GetCurrentThreadId();
            _keyProc = OnKeyHook;
            _mouseProc = OnMouseHook;
            // Lock screen, Ctrl+Alt+Del and elevation prompts: releases made there never reach us.
            _desktopProc = (_, _, _, _, _, _, _) => _machine.Reset();
            InstallHooks();
            desktopHook = Native.SetWinEventHook(Native.EventSystemDesktopSwitch, Native.EventSystemDesktopSwitch, 0, _desktopProc, 0, 0, 0);
            if (desktopHook == 0) throw new Win32Exception("SetWinEventHook failed.");
            watchdog = Native.SetTimer(0, 0, WatchdogMs, 0);
        }
        catch (Exception e)
        {
            RemoveHooks();
            ready.SetException(e);
            return;
        }
        ready.SetResult();

        while (Native.GetMessage(out var msg, 0, 0, 0) > 0)
        {
            if (msg.Message == Native.WmApp) _machine.StartDrawing();
            else if (msg.Message != Native.WmTimer) Native.DispatchMessage(msg);
            else if (msg.WParam == _menuTimer) _machine.OnMenuHeld();
            else if (msg.WParam == _heldTimer) _machine.CheckStillHeld();
            else if (msg.WParam == watchdog) ReinstallIfDropped();
            SyncTimers();
        }

        RemoveHooks();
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
        _lastHookTime = Environment.TickCount;
    }

    private void RemoveHooks()
    {
        if (_keyHook != 0) Native.UnhookWindowsHookEx(_keyHook);
        if (_mouseHook != 0) Native.UnhookWindowsHookEx(_mouseHook);
        _keyHook = _mouseHook = 0;
    }

    /// <summary>Windows removes a slow hook without telling anyone. User input we did not see is the only sign.</summary>
    private void ReinstallIfDropped()
    {
        var input = new Native.LastInput { Size = Marshal.SizeOf<Native.LastInput>() };
        if (!Native.GetLastInputInfo(ref input) || input.Time - _lastHookTime < 1000) return;
        RemoveHooks();
        _machine.Reset();
        InstallHooks();
    }

    private void SyncTimers()
    {
        Sync(ref _menuTimer, _machine.IsMenuPending, MenuHoldMs);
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
        _lastHookTime = Environment.TickCount;
        if (code >= 0)
        {
            var data = Marshal.PtrToStructure<Native.KeyboardHookData>(lParam);
            if (data.ExtraInfo != InjectedMarker)
            {
                var hide = _machine.OnKey(new(data.Vk, data.Scan, (data.Flags & Native.LlkhfExtended) != 0, (data.Flags & Native.LlkhfUp) != 0));
                SyncTimers();
                if (hide) return 1;
            }
        }
        return Native.CallNextHookEx(0, code, wParam, lParam);
    }

    private nint OnMouseHook(int code, nint wParam, nint lParam)
    {
        _lastHookTime = Environment.TickCount;
        if (code >= 0 && (int)wParam is Native.WmMouseMove or Native.WmLButtonDown or Native.WmLButtonUp)
        {
            var pt = Marshal.PtrToStructure<Native.MouseHookData>(lParam).Pt;
            var at = new PixelPoint(pt.X, pt.Y);
            var hide = false;
            switch ((int)wParam)
            {
                case Native.WmMouseMove: _machine.OnMove(at); break;
                case Native.WmLButtonDown: hide = _machine.OnLeftDown(at); break;
                case Native.WmLButtonUp: hide = _machine.OnLeftUp(at); break;
            }
            SyncTimers();
            if (hide) return 1;
        }
        return Native.CallNextHookEx(0, code, wParam, lParam);
    }

    bool IActivationHost.MenuKeyEnabled => settings.Current.MenuKeyEnabled;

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

    void IActivationHost.Started(PixelPoint at) => _events.Add(() => Started?.Invoke(at));
    void IActivationHost.Drawing(PixelPoint at) => _events.Add(() => Drawing?.Invoke(at));
    void IActivationHost.LassoCompleted(LassoGesture gesture) => _events.Add(() => LassoCompleted?.Invoke(gesture));
    void IActivationHost.Ended(ActivationEnd end) => _events.Add(() => Ended?.Invoke(end));
}

using System.ComponentModel;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Threading;
using Fuse.Contracts;

namespace Fuse.Overlay.Windows;

/// <summary>The real desktop: one transparent, always-on-top window per surface, hidden from the taskbar and Alt+Tab.</summary>
internal sealed class WindowStage : IStage, IDisposable
{
    private readonly List<Surface> _surfaces = [];
    private readonly HwndSource _messages;
    private IReadOnlyList<MonitorArea> _monitors;
    private readonly Dictionary<int, Action> _keys = [];
    private int _lastKey;
    /// <summary>The window the user was in before any of Fuse's. Shared, because the keyboard can go from one of ours to another.</summary>
    private nint _previous;

    public WindowStage()
    {
        if (!Native.AreDpiAwarenessContextsEqual(Native.GetThreadDpiAwarenessContext(), -4))
            throw new InvalidOperationException("The overlay needs per-monitor DPI awareness V2. Set dpiAwareness to PerMonitorV2 in the app manifest.");
        _monitors = Native.Monitors();
        // Later, a moment without monitors keeps the last list; at the start there is none to keep.
        if (_monitors.Count == 0) throw new InvalidOperationException("Windows reports no monitor, so the overlay has nowhere to draw. Connect a display and start Fuse again.");
        // A hidden top-level window, because message-only windows are not told about display changes.
        _messages = new HwndSource(new HwndSourceParameters("Fuse overlay messages") { WindowStyle = 0, ExtendedWindowStyle = (int)Native.ExToolWindow });
        _messages.AddHook(OnMessage);
        // WPF learns of the animation setting in a window of its own, maybe after this one was told.
        SystemParameters.StaticPropertyChanged += OnSystemParameter;
    }

    private void OnSystemParameter(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(SystemParameters.ClientAreaAnimation)) _messages.Dispatcher.BeginInvoke(() => SettingsChanged?.Invoke());
    }

    public IReadOnlyList<MonitorArea> Monitors => _monitors;
    public PixelPoint? Cursor => Native.Cursor();
    public bool MotionEnabled => SystemParameters.ClientAreaAnimation;
    public PixelPoint? WorkingWindow
    {
        get
        {
            var front = Native.GetForegroundWindow();
            if (front == 0 || Native.ClassName(front) is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd") return null;
            Native.GetWindowThreadProcessId(front, out var process);
            if (process == Environment.ProcessId || Native.IsAway(front) || !Native.GetWindowRect(front, out var rect)) return null;
            return rect.ToPixels().Center;
        }
    }

    public bool IsExplorerInFront => Native.ClassName(Native.GetForegroundWindow()) is "CabinetWClass" or "Progman" or "WorkerW";
    public event Action? DisplayChanged;
    public event Action? SettingsChanged;
    public event Action<string>? Noted;

    /// <summary>Puts a window somewhere and gives Windows' error, or 0. Tests refuse instead.</summary>
    internal Func<nint, nint, PixelRect, uint, int> Move { get; set; } = (hwnd, after, at, flags) =>
        Native.SetWindowPos(hwnd, after, at.X, at.Y, at.Width, at.Height, flags) ? 0 : Math.Max(1, Marshal.GetLastPInvokeError());

    public bool IsFullscreenInFront(MonitorArea monitor)
    {
        var front = Native.GetForegroundWindow();
        // The desktop and the taskbar cover a screen too, and Fuse's own windows are not someone else's game.
        if (front == 0 || Native.ClassName(front) is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd") return false;
        Native.GetWindowThreadProcessId(front, out var process);
        if (process == Environment.ProcessId || !Native.GetWindowRect(front, out var rect)) return false;
        PixelRect window = rect.ToPixels(), screen = monitor.Bounds;
        if (window.X > screen.X || window.Y > screen.Y || window.X + window.Width < screen.X + screen.Width || window.Y + window.Height < screen.Y + screen.Height) return false;
        return !HasFrame(Native.GetWindowLongPtr(front, -16));
    }

    /// <summary>
    /// Whether a window that covers its whole screen is an ordinary one, by its style. An app that draws its own title bar, as Codex does,
    /// has no caption, and maximized while the taskbar hides itself it covers the screen exactly as a game does; it still has a sizing frame.
    /// </summary>
    internal static bool HasFrame(long style)
    {
        const long caption = 0x00C00000, sizing = 0x00040000, maximized = 0x01000000;
        return (style & caption) == caption || (style & (sizing | maximized)) == (sizing | maximized);
    }

    public ISurface Create(FrameworkElement content, SurfaceLayer layer)
    {
        var surface = new Surface(this, content, layer);
        _surfaces.Add(surface);
        return surface;
    }

    public IDisposable WatchKeys(IReadOnlyList<Key> keys, Action<Key> pressed, ModifierKeys alsoHeld = ModifierKeys.None, Action<Key, ModifierKeys>? taken = null)
    {
        // RegisterHotKey's MOD_ALT, MOD_CONTROL, MOD_SHIFT and MOD_WIN have the same values as ModifierKeys.
        uint[] modifiers = alsoHeld == ModifierKeys.None ? [0] : [0, (uint)alsoHeld];
        const int alreadyRegistered = 1409;
        var ids = new List<int>();
        var release = new Release(() =>
        {
            foreach (var id in ids)
            {
                _keys.Remove(id);
                Native.UnregisterHotKey(_messages.Handle, id);
            }
        });
        foreach (var key in keys)
        foreach (var held in modifiers)
        {
            // Ids for an app's own hot keys end at 0xBFFF.
            var id = _lastKey = _lastKey % 0xBFFF + 1;
            if (!Native.RegisterHotKey(_messages.Handle, id, held, (uint)KeyInterop.VirtualKeyFromKey(key)))
            {
                var error = Marshal.GetLastPInvokeError();
                if (error == alreadyRegistered)
                {
                    taken?.Invoke(key, (ModifierKeys)held);
                    continue;
                }
                release.Dispose();
                throw new Win32Exception(error);
            }
            ids.Add(id);
            _keys[id] = () => pressed(key);
        }
        return release;
    }

    public IDisposable WatchClicksElsewhere(Action clicked)
    {
        // Looking at the buttons a few times a second is enough here, and unlike a mouse hook it can never slow the pointer down.
        int[] buttons = [0x01, 0x02, 0x04];
        bool Pressed() => buttons.Aggregate(false, (any, b) => Native.GetAsyncKeyState(b) != 0 || any);
        Pressed();
        var timer = new DispatcherTimer(DispatcherPriority.Input) { Interval = TimeSpan.FromMilliseconds(40) };
        timer.Tick += (_, _) =>
        {
            // A click on another desktop is not a click elsewhere on this one.
            if (!Pressed() || Native.Cursor() is not { } at) return;
            var window = Native.WindowFromPoint(new() { X = at.X, Y = at.Y });
            if (_surfaces.All(s => s.Handle != window)) clicked();
        };
        timer.Start();
        return new Release(timer.Stop);
    }

    private nint OnMessage(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
    {
        if (message == Native.WmHotkey) _keys.GetValueOrDefault((int)wParam)?.Invoke();
        else if (message is Native.WmDisplayChange or Native.WmSettingChange)
        {
            var now = Native.Monitors();
            // No monitor at all happens for a moment while a laptop switches screens.
            if (now.Count > 0 && !now.SequenceEqual(_monitors))
            {
                _monitors = now;
                DisplayChanged?.Invoke();
            }
        }
        if (message is Native.WmSettingChange or Native.WmTimeChange)
        {
            // .NET remembers the zone and the user's formats until told otherwise.
            TimeZoneInfo.ClearCachedData();
            CultureInfo.CurrentCulture.ClearCachedData();
            _messages.Dispatcher.BeginInvoke(() => SettingsChanged?.Invoke());
        }
        return 0;
    }

    private bool _orderAsked, _isOrdering;

    /// <summary>A window of Fuse's moved up or down among all windows: looked at once the moving is over.</summary>
    private void CheckOrder()
    {
        if (_orderAsked || _isOrdering) return;
        _orderAsked = true;
        _messages.Dispatcher.BeginInvoke(() =>
        {
            _orderAsked = false;
            PutInOrder();
        });
    }

    /// <summary>
    /// Later layers in front, whoever changed that. The island over its own panel would be a black slab on which no button answers, so
    /// a wrong order is not left until something else is shown.
    /// </summary>
    private void PutInOrder()
    {
        _isOrdering = true;
        try
        {
            // From the front layer back, so each goes behind one that is already right.
            foreach (var surface in _surfaces.Where(s => s.IsVisible).OrderByDescending(s => s.Layer).ToArray()) surface.StayBehind();
        }
        finally
        {
            _isOrdering = false;
        }
    }

    public void Dispose()
    {
        SystemParameters.StaticPropertyChanged -= OnSystemParameter;
        foreach (var surface in _surfaces.ToArray()) surface.Dispose();
        _messages.Dispose();
    }

    private sealed class Release(Action action) : IDisposable
    {
        private Action? _action = action;
        public void Dispose() => Interlocked.Exchange(ref _action, null)?.Invoke();
    }

    private sealed class Surface : ISurface
    {
        private readonly WindowStage _stage;
        private readonly SurfaceLayer _layer;
        private readonly Window _window;
        private readonly nint _hwnd;
        private readonly DispatcherTimer _retry;
        private bool _disposed, _isMisplaced;
        /// <summary>Where the window ended when it last went elsewhere than asked, without an error.</summary>
        private PixelRect? _endedAt;

        public Surface(WindowStage stage, FrameworkElement content, SurfaceLayer layer)
        {
            (_stage, _layer) = (stage, layer);
            // The island answers clicks but never comes to the front for them, whatever WPF makes of the style below.
            KeepsAppInFront = layer == SurfaceLayer.Tia;
            _retry = new() { Interval = TimeSpan.FromSeconds(1) };
            _retry.Tick += (_, _) => Place(null, isRetry: true);
            _window = new Window
            {
                WindowStyle = WindowStyle.None, ResizeMode = ResizeMode.NoResize, AllowsTransparency = true, Background = null,
                ShowInTaskbar = false, ShowActivated = false, Topmost = true, WindowStartupLocation = WindowStartupLocation.Manual,
                Title = "Fuse", Content = content, Left = 0, Top = 0, Width = 1, Height = 1,
            };
            _hwnd = new WindowInteropHelper(_window).EnsureHandle();
            var style = Native.GetWindowLongPtr(_hwnd, Native.GwlExStyle) | Native.ExToolWindow;
            if (layer is SurfaceLayer.Canvas or SurfaceLayer.Glow) style |= Native.ExTransparent | Native.ExNoActivate;
            // Clicking or dragging Tia leaves the user's app in front; only panels take the keyboard.
            if (layer == SurfaceLayer.Tia) style |= Native.ExNoActivate;
            Native.SetWindowLongPtr(_hwnd, Native.GwlExStyle, style);
            // Keeps Windows from treating a screen-sized drawing as a full-screen app, which would hide the taskbar.
            if (!Native.SetProp(_hwnd, "NonRudeHWND", 1)) throw new Win32Exception();
            _window.Activated += (_, _) => IsActive = true;
            _window.Deactivated += (_, _) =>
            {
                IsActive = false;
                Deactivated?.Invoke();
            };
            HwndSource.FromHwnd(_hwnd).AddHook(OnMessage);
            // Closing is the app's decision; Alt+F4 on a panel only puts it away.
            _window.Closing += (_, e) =>
            {
                if (_disposed) return;
                e.Cancel = true;
                _window.Dispatcher.BeginInvoke(() =>
                {
                    if (_disposed) return;
                    Hide();
                    PutAway?.Invoke();
                });
            };
        }

        public nint Handle => _hwnd;
        public SurfaceLayer Layer => _layer;
        public bool KeepsAppInFront { get; set; }
        public bool IsVisible => _window.IsVisible;
        public bool IsActive { get; private set; }
        public PixelRect Bounds { get; private set; }
        public event Action? Deactivated;
        public event Action? PutAway;

        private nint OnMessage(nint hwnd, int message, nint wParam, nint lParam, ref bool handled)
        {
            const int mouseActivate = 0x21, noActivate = 3;
            if (message == mouseActivate && KeepsAppInFront)
            {
                handled = true;
                return noActivate;
            }
            // About to take focus from the app the user is in: note which one, to give it back.
            if (message == mouseActivate) Remember();
            if (message == Native.WmGetMinMaxInfo)
            {
                // Windows lets a window be only a little larger than the screens. A panel's reaches past the top edge, for what sticks out of
                // it, and down to the bottom. Not handled here: WPF reads the same numbers for how large the content may be.
                var limits = Marshal.PtrToStructure<Native.MinMaxInfo>(lParam);
                limits.MaxTrackSize = new() { X = short.MaxValue, Y = short.MaxValue };
                Marshal.StructureToPtr(limits, lParam, false);
            }
            if (message == Native.WmWindowPosChanging && _window.IsVisible)
            {
                // However it is raised, by a click, by becoming active or by another program, it stops behind what belongs in front of it.
                var to = Marshal.PtrToStructure<Native.WindowPos>(lParam);
                if ((to.Flags & Native.SwpNoZOrder) == 0 && InFront() is { } front)
                {
                    to.After = front;
                    Marshal.StructureToPtr(to, lParam, false);
                }
            }
            if (message == Native.WmWindowPosChanged && (Marshal.PtrToStructure<Native.WindowPos>(lParam).Flags & Native.SwpNoZOrder) == 0) _stage.CheckOrder();
            return 0;
        }

        public void Show(PixelRect bounds)
        {
            if (_window.IsVisible && bounds == Bounds && !_isMisplaced) return;
            Bounds = bounds;
            Place(_window.IsVisible ? null : Above());
            if (_window.IsVisible) return;
            _window.Show();
            // Showing lets WPF apply its own idea of size and scale once.
            Place(Above());
        }

        /// <summary>
        /// A refusal never throws: this runs on timers and on every frame, where the same error would come back for as long as the trouble
        /// lasts. It is logged once, and tried again each second until it works, or until Windows has twice taken it and put the window at
        /// the same other place: that is a limit, and more asking changes nothing.
        /// </summary>
        private void Place(nint? after, bool isRetry = false)
        {
            PixelRect? ended = null;
            var error = 0;
            for (var attempt = 0; attempt < 3; attempt++)
            {
                error = _stage.Move(_hwnd, after ?? 0, Bounds, Native.SwpNoActivate | (after is null ? Native.SwpNoZOrder : 0));
                if (error != 0) break;
                // Crossing to a monitor with another scale makes WPF resize the window to keep its size in units.
                ended = Native.GetWindowRect(_hwnd, out var now) ? now.ToPixels() : null;
                if (ended != Bounds) continue;
                _isMisplaced = false;
                _endedAt = null;
                _retry.Stop();
                return;
            }
            if (isRetry && error == 0 && ended is not null && ended == _endedAt)
            {
                _isMisplaced = false;
                _retry.Stop();
                _stage.Noted?.Invoke($"Windows keeps Fuse's {_layer} window at {ended} instead of {Bounds}. It is left there.");
                return;
            }
            _endedAt = error == 0 ? ended : null;
            _retry.Start();
            if (_isMisplaced) return;
            _isMisplaced = true;
            _stage.Noted?.Invoke($"Windows did not put Fuse's {_layer} window at {Bounds}: {(error != 0 ? new Win32Exception(error).Message : $"it is at {ended}")}. Trying again every second.");
        }

        /// <summary>Directly behind every visible surface that belongs in front, otherwise on top of everything.</summary>
        private nint Above() => InFront() ?? Native.Topmost;

        /// <summary>Of the surfaces that belong in front, the one furthest back, whichever layer it is: behind that one is behind them all.</summary>
        private nint? InFront()
        {
            nint? last = null;
            foreach (var s in _stage._surfaces)
                if (s != this && s._layer > _layer && s._window.IsVisible && (last is not { } found || Native.IsInFront(found, s._hwnd))) last = s._hwnd;
            return last;
        }

        /// <summary>Goes back behind the surfaces that belong in front, if it is before one of them.</summary>
        public void StayBehind()
        {
            if (_stage._surfaces.Any(s => s._layer > _layer && s._window.IsVisible && Native.IsInFront(_hwnd, s._hwnd))) Place(Above());
        }

        public void Hide()
        {
            _retry.Stop();
            if (!_window.IsVisible) return;
            ReleaseFocus();
            _window.Hide();
        }

        public void ReleaseFocus()
        {
            if (Native.GetForegroundWindow() == _hwnd && _stage._previous != 0 && Native.IsWindow(_stage._previous)) Native.SetForegroundWindow(_stage._previous);
        }

        private void Remember()
        {
            var front = Native.GetForegroundWindow();
            if (_stage._surfaces.All(s => s._hwnd != front)) _stage._previous = front;
        }

        public bool Activate()
        {
            Remember();
            if (!TakeFocus())
            {
                // Windows only lets the app the user is working in hand over the keyboard, so join its input queue for a moment.
                uint front = Native.GetWindowThreadProcessId(_stage._previous, out _), own = Native.GetCurrentThreadId();
                if (front == 0 || front == own || !Native.AttachThreadInput(own, front, true)) return false;
                try
                {
                    if (!TakeFocus()) return false;
                }
                finally
                {
                    Native.AttachThreadInput(own, front, false);
                }
            }
            return _window.Activate();
        }

        private bool TakeFocus()
        {
            Native.SetForegroundWindow(_hwnd);
            return Native.GetForegroundWindow() == _hwnd;
        }

        public void Dispose()
        {
            if (_disposed) return;
            _disposed = true;
            _retry.Stop();
            _stage._surfaces.Remove(this);
            _window.Content = null;
            _window.Close();
        }
    }
}

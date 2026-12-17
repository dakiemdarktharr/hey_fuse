using System.Diagnostics;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay;

/// <summary>Everything drawn straight on the screen: cursor glow, trail, marks and Tia. Use on the UI thread.</summary>
internal sealed class ScreenLayer : IDisposable
{
    private static readonly TimeSpan FlightTime = TimeSpan.FromMilliseconds(420);

    private readonly IStage _stage;
    private readonly List<(CanvasView View, ISurface Surface)> _canvases = [];
    private readonly ISurface _tiaSurface, _glowSurface;
    private readonly Stopwatch _flightClock = new();
    private IReadOnlyList<CanvasMark> _marks = [];
    private bool _pointing;
    private (PixelPoint From, PixelPoint To, Action Arrived)? _flight;
    private (PixelPoint Cursor, PixelPoint Tia, bool Moved)? _drag;
    private MascotMood _mood = MascotMood.Hidden;
    private PointDirection _direction;
    private PixelPoint _at;
    private CanvasView? _trail;
    private bool _placed, _glow, _ticking, _hasPanel;

    public ScreenLayer(IStage stage)
    {
        _stage = stage;
        Tia = new TiaView { MotionEnabled = stage.MotionEnabled, Cursor = Cursors.Hand }.Id("Tia");
        _tiaSurface = stage.Create(Tia, SurfaceLayer.Tia);
        _glowSurface = stage.Create(new GlowView(), SurfaceLayer.Glow);
        stage.DisplayChanged += OnDisplayChanged;
        Tia.MouseLeftButtonDown += (_, e) =>
        {
            if (_stage.Cursor is not { } cursor) return;
            BeginDrag(cursor);
            Tia.CaptureMouse();
            e.Handled = true;
        };
        Tia.MouseMove += (_, _) =>
        {
            if (_stage.Cursor is { } cursor) DragTo(cursor);
        };
        Tia.MouseLeftButtonUp += (_, _) => Tia.ReleaseMouseCapture();
        Tia.LostMouseCapture += (_, _) => EndDrag();
    }

    public TiaView Tia { get; }
    public bool IsPointing => _pointing;
    /// <summary>Flying or being dragged.</summary>
    public bool IsTravelling => _flight is not null || _drag is { Moved: true };
    public IReadOnlyList<CanvasMark> Marks => _marks;
    public IEnumerable<CanvasView> Canvases => _canvases.Select(c => c.View);

    /// <summary>Keeps Tia where she is while a panel hangs on her, and visible even when the app hid her.</summary>
    public bool HasPanel
    {
        get => _hasPanel;
        set
        {
            if (value == _hasPanel) return;
            _hasPanel = value;
            ShowTia();
        }
    }

    public event Action? TiaClicked;
    /// <summary>She is somewhere else, or has started or stopped travelling.</summary>
    public event Action? TiaMoved;

    public MonitorArea Monitor => Placement.MonitorAt(_stage.Monitors, _placed ? _at : Pointer());

    /// <summary>Something worth a line in the log. Said once per spell, never per frame.</summary>
    public event Action<string>? Noted;

    private bool _isCursorLost;

    /// <summary>
    /// The cursor, or Tia when Windows will not give it (lock screen, a UAC prompt): nothing is placed by a cursor read that failed,
    /// and placing never throws for it.
    /// </summary>
    private PixelPoint Pointer()
    {
        if (_stage.Cursor is { } cursor)
        {
            _isCursorLost = false;
            return cursor;
        }
        if (!_isCursorLost)
        {
            _isCursorLost = true;
            Noted?.Invoke("Windows did not give the cursor position (lock screen, UAC prompt or another desktop); panels are placed beside Tia until it does.");
        }
        if (_placed) return _at;
        var primary = _stage.Monitors.FirstOrDefault(m => m.Bounds.Contains(new PixelPoint(0, 0))) ?? _stage.Monitors[0];
        return primary.Work.Center;
    }

    public PixelRect TiaBody
    {
        get
        {
            EnsurePlaced();
            return Placement.TiaBody(_at, Monitor);
        }
    }

    // ---- Cursor glow and trail

    public void SetGlow(bool on)
    {
        if (on == _glow) return;
        _glow = on;
        if (!on)
        {
            _glowSurface.Hide();
            return;
        }
        EndPointing();
        Follow();
        Tick();
    }

    private void Follow()
    {
        // Nothing to follow while Windows hides the cursor from Fuse.
        if (_stage.Cursor is not { } cursor) return;
        var monitor = Placement.MonitorAt(_stage.Monitors, cursor);
        var size = Placement.Px(GlowView.Diameter, monitor);
        _glowSurface.Show(new(cursor.X - size / 2, cursor.Y - size / 2, size, size));
        if (!_hasPanel && _flight is null) MoveTia(Placement.BesideCursor(cursor, monitor));
    }

    private PixelRect? _trailBounds;

    /// <summary>Where the last trail was drawn, until it is taken: the area the answer is about, for the wait not to cover it.</summary>
    public PixelRect? LastLoop { get; set; }

    public void AddTrail(IReadOnlyList<PixelPoint> points)
    {
        if (points.Count == 0) return;
        int left = points.Min(p => p.X), top = points.Min(p => p.Y), right = points.Max(p => p.X) + 1, bottom = points.Max(p => p.Y) + 1;
        if (_trailBounds is { } b) (left, top, right, bottom) = (Math.Min(left, b.X), Math.Min(top, b.Y), Math.Max(right, b.X + b.Width), Math.Max(bottom, b.Y + b.Height));
        _trailBounds = new(left, top, right - left, bottom - top);
        // A loop belongs to the monitor it started on.
        _trail ??= Canvas(Placement.MonitorAt(_stage.Monitors, points[0]));
        _trail.AddTrail(points);
        Refresh();
    }

    /// <summary>The trail did not make a loop: it fades with a hint, clear of Tia.</summary>
    public void MissTrail(string hint)
    {
        _trail?.MissTrail(hint, [TiaBody]);
        _trail = null;
        (_trailBounds, LastLoop) = (null, null);
        Refresh();
    }

    public void ClearTrail()
    {
        _trail?.ClearTrail();
        _trail = null;
        LastLoop = _trailBounds ?? LastLoop;
        _trailBounds = null;
        Refresh();
    }

    // ---- Marks

    /// <summary>One area seen another way at a time. Null takes it away.</summary>
    public void ShowView(PixelRect area, ImageSource? picture)
    {
        var home = picture is null ? null : Placement.MonitorAt(_stage.Monitors, area.Center);
        if (home is not null) Canvas(home).ShowView(area, picture);
        foreach (var (view, _) in _canvases.Where(c => c.View.Monitor != home)) view.ShowView(area, null);
        Refresh();
    }

    public void ShowMarks(IReadOnlyList<CanvasMark> marks)
    {
        _marks = marks;
        foreach (var monitor in _stage.Monitors)
        {
            var own = marks.Where(m => Placement.MonitorAt(_stage.Monitors, m.Target.Center) == monitor).ToList();
            if (own.Count > 0 || _canvases.Any(c => c.View.Monitor == monitor)) Canvas(monitor).ShowMarks(own);
        }
        Refresh();
    }

    private CanvasView Canvas(MonitorArea monitor)
    {
        if (_canvases.FirstOrDefault(c => c.View.Monitor == monitor).View is { } known) return known;
        var view = new CanvasView(monitor);
        view.Faded += Refresh;
        _canvases.Add((view, _stage.Create(view, SurfaceLayer.Canvas)));
        return view;
    }

    /// <summary>A canvas with nothing on it is hidden, so an idle Fuse costs nothing to compose.</summary>
    private void Refresh()
    {
        foreach (var (view, surface) in _canvases)
            if (view.IsEmpty) surface.Hide();
            else surface.Show(view.Monitor.Bounds);
    }

    // ---- Tia

    public void SetMood(MascotMood mood)
    {
        _mood = mood;
        // Talking or thinking on does not undo pointing; these three do.
        if (mood is MascotMood.Hidden or MascotMood.Happy or MascotMood.Confused) EndPointing();
        ShowTia();
    }

    private void ShowTia()
    {
        // At rest she is away: Idle shows her only while a panel hangs on her, and a panel always brings her.
        var mood = _pointing || _flight is not null ? MascotMood.Pointing
            : _mood is MascotMood.Hidden or MascotMood.Idle ? _hasPanel ? MascotMood.Idle : MascotMood.Hidden
            : _mood;
        if (mood == MascotMood.Hidden)
        {
            Tia.Show(mood);
            _tiaSurface.Hide();
            return;
        }
        EnsurePlaced();
        Tia.Show(mood, mood == MascotMood.Pointing ? _direction : PointDirection.UpRight);
        MoveTia(_at);
    }

    private void EnsurePlaced()
    {
        if (_placed) return;
        var cursor = Pointer();
        _at = Placement.BesideCursor(cursor, Placement.MonitorAt(_stage.Monitors, cursor));
        _placed = true;
    }

    public void MoveTia(PixelPoint to)
    {
        var moved = !_placed || to != _at;
        (_at, _placed) = (to, true);
        if (Tia.Mood != MascotMood.Hidden)
        {
            var monitor = Monitor;
            int left = Placement.Px(TiaView.Room.Left, monitor), top = Placement.Px(TiaView.Room.Top, monitor);
            _tiaSurface.Show(new(to.X - left, to.Y - top, Placement.Px(TiaView.ViewSize.Width, monitor), Placement.Px(TiaView.ViewSize.Height, monitor)));
        }
        if (moved) TiaMoved?.Invoke();
    }

    /// <summary>Completes when Tia has arrived and the label is up.</summary>
    public Task PointAtAsync(PixelRect target, string label, CancellationToken ct)
    {
        if (ct.IsCancellationRequested) return Task.FromCanceled(ct);
        EndPointing();
        var monitor = Placement.MonitorAt(_stage.Monitors, target.Center);
        (var to, _direction) = Placement.Pointing(target, monitor);
        var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancel = ct.Register(() => Tia.Dispatcher.BeginInvoke(() =>
        {
            if (arrived.TrySetCanceled(ct)) EndPointing();
        }));
        Fly(to, () =>
        {
            cancel.Dispose();
            if (ct.IsCancellationRequested) arrived.TrySetCanceled(ct);
            if (!arrived.TrySetResult()) return;
            _pointing = true;
            Canvas(monitor).ShowTarget(target, label, Placement.TiaBody(to, monitor));
            Refresh();
            ShowTia();
        });
        return arrived.Task;
    }

    public void EndPointing()
    {
        if (_flight is { } flight)
        {
            _flight = null;
            MoveTia(flight.To);
            flight.Arrived();
            TiaMoved?.Invoke();
        }
        if (!_pointing) return;
        _pointing = false;
        foreach (var (view, _) in _canvases) view.ShowTarget(null, null, default);
        Refresh();
        ShowTia();
    }

    private void Fly(PixelPoint to, Action arrived)
    {
        EnsurePlaced();
        if (!_stage.MotionEnabled || Tia.Mood == MascotMood.Hidden)
        {
            MoveTia(to);
            arrived();
            return;
        }
        _flight = (_at, to, arrived);
        _flightClock.Restart();
        ShowTia();
        Tick();
    }

    private void Tick()
    {
        if (_ticking) return;
        _ticking = true;
        CompositionTarget.Rendering += OnFrame;
    }

    private void OnFrame(object? sender, EventArgs e)
    {
        if (_glow) Follow();
        StepFlight(_flightClock.Elapsed / FlightTime);
        if (_glow || _flight is not null) return;
        CompositionTarget.Rendering -= OnFrame;
        _ticking = false;
    }

    internal void StepFlight(double progress)
    {
        if (_flight is not { } f) return;
        if (progress >= 1)
        {
            _flight = null;
            MoveTia(f.To);
            f.Arrived();
            TiaMoved?.Invoke();
            return;
        }
        var t = Rig.EaseInOut(progress);
        double dx = f.To.X - f.From.X, dy = f.To.Y - f.From.Y;
        var arc = Math.Min(60 * Monitor.Scale, Math.Sqrt(dx * dx + dy * dy) * .12) * 4 * t * (1 - t);
        MoveTia(new((int)Math.Round(f.From.X + dx * t), (int)Math.Round(f.From.Y + dy * t - arc)));
    }

    // ---- Dragging

    internal void BeginDrag(PixelPoint cursor)
    {
        EnsurePlaced();
        _drag = (cursor, _at, false);
    }

    internal void DragTo(PixelPoint cursor)
    {
        if (_drag is not { } drag) return;
        int dx = cursor.X - drag.Cursor.X, dy = cursor.Y - drag.Cursor.Y;
        var scale = Monitor.Scale;
        if (!drag.Moved)
        {
            if (Math.Sqrt((double)dx * dx + (double)dy * dy) <= 5 * scale) return;
            EndPointing();
            _drag = drag with { Moved = true };
        }
        Tia.Lean(dx / scale);
        MoveTia(Placement.KeepTia(new(drag.Tia.X + dx, drag.Tia.Y + dy), Placement.MonitorAt(_stage.Monitors, cursor)));
    }

    internal void EndDrag()
    {
        if (_drag is not { } drag) return;
        _drag = null;
        if (drag.Moved)
        {
            Tia.Play(TiaMotion.Splat);
            TiaMoved?.Invoke();
        }
        else TiaClicked?.Invoke();
    }

    private void OnDisplayChanged()
    {
        // The old places mean nothing on the new arrangement; marks are redrawn, pointing is not.
        EndPointing();
        foreach (var (_, surface) in _canvases) surface.Dispose();
        _canvases.Clear();
        _trail = null;
        ShowMarks(_marks);
        if (_placed) MoveTia(Placement.KeepTia(_at, Monitor));
    }

    public void Dispose()
    {
        _stage.DisplayChanged -= OnDisplayChanged;
        if (_ticking) CompositionTarget.Rendering -= OnFrame;
        Tia.Stop();
        foreach (var (_, surface) in _canvases) surface.Dispose();
        _tiaSurface.Dispose();
        _glowSurface.Dispose();
    }
}

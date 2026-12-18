using System.Diagnostics;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Island;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay;

/// <summary>Everything drawn straight on the screen: cursor glow, trail, marks, and the island Tia lives in. Use on the UI thread.</summary>
internal sealed class ScreenLayer : IDisposable
{
    /// <summary>The brush's way out to the target and the stroke over it, half each.</summary>
    internal static readonly TimeSpan PaintTime = TimeSpan.FromMilliseconds(1300);

    private readonly IStage _stage;
    private readonly List<(CanvasView View, ISurface Surface)> _canvases = [];
    private readonly ISurface _tiaSurface, _glowSurface;
    private readonly Stopwatch _paintClock = new();
    private IReadOnlyList<CanvasMark> _marks = [];
    private bool _pointing;
    /// <summary>The brush on its way or painting; <see cref="_painted"/> is what it is about, kept until pointing ends.</summary>
    private (PixelRect Target, MonitorArea Monitor, Action Done)? _paint;
    private (PixelRect Target, MonitorArea Monitor)? _painted;
    private MascotMood _mood = MascotMood.Hidden;
    private PixelPoint _at;
    /// <summary>A guide step's target, which the island keeps off while it is painted.</summary>
    private PixelRect? _clear;
    /// <summary>The island sliding along the top edge: from and to its left edge, in screen pixels.</summary>
    private (int From, int To, TimeSpan Time)? _slide;
    private readonly System.Diagnostics.Stopwatch _slideClock = new();
    private CanvasView? _trail;
    private bool _placed, _glow, _ticking, _hasPanel;

    public ScreenLayer(IStage stage)
    {
        _stage = stage;
        Tia = new TiaView { MotionEnabled = stage.MotionEnabled }.Id("Tia");
        Island = new IslandView(Tia) { MotionEnabled = stage.MotionEnabled };
        Island.Clicked += () => TiaClicked?.Invoke();
        Island.RoomChanged += () =>
        {
            if (!_placed) return;
            PlaceIsland(_at);
            // A step's line can make the island wider over its target: it steps further aside.
            if (_clear is not null) StepAside();
        };
        _tiaSurface = stage.Create(Island, SurfaceLayer.Tia);
        Island.Pointer = () =>
        {
            if (_stage.Cursor is not { } cursor) return null;
            var surface = _tiaSurface.Bounds;
            var scale = Monitor.Scale;
            return new System.Windows.Point((cursor.X - surface.X) / scale, (cursor.Y - surface.Y) / scale);
        };
        // The island lives on the screen the pointer is on, while nothing is open on it.
        _follow = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _follow.Tick += (_, _) => FollowPointer();
        _follow.Start();
        _glowSurface = stage.Create(new GlowView(), SurfaceLayer.Glow);
        stage.DisplayChanged += OnDisplayChanged;
        stage.SettingsChanged += OnSettingsChanged;
    }

    public TiaView Tia { get; }
    public IslandView Island { get; }
    private readonly System.Windows.Threading.DispatcherTimer _follow;
    public bool IsPointing => _pointing;
    public bool IsGlowing => _glow;
    /// <summary>The island stays put; kept for what hangs on it.</summary>
    public bool IsTravelling => false;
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
        return Placement.Primary(_stage.Monitors).Work.Center;
    }

    /// <summary>The island at rest, in screen pixels: what panels hang below and what is kept clear of.</summary>
    public PixelRect TiaBody
    {
        get
        {
            EnsurePlaced();
            var monitor = Monitor;
            return new(_at.X, _at.Y, Placement.Px(IslandView.IdleSize.Width, monitor), Placement.Px(IslandView.IdleSize.Height, monitor));
        }
    }

    /// <summary>
    /// Where the resting island's top left corner goes on this monitor: centred, flush with the top edge. A taskbar along the top keeps
    /// the screen's edge for itself, so there the island hangs from the taskbar's lower edge instead, and never covers its buttons.
    /// </summary>
    public static PixelPoint IslandSpot(MonitorArea monitor) =>
        new(monitor.Bounds.X + (monitor.Bounds.Width - Placement.Px(IslandView.IdleSize.Width, monitor)) / 2, monitor.Work.Y + Placement.Px(IslandView.Top, monitor));

    /// <summary>
    /// To the screen of the window the user is working in, or of the pointer when there is none, unless something is open on this one
    /// or the user called Fuse here: from the moment the keys go down until what they asked for is done or let go.
    /// </summary>
    internal void FollowPointer()
    {
        if (!Busy && _mood is not (MascotMood.Listening or MascotMood.Thinking) && (_stage.WorkingWindow ?? _stage.Cursor) is { } working) FollowMonitor(working);
        if (!_placed) return;
        // A game, a video or a slideshow filling the screen hides the resting island; calling Fuse brings it back.
        var away = !Busy && _stage.IsFullscreenInFront(Monitor);
        if (away == IsAway) return;
        IsAway = away;
        if (away)
        {
            _tiaSurface.Hide();
            _tiaShown = false;
        }
        else PlaceIsland(_at);
    }

    /// <summary>Hidden because a fullscreen app is in front.</summary>
    public bool IsAway { get; private set; }
    private bool _tiaShown;

    private bool Busy => _glow || _hasPanel || _painted is not null;

    private void FollowMonitor(PixelPoint cursor)
    {
        var monitor = Placement.MonitorAt(_stage.Monitors, cursor);
        if (_slide is not null)
        {
            // Sliding home after a guide step: let it get there. Called away to another screen, the slide's places mean nothing any more.
            if (monitor == Monitor) return;
            _slide = null;
        }
        var spot = IslandSpot(monitor);
        if (!_placed || spot != _at) PlaceIsland(spot);
    }

    // ---- Cursor glow and trail

    public void SetGlow(bool on)
    {
        if (on == _glow) return;
        _glow = on;
        if (!on)
        {
            _glowSurface.Hide();
            if (!_hasPanel) Island.Show(IslandState.Idle);
            return;
        }
        EndPointing();
        if (IsAway) PlaceIsland(_at);
        // Called on another screen: she comes to it, and shows what can be done.
        if (_stage.Cursor is { } cursor) FollowMonitor(cursor);
        // Over an open panel the island keeps that panel's shape. Lighting up has its own sound, so the menu opens quietly.
        if (!_hasPanel) Island.Show(IslandState.Menu, quiet: true);
        Island.Moved?.Invoke(Fuse.Overlay.Sounds.UiMoment.KeysHeld);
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
        // She is always home in the island; at rest she is simply idle.
        Tia.Show(_mood == MascotMood.Hidden ? MascotMood.Idle : _mood);
        EnsurePlaced();
        PlaceIsland(_at);
    }

    private void EnsurePlaced()
    {
        if (_placed) return;
        _at = IslandSpot(Placement.MonitorAt(_stage.Monitors, Pointer()));
        _placed = true;
    }

    private void PlaceIsland(PixelPoint at)
    {
        var moved = !_placed || at != _at;
        (_at, _placed) = (at, true);
        if (IsAway && Busy) IsAway = false;
        var monitor = Monitor;
        int width = Placement.Px(IslandView.SurfaceWidth, monitor), middle = at.X + Placement.Px(IslandView.IdleSize.Width, monitor) / 2;
        if (!IsAway)
        {
            _tiaSurface.Show(new(middle - width / 2, at.Y, width, Placement.Px(Island.Room, monitor)));
            // Out of the edge as it first shows, and each time it comes back.
            if (!_tiaShown) Island.Appear();
            _tiaShown = true;
        }
        // The cord comes out of her, wherever she goes.
        if (moved && _paint is null && _painted is { } painted) Canvas(painted.Monitor).ShowBrush(painted.Target, CordStart(), 1);
        if (moved) TiaMoved?.Invoke();
    }

    /// <summary>Tia's feet in the island, where the brush's cord comes out.</summary>
    private PixelPoint CordStart()
    {
        EnsurePlaced();
        var monitor = Monitor;
        var feet = Island.TiaFeet;
        var surface = _tiaSurface.Bounds;
        return new(surface.X + Placement.Px(feet.X, monitor), surface.Y + Placement.Px(feet.Y, monitor));
    }

    /// <summary>
    /// Tia stays where she is; her cord carries a brush out to the target and paints over it. Completes when the stroke is down.
    /// The label is not drawn: the step's one line is in her bubble.
    /// </summary>
    public Task PointAtAsync(PixelRect target, string label, CancellationToken ct)
    {
        if (ct.IsCancellationRequested) return Task.FromCanceled(ct);
        EndPointing();
        EnsurePlaced();
        var monitor = Placement.MonitorAt(_stage.Monitors, target.Center);
        var painted = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancel = ct.Register(() => Tia.Dispatcher.BeginInvoke(() =>
        {
            if (painted.TrySetCanceled(ct)) EndPointing();
        }));
        _painted = (target, monitor);
        _clear = target;
        _paint = (target, monitor, () =>
        {
            cancel.Dispose();
            if (ct.IsCancellationRequested) painted.TrySetCanceled(ct);
            if (painted.TrySetResult()) _pointing = true;
        });
        ShowTia();
        StepAside();
        // Without motion the stroke is simply there.
        if (!_stage.MotionEnabled) StepPaint(1);
        else
        {
            _paintClock.Restart();
            StepPaint(0);
            Tick();
        }
        return painted.Task;
    }

    public void EndPointing()
    {
        if (_paint is { } paint)
        {
            // Replaced or put away before the stroke was down: whoever waits for it is not left hanging.
            _paint = null;
            paint.Done();
        }
        if (_clear is not null)
        {
            _clear = null;
            StepAside();
        }
        if (!_pointing && _painted is null) return;
        (_pointing, _painted) = (false, null);
        foreach (var (view, _) in _canvases) view.ShowBrush(null, default, 0);
        Refresh();
        ShowTia();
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
        StepPaint(_paintClock.Elapsed / PaintTime);
        if (_slide is { } slide) Slide(slide, _slideClock.Elapsed / slide.Time);
        if (_glow || _paint is not null || _slide is not null) return;
        CompositionTarget.Rendering -= OnFrame;
        _ticking = false;
    }

    /// <param name="progress">From 0, the brush leaving her, to 1, the stroke down.</param>
    internal void StepPaint(double progress)
    {
        if (_paint is not { } p) return;
        Canvas(p.Monitor).ShowBrush(p.Target, CordStart(), progress);
        Refresh();
        if (progress < 1) return;
        _paint = null;
        p.Done();
        ShowTia();
    }

    /// <summary>The island's rect at home on this monitor, in the shape it now has, in screen pixels.</summary>
    internal PixelRect IslandAtHome
    {
        get
        {
            var monitor = Monitor;
            var home = IslandSpot(monitor);
            int width = Placement.Px(Island.Shape.Width, monitor), middle = home.X + Placement.Px(IslandView.IdleSize.Width, monitor) / 2;
            return new(middle - width / 2, home.Y, width, Placement.Px(Island.Shape.Height, monitor));
        }
    }

    /// <summary>
    /// Where along the top edge the island goes, as a shift from home in screen pixels: 0 unless a step's target, with 12 px to spare, meets it.
    /// Then the nearer side that leaves the whole island on the screen; 0 when neither does.
    /// </summary>
    internal static int Aside(PixelRect island, PixelRect target, MonitorArea monitor)
    {
        var spare = Placement.Px(12, monitor);
        var near = new PixelRect(target.X - spare, target.Y - spare, target.Width + 2 * spare, target.Height + 2 * spare);
        if (!Placement.Overlap(island, near)) return 0;
        // Its shoulders flare past its sides, and stay on the screen.
        int edge = Placement.Px(Notch.Shoulder + 4, monitor), left = near.X - (island.X + island.Width), right = near.X + near.Width - island.X;
        var fits = new[] { left, right }.Where(dx => island.X + dx >= monitor.Bounds.X + edge && island.X + island.Width + dx <= monitor.Bounds.X + monitor.Bounds.Width - edge);
        return fits.Any() ? fits.MinBy(Math.Abs) : 0;
    }

    /// <summary>Off the step's target, or home when there is none, in three phases.</summary>
    private void StepAside()
    {
        if (!_placed) return;
        var monitor = Monitor;
        var to = IslandSpot(monitor).X + (_clear is { } target ? Aside(IslandAtHome, target, monitor) : 0);
        if (to == (_slide?.To ?? _at.X)) return;
        if (!_stage.MotionEnabled)
        {
            _slide = null;
            PlaceIsland(_at with { X = to });
            return;
        }
        // As long as the island's own morph for the same distance.
        var units = Math.Abs(to - _at.X) / monitor.Scale;
        _slide = (_at.X, to, TimeSpan.FromMilliseconds(Math.Min(720, 480 + units * .25)));
        _slideClock.Restart();
        Tick();
    }

    private void Slide((int From, int To, TimeSpan Time) slide, double progress)
    {
        PlaceIsland(_at with { X = slide.From + (int)Math.Round((slide.To - slide.From) * Along(progress)) });
        if (progress >= 1) _slide = null;
    }

    /// <summary>
    /// How far along a slide is, 0 to 1, at a point of its time: a small pull back (to -4% by a fifth of the time),
    /// a strong move past the end (103.5% by 62%), and a relaxed settle.
    /// </summary>
    internal static double Along(double time) => Math.Clamp(time, 0, 1) switch
    {
        < .2 and var t => -.04 * IslandView.In.GetSplineProgress(t / .2),
        < .62 and var t => -.04 + 1.075 * IslandView.Hit.GetSplineProgress((t - .2) / .42),
        var t => 1.035 - .035 * IslandView.Rest.GetSplineProgress((t - .62) / .38),
    };

    private void OnDisplayChanged()
    {
        // The old places mean nothing on the new arrangement; marks are redrawn, pointing is not.
        EndPointing();
        foreach (var (_, surface) in _canvases) surface.Dispose();
        _canvases.Clear();
        _trail = null;
        _slide = null;
        ShowMarks(_marks);
        if (_placed) PlaceIsland(IslandSpot(Monitor));
    }

    private void OnSettingsChanged()
    {
        Tia.MotionEnabled = Island.MotionEnabled = _stage.MotionEnabled;
        Island.Tick();
    }

    public void Dispose()
    {
        _stage.SettingsChanged -= OnSettingsChanged;
        _stage.DisplayChanged -= OnDisplayChanged;
        if (_ticking) CompositionTarget.Rendering -= OnFrame;
        Tia.Stop();
        Island.Stop();
        _follow.Stop();
        foreach (var (_, surface) in _canvases) surface.Dispose();
        _tiaSurface.Dispose();
        _glowSurface.Dispose();
    }
}

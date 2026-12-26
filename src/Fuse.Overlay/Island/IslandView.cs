using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Sounds;

namespace Fuse.Overlay.Island;

/// <summary>What the island is showing.</summary>
internal enum IslandState
{
    /// <summary>Tia and the time; hovering adds "Ask Fuse".</summary>
    Idle,
    /// <summary>The three ways to start, as keycaps. Also while the keys are held.</summary>
    Menu,
    /// <summary>The shape of a panel, which lies over it; Tia sits at its left.</summary>
    Panel,
}

/// <summary>
/// Fuse's home: a black notch grown out of an edge of the screen, the top one until the user drags it elsewhere. It changes shape for what it shows, always the
/// same way round: the old content goes, the shape moves in three phases (a pull up into the edge, the drop, a settle), and the new
/// content comes in from a blur. Content never travels with the shape.
/// </summary>
internal sealed class IslandView : Grid
{
    /// <summary>WPF units. The surface is wide and tall enough for the largest shape and its overshoot.</summary>
    public const double Top = 0, SurfaceWidth = 560, SurfaceHeight = 96;
    /// <summary>On the top and bottom edges: Tia, the time and a finger's room at each end, no more.</summary>
    public static readonly Size IdleSize = new(112, 34), HoverSize = new(178, 34);
    /// <summary>On the left and right edges the same things stand on top of each other.</summary>
    private static readonly Size SideIdle = new(46, 78), SideHover = new(46, 112);
    /// <summary>The menu's height on the top edge, and the room round its keycaps; its width is what they need.</summary>
    public const double MenuHeight = 64;
    private const double MenuEnd = 14, SideSurface = 240;
    /// <summary>How near the end of an edge a shape may come, its shoulder included.</summary>
    internal const double EdgeEnd = Notch.Shoulder + 4;

    public static Size IdleFor(ScreenEdge edge) => edge.IsSide() ? SideIdle : IdleSize;
    public static Size HoverFor(ScreenEdge edge) => edge.IsSide() ? SideHover : HoverSize;
    private const double IdleTia = 26, MenuTia = 40, PanelTia = 30;
    /// <summary>Room on a panel's left for Tia, and how far down she sits on a tall one, in WPF units.</summary>
    public const double TiaRoom = 50, PanelTiaTop = 8;

    // The prototype's three easings: wind-up, hit, rest (CSS cubic-bezier control points).
    // Frozen, so any thread may read them.
    internal static readonly KeySpline In = Frozen(new(.5, 0, .8, .35)), Hit = Frozen(new(.12, .9, .22, 1)), Rest = Frozen(new(.4, 0, .3, 1));

    private static KeySpline Frozen(KeySpline spline)
    {
        spline.Freeze();
        return spline;
    }

    private readonly Notch _pill;
    private readonly Canvas _inside = new() { ClipToBounds = true };
    private readonly Grid _idle;
    private readonly StackPanel _menu, _idleLine;
    /// <summary>One line under the keycaps, such as a key another app has taken.</summary>
    private readonly TextBlock _note;
    private const double NoteRoom = 22;

    /// <summary>What the keycaps need on this edge, and the line under them when there is one.</summary>
    internal Size MenuShape
    {
        get
        {
            foreach (var key in Keys) key.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            var sizes = Keys.Select(k => k.DesiredSize).ToArray();
            var noted = _note.Visibility == Visibility.Visible;
            if (noted) _note.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            return Edge.IsSide()
                ? new(Math.Max(sizes.Max(k => k.Width), noted ? _note.DesiredSize.Width : 0) + 2 * MenuEnd, MenuTia + sizes.Sum(k => k.Height) + 2 * MenuEnd + (noted ? _note.DesiredSize.Height + 6 : 0))
                : new(Math.Min(SurfaceWidth - 2 * EdgeEnd, Math.Max(MenuTia + sizes.Sum(k => k.Width), noted ? _note.DesiredSize.Width : 0) + 2 * MenuEnd), MenuHeight + (noted ? NoteRoom : 0));
        }
    }

    private bool _keysWork;

    /// <summary>The keycaps' keys choose now, as they do while the keys that called Fuse are held. Only then are they drawn.</summary>
    public bool KeysWork
    {
        get => _keysWork;
        set
        {
            _keysWork = value;
            foreach (var key in Keys) key.ShowsKey = value;
        }
    }

    /// <summary>The menu's line under its keycaps; null takes it away.</summary>
    public string? Note
    {
        get => _note.Visibility == Visibility.Visible ? _note.Text : null;
        set
        {
            if (value == Note) return;
            _note.Text = value ?? "";
            _note.Visibility = value is null ? Visibility.Collapsed : Visibility.Visible;
            if (State != IslandState.Menu) return;
            Morph(MenuShape, null, null, null, Lay);
        }
    }
    private readonly Canvas _idleTia = new() { Width = IdleTia, Height = IdleTia }, _menuTia = new() { Width = MenuTia, Height = MenuTia }, _panelTia = new() { Width = PanelTia, Height = PanelTia };
    private readonly TextBlock _ask, _clock;
    private readonly DispatcherTimer _tick;
    private readonly TiaView _tia;
    private Size _shown = IdleSize;

    /// <summary>What the peek says a click does, by the name of its text.</summary>
    public string Offer
    {
        get;
        set
        {
            field = value;
            Relabel();
        }
    } = "IslandAsk";

    public IslandView(TiaView tia, Func<DateTime>? now = null)
    {
        _tia = tia;
        _now = now ?? (() => DateTime.Now);
        Width = SurfaceWidth;
        Height = SurfaceHeight;
        _ask = Line(Words.Get(Offer), 13, FontWeights.Bold);
        _ask.Margin = new(8, 0, 0, 0);
        _ask.Visibility = Visibility.Collapsed;
        _clock = Line("", 13, FontWeights.SemiBold);
        _clock.Margin = new(8, 0, 0, 0);
        _clock.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
        AutomationProperties.SetAutomationId(_clock, "IslandClock");
        _idle = new Grid { Height = IdleSize.Height };
        _idleLine = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Children = { _idleTia, _ask, _clock } };
        _idle.Children.Add(_idleLine);

        Keys =
        [
            new Keycap(Words.Get("IslandAdjustKey"), "1", () => Chosen?.Invoke(MenuChoice.Adjust)).Id("IslandAdjust"),
            new Keycap(Words.Get("IslandAskKey"), "2", () => Chosen?.Invoke(MenuChoice.Ask)).Id("IslandAsk"),
            new Keycap(Words.Get("IslandTermsKey"), "3", () => Chosen?.Invoke(MenuChoice.Terms)).Id("IslandTerms"),
        ];
        Keys[0].IsSelected = true;
        _menu = new StackPanel { Orientation = Orientation.Horizontal, Height = MenuHeight, Visibility = Visibility.Collapsed };
        _menu.Children.Add(_menuTia);
        foreach (var key in Keys)
        {
            key.Margin = new(10, 0, 0, 0);
            key.VerticalAlignment = VerticalAlignment.Center;
            _menu.Children.Add(key);
        }
        _menuTia.VerticalAlignment = VerticalAlignment.Center;
        _idleTia.VerticalAlignment = VerticalAlignment.Center;
        _inside.Children.Add(_idle);
        _inside.Children.Add(_menu);
        _note = Line("", 12, FontWeights.Normal);
        _note.Opacity = .75;
        _note.Visibility = Visibility.Collapsed;
        _note.Id("IslandNote");
        _inside.Children.Add(_note);
        _inside.Children.Add(_panelTia);
        Canvas.SetLeft(_panelTia, 12);

        _pill = new Notch
        {
            Width = IdleSize.Width,
            Height = IdleSize.Height,
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Top,
            Child = _inside,
            Cursor = Cursors.Hand,
        };
        AutomationProperties.SetAutomationId(_pill, "Island");
        AutomationProperties.SetName(_pill, "Fuse");
        Children.Add(_pill);
        _pill.SizeChanged += (_, _) => Lay();
        // Every move, not only entering: a pointer that comes in over a shoulder, as one sliding along the top of the screen does, is
        // already inside when it reaches the body.
        _pill.MouseEnter += (_, _) => Sense();
        _pill.MouseMove += (_, _) =>
        {
            if (_pill.IsMouseCaptured) DragMoved?.Invoke();
            else Sense();
        };
        _pill.MouseLeave += (_, _) => Sense();
        _watch = new DispatcherTimer { Interval = Closely };
        _watch.Tick += (_, _) => Sense();
        // Pressed and moved, the resting island is dragged; pressed and let go, it is clicked.
        _pill.MouseLeftButtonDown += (_, _) =>
        {
            if (State == IslandState.Idle && _pill.CaptureMouse()) Grabbed?.Invoke();
        };
        _pill.MouseLeftButtonUp += (_, e) => e.Handled = LetGo();
        // Taken away, as by Alt+Tab or a UAC prompt: it stays where it was dragged to.
        _pill.LostMouseCapture += (_, _) => Dropped?.Invoke();
        Seat(_idleTia, IdleTia);
        Draw(IdleSize);

        _tick = new DispatcherTimer();
        _tick.Tick += (_, _) => Tick();
        Tick();
        _tick.Start();
    }

    public IslandState State { get; private set; }
    public bool IsHovered { get; private set; }

    /// <summary>Where the pointer is, in this view's WPF units, or null when Windows will not say.</summary>
    public Func<Point?> Pointer { get; set; } = () => null;

    /// <summary>How far past the peek shape the pointer may stray, in WPF units, and for how long it must stay out, before the peek closes.</summary>
    internal const double LeaveMargin = 8;
    internal static readonly TimeSpan LeaveAfter = TimeSpan.FromMilliseconds(120);
    private readonly DispatcherTimer _watch;

    /// <summary>
    /// How often the pointer is looked for while the peek is open: closely only as it may be leaving. Resting on the shape it will be heard
    /// leaving; the slow look is for a leave that Windows never tells, as when another window comes over the island.
    /// </summary>
    internal static readonly TimeSpan Closely = TimeSpan.FromMilliseconds(30), Resting = TimeSpan.FromSeconds(1);

    /// <summary>How often the pointer is being looked for now; null when it is not.</summary>
    internal TimeSpan? Watching => _watch.IsEnabled ? _watch.Interval : null;

    private void Watch(TimeSpan pace)
    {
        if (_watch.Interval != pace) _watch.Interval = pace;
        _watch.Start();
    }
    private readonly System.Diagnostics.Stopwatch _clockwork = System.Diagnostics.Stopwatch.StartNew();
    private TimeSpan _morphEnds, _outSince = TimeSpan.MinValue;
    public bool MotionEnabled { get; set; } = true;
    private Func<DateTime> _now;

    public Func<DateTime> Now
    {
        get => _now;
        set
        {
            _now = value;
            Tick();
        }
    }

    /// <summary>Whose way of writing the time the clock uses: the one set in Windows, as the taskbar's clock does.</summary>
    internal Func<CultureInfo> ClockCulture { get; set; } = () => CultureInfo.CurrentCulture;

    public IReadOnlyList<Keycap> Keys { get; }
    /// <summary>The size the pill is going to, in WPF units: where it ends up, not where an animation has it now.</summary>
    public Size Shape => _shown;
    public string Clock => _clock.Text;
    public bool ShowsAskLabel => _ask.Visibility == Visibility.Visible;

    /// <summary>The resting pill was pressed, moved while held, and let go: the last says whether that was a drag.</summary>
    public event Action? Grabbed, DragMoved;
    public Func<bool>? Dropped { get; set; }
    /// <summary>Being dragged: it neither peeks nor closes.</summary>
    public bool IsDragged
    {
        get;
        set
        {
            field = value;
            if (!value) return;
            _watch.Stop();
            Hover(false);
        }
    }

    /// <summary>The edge of the screen it grows out of. On another edge it stands there at rest at once, then drops out of it.</summary>
    public ScreenEdge Edge
    {
        get => _pill.Edge;
        set
        {
            if (value == _pill.Edge) return;
            if (_move is not null)
            {
                if (!_switched) _switch?.Invoke();
                End(keepSize: true);
            }
            _pill.Edge = value;
            var side = value.IsSide();
            _pill.HorizontalAlignment = value == ScreenEdge.Right ? HorizontalAlignment.Right : HorizontalAlignment.Left;
            _pill.VerticalAlignment = value == ScreenEdge.Bottom ? VerticalAlignment.Bottom : VerticalAlignment.Top;
            _idleLine.Orientation = _menu.Orientation = side ? Orientation.Vertical : Orientation.Horizontal;
            _idle.Height = side ? double.NaN : IdleSize.Height;
            _menu.Height = side ? double.NaN : MenuHeight;
            foreach (var line in new[] { _ask, _clock })
            {
                line.Margin = side ? new(0, 3, 0, 0) : new(8, 0, 0, 0);
                line.FontSize = side ? 12 : 13;
                line.LineHeight = side ? 14 : double.NaN;
                // "8:09 PM" and "Ask Fuse" stand as two short lines.
                line.TextWrapping = side ? TextWrapping.Wrap : TextWrapping.NoWrap;
                line.MaxWidth = side ? 38 : double.PositiveInfinity;
                line.TextAlignment = side ? TextAlignment.Center : TextAlignment.Left;
            }
            _note.TextWrapping = side ? TextWrapping.Wrap : TextWrapping.NoWrap;
            _note.MaxWidth = side ? 130 : double.PositiveInfinity;
            foreach (var key in Keys)
            {
                key.Margin = side ? new(0, 8, 0, 0) : new(10, 0, 0, 0);
                key.HorizontalAlignment = side ? HorizontalAlignment.Stretch : HorizontalAlignment.Left;
            }
            _shown = State == IslandState.Menu ? MenuShape : IdleFor(value);
            SetRoom(_shown);
            Draw(_shown);
            Lay();
            if (MotionEnabled) Appear();
        }
    }

    /// <summary>Where along the surface the island is held, in WPF units; its middle until said otherwise. Shapes are centred on it as far as the surface goes.</summary>
    public double? Anchor
    {
        get;
        set
        {
            if (value == field) return;
            field = value;
            Draw(new(_pill.Width, _pill.Height));
        }
    }

    /// <summary>What hangs after the shape along a side edge and has to stay on the screen too, as the Ask list does.</summary>
    private double _tail;

    /// <summary>Where along an edge a shape starts: centred on the anchor, moved as little as it takes to keep it and its tail within the surface.</summary>
    internal static double StartAlong(double length, double anchor, double surface, double end, double tail = 0)
    {
        double low = end, high = surface - end - length - tail;
        return high < low ? Math.Max(0, (surface - length - tail) / 2) : Math.Clamp(anchor - length / 2, low, high);
    }

    /// <summary>A shape the pill takes, where it sits in this view.</summary>
    private Rect PlaceOf(Size shape)
    {
        double along = Edge.IsSide() ? Height : Width;
        var start = StartAlong(Edge.Turn(shape).Width, Anchor ?? along / 2, along, EdgeEnd, State == IslandState.Panel ? _tail : 0);
        return Edge switch
        {
            ScreenEdge.Bottom => new(new Point(start, Height - shape.Height), shape),
            ScreenEdge.Left => new(new Point(0, start), shape),
            ScreenEdge.Right => new(new Point(Width - shape.Width, start), shape),
            _ => new(new Point(start, Top), shape),
        };
    }

    /// <summary>The black shape at this size, at its place along the edge.</summary>
    private void Draw(Size shape)
    {
        (_pill.Width, _pill.Height) = (shape.Width, shape.Height);
        var at = PlaceOf(shape);
        _pill.Margin = Edge.IsSide() ? new(0, at.Y, 0, 0) : new(at.X, 0, 0, 0);
    }

    /// <summary>A keycap was pressed, by click or its key.</summary>
    public event Action<MenuChoice>? Chosen;
    /// <summary>The resting pill was clicked.</summary>
    public event Action? Clicked;

    /// <summary>Where Tia's feet are, from the surface's top left corner, in WPF units: where a cord out of her starts.</summary>
    public Point TiaFeet
    {
        get
        {
            var slot = Slot;
            UpdateLayout();
            return slot.IsVisible || slot.ActualWidth > 0 ? slot.TranslatePoint(new(slot.Width / 2, slot.Height * .92), this) : PlaceOf(IdleFor(Edge)) is var rest ? new(rest.X + rest.Width / 2, rest.Bottom) : default;
        }
    }

    private Canvas Slot => State switch { IslandState.Menu => _menuTia, IslandState.Panel => _panelTia, _ => _idleTia };
    private double SlotSize => State switch { IslandState.Menu => MenuTia, IslandState.Panel => PanelTia, _ => IdleTia };

    /// <summary>The surface must be this large, in WPF units, for the shape it is going to and its overshoot.</summary>
    public Size Surface { get; private set; } = new(SurfaceWidth, SurfaceHeight);
    /// <summary>The shape needs a larger or smaller surface.</summary>
    public event Action? RoomChanged;

    /// <summary>Takes the shape of the panel lying over it. A panel that grows or shrinks calls this again.</summary>
    /// <param name="moment">A new panel and what it is, for its sound; null when the same panel only changes size, which is silent.</param>
    /// <param name="tail">How much hangs below the shape on a side edge, drawn by the panel itself.</param>
    public void Hold(Size shape, UiMoment? moment = null, double tail = 0)
    {
        var tailed = tail != _tail;
        _tail = tail;
        if (State == IslandState.Panel && shape == _shown)
        {
            if (tailed) Draw(new(_pill.Width, _pill.Height));
            return;
        }
        var opening = State != IslandState.Panel;
        var leaving = Showing;
        if (opening)
        {
            State = IslandState.Panel;
            IsHovered = false;
        }
        // One line high, she sits in its middle; on a taller one she stays at the top beside its first line.
        void Settle() => Canvas.SetTop(_panelTia, shape.Height <= 60 ? (shape.Height - PanelTia) / 2 : PanelTiaTop);
        // A panel growing or shrinking keeps Tia where she is; only a new one hides her while the shape moves.
        Morph(shape, moment ?? (opening ? UiMoment.PanelOpened : UiMoment.PanelResized), opening ? leaving : null, opening ? _panelTia : null, () =>
        {
            if (opening)
            {
                _ask.Visibility = Visibility.Collapsed;
                _idle.Visibility = _menu.Visibility = Visibility.Collapsed;
                Seat(_panelTia, PanelTia);
                _panelTia.Visibility = Visibility.Visible;
            }
            Settle();
        });
    }

    /// <param name="quiet">The move makes no sound of its own, as when held keys open the menu: that has its own sound.</param>
    public void Show(IslandState state, bool quiet = false)
    {
        if (state == State || state == IslandState.Panel) return;
        var leaving = Showing;
        State = state;
        IsHovered = false;
        var size = state == IslandState.Menu ? MenuShape : IdleFor(Edge);
        var arriving = state == IslandState.Menu ? (UIElement)_menu : _idle;
        Morph(size, quiet ? null : state == IslandState.Menu ? UiMoment.MenuOpened : UiMoment.IslandClosed, leaving, arriving, () =>
        {
            _ask.Visibility = Visibility.Collapsed;
            _panelTia.Visibility = Visibility.Collapsed;
            _idle.Visibility = state == IslandState.Idle ? Visibility.Visible : Visibility.Collapsed;
            _menu.Visibility = state == IslandState.Menu ? Visibility.Visible : Visibility.Collapsed;
            Seat(Slot, SlotSize);
            Lay();
        });
    }

    /// <returns>Whether letting go meant something: the end of a drag, or a click.</returns>
    private bool LetGo()
    {
        var dropped = Dropped?.Invoke() == true;
        _pill.ReleaseMouseCapture();
        return dropped || Click();
    }

    // Tests have no mouse to press.
    internal void PressForTest() => Grabbed?.Invoke();
    internal void MoveForTest() => DragMoved?.Invoke();
    internal void LetGoForTest() => LetGo();

    /// <returns>Whether the click meant something: only the resting pill answers one.</returns>
    internal bool Click()
    {
        if (State != IslandState.Idle) return false;
        Clicked?.Invoke();
        return true;
    }

    /// <summary>
    /// The pill grows and shrinks under the pointer, so its own enter and leave cannot decide the peek: it opens only over the resting pill,
    /// closes only once the pointer has been clear of the peek shape for a moment, and nothing is decided while the shape is still moving.
    /// </summary>
    internal void Sense()
    {
        if (State != IslandState.Idle || IsDragged)
        {
            _watch.Stop();
            return;
        }
        var now = _clockwork.Elapsed;
        if (now < _morphEnds)
        {
            Watch(Closely);
            return;
        }
        var at = Pointer();
        if (!IsHovered)
        {
            _outSince = TimeSpan.MinValue;
            if (at is { } p && Over(PlaceOf(IdleFor(Edge)), p, Edge))
            {
                Hover(true);
                Watch(Closely);
            }
            else _watch.Stop();
            return;
        }
        var peek = PlaceOf(HoverFor(Edge));
        if (at is { } inside && Rect.Inflate(peek, LeaveMargin, LeaveMargin).Contains(inside))
        {
            _outSince = TimeSpan.MinValue;
            Watch(Over(peek, inside, Edge) ? Resting : Closely);
            return;
        }
        Watch(Closely);
        if (_outSince == TimeSpan.MinValue) _outSince = now;
        if (now - _outSince < LeaveAfter) return;
        _outSince = TimeSpan.MinValue;
        Hover(false);
    }

    /// <summary>
    /// The pointer is over this shape as it is drawn, shoulders included. Nothing is past the screen's last row, so a pointer pushed
    /// against the edge counts as on it.
    /// </summary>
    internal static bool Over(Rect place, Point p, ScreenEdge edge)
    {
        var turned = edge.Turn(place.Size);
        var back = edge.From(place.Width, place.Height);
        back.Invert();
        var local = back.Transform(new Point(p.X - place.X, p.Y - place.Y));
        // Along the edge's own row the shape runs from the tip of one shoulder to the other.
        if (local.Y < 1) return local.X >= -Notch.ShoulderFor(turned.Height) && local.X <= turned.Width + Notch.ShoulderFor(turned.Height);
        return Notch.Outline(turned.Width, turned.Height).FillContains(local);
    }

    /// <summary>The same for a shape in the middle of the top edge.</summary>
    internal static bool Over(Size shape, Point p) => Over(new Rect(new Point((SurfaceWidth - shape.Width) / 2, Top), shape), p, ScreenEdge.Top);

    internal void Hover(bool on)
    {
        if (State != IslandState.Idle || on == IsHovered || on && IsDragged) return;
        IsHovered = on;
        Morph(on ? HoverFor(Edge) : IdleFor(Edge), on ? UiMoment.IslandHovered : UiMoment.IslandLeft, _idle, _idle, () =>
        {
            _ask.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
            Lay();
        });
    }

    /// <summary>Shows the time now, and again as the minute turns.</summary>
    internal void Tick()
    {
        var now = Now();
        _clock.Text = now.ToString("t", ClockCulture());
        // A little into the next minute, so a timer that fires early does not show the old one for a minute more.
        _tick.Interval = TimeSpan.FromTicks(TimeSpan.TicksPerMinute - now.Ticks % TimeSpan.TicksPerMinute) + TimeSpan.FromMilliseconds(30);
        Lay();
    }

    internal TimeSpan NextTick => _tick.Interval;

    /// <summary>
    /// Every state's content keeps its own width and stays centred on the screen, so nothing reflows or slides while the shape changes;
    /// the pill's edge simply uncovers it.
    /// </summary>
    private void Lay()
    {
        var (width, height) = (_pill.ActualWidth, _pill.ActualHeight);
        foreach (var content in new FrameworkElement[] { _idle, _menu, _note })
        {
            content.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            Canvas.SetLeft(content, (width - content.DesiredSize.Width) / 2);
            Canvas.SetTop(content, (height - content.DesiredSize.Height) / 2);
        }
        // With a note the keycaps keep their row at the top and the line sits under them.
        if (_note.Visibility != Visibility.Visible) return;
        var side = Edge.IsSide();
        Canvas.SetTop(_menu, side ? MenuEnd : (MenuHeight - _menu.DesiredSize.Height) / 2);
        Canvas.SetTop(_note, side ? MenuEnd + _menu.DesiredSize.Height + 6 : MenuHeight - 6);
    }

    /// <summary>Tia, sized for the slot she sits in. She is one view, so she moves between slots.</summary>
    private void Seat(Canvas slot, double size)
    {
        if (_tia.Parent is Panel old && old != slot) old.Children.Remove(_tia);
        if (_tia.Parent is null) slot.Children.Add(_tia);
        var scale = size / TiaView.BodyWidth;
        _tia.RenderTransform = new ScaleTransform(scale, scale);
        Canvas.SetLeft(_tia, -TiaView.Room.Left * scale);
        Canvas.SetTop(_tia, -TiaView.Room.Top * scale);
        _tia.IsHitTestVisible = false;
    }

    /// <summary>The content shown now, which leaves first when the shape changes.</summary>
    private UIElement? Showing => State switch { IslandState.Menu => _menu, IslandState.Panel => _panelTia, _ => _idle };

    private IslandMove? _move;
    private UIElement? _leaving, _arriving;
    private Action? _switch;
    private UiMoment? _moment;
    private bool _switched, _struck, _landed;
    /// <summary>How much the leaving and the arriving content showed as the move began: less than all, and more than nothing, when it cut another short.</summary>
    private double _left = 1, _came;
    private readonly System.Diagnostics.Stopwatch _moveClock = new();

    /// <summary>The black shape's size as it is drawn now, in WPF units.</summary>
    internal Size Drawn => new(_pill.Width, _pill.Height);

    /// <summary>What the island shows now: its resting line, the menu, or Tia beside a panel.</summary>
    internal UIElement? Content => Showing;

    /// <summary>The move under way, if the shape is moving: for what lies over the island, which comes in when its content may.</summary>
    internal IslandMove? Move => _move;

    /// <summary>How long until new content may come in: zero when nothing is moving.</summary>
    public TimeSpan ContentDelay => _move is { } move ? move.In - _moveClock.Elapsed is var left && left > TimeSpan.Zero ? left : TimeSpan.Zero : TimeSpan.Zero;

    /// <summary>
    /// Changes shape: the old content blurs out, the shape moves, then the new content blurs in. <paramref name="swap"/> runs once the old
    /// content is gone, to put the new in its place. The same content may leave and come back, as the resting line does when it widens.
    /// </summary>
    private void Morph(Size to, UiMoment? moment, UIElement? leaving, UIElement? arriving, Action? swap, bool appear = false)
    {
        double left = leaving?.Opacity ?? 0, came = 0;
        // A move under way finishes its swap first. What it was bringing in shows as much as it did, never more: cut short before it
        // came, it must not flash.
        if (_move is not null)
        {
            var seen = _switched ? _arriving?.Opacity ?? 0 : 0;
            if (!_switched) _switch?.Invoke();
            // Only the shape changes, as for a line under the menu: what was coming still comes. Otherwise it is what leaves now.
            if (leaving is null && arriving is null) (arriving, came) = (_arriving, seen);
            else if (_arriving is not null) (leaving, left) = (_arriving, seen);
            End(keepSize: true);
        }
        var from = new Size(_pill.Width, _pill.Height);
        _shown = to;
        // The move is the same on every edge, told along it and away from it.
        var move = new IslandMove(Edge.Turn(from), Edge.Turn(to), HasOld: leaving is not null && leaving.Visibility == Visibility.Visible && left > 0, Appear: appear);
        Resize(new(Math.Max(from.Width, to.Width), Math.Max(from.Height, to.Height)), to, MotionEnabled ? move.End : TimeSpan.Zero);
        if (!MotionEnabled)
        {
            swap?.Invoke();
            foreach (var content in new[] { leaving, arriving })
                if (content is not null)
                {
                    content.Opacity = 1;
                    content.Effect = null;
                }
            Draw(to);
            if (moment is { } now) Moved?.Invoke(now);
            Lay();
            return;
        }
        (_move, _leaving, _arriving, _switch, _moment) = (move, leaving, arriving, swap, moment);
        (_switched, _struck, _landed, _left, _came) = (false, false, came > 0, left, came);
        if (arriving is not null && arriving != leaving) arriving.Opacity = came;
        _morphEnds = _clockwork.Elapsed + move.End;
        _moveClock.Restart();
        if (Driven) CompositionTarget.Rendering += OnMoveFrame;
        Pose(TimeSpan.Zero);
    }

    /// <summary>Frames are stepped by the screen's refresh; tests and pictures pose them by hand.</summary>
    internal bool Driven { get; set; } = true;

    private void OnMoveFrame(object? sender, EventArgs e) => Pose(_moveClock.Elapsed);

    /// <summary>Puts everything where the move has it at this moment.</summary>
    internal void Pose(TimeSpan t)
    {
        if (_move is not { } move) return;
        Draw(Edge.Turn(move.ShapeAt(t)));
        if (!_struck && t >= move.Strike)
        {
            _struck = true;
            if (_moment is { } moment) Moved?.Invoke(moment);
        }
        if (!_switched)
        {
            var (opacity, blur) = move.OldAt(t);
            if (_leaving is not null) Look(_leaving, opacity * _left, blur);
            if (t < move.Out) return;
            _switched = true;
            if (_leaving is not null && _leaving != _arriving) _leaving.Visibility = Visibility.Collapsed;
            _switch?.Invoke();
        }
        if (_arriving is not null)
        {
            var (opacity, blur) = move.NewAt(t);
            Look(_arriving, _came + (1 - _came) * opacity, (1 - _came) * blur);
            if (!_landed && t >= move.In)
            {
                _landed = true;
                Hop();
            }
        }
        if (t >= move.End) End(keepSize: false);
    }

    private static void Look(UIElement content, double opacity, double blur)
    {
        content.Opacity = opacity;
        content.Effect = blur < .3 ? null : new System.Windows.Media.Effects.BlurEffect { Radius = blur, RenderingBias = System.Windows.Media.Effects.RenderingBias.Performance };
    }

    private void End(bool keepSize)
    {
        if (_move is not { } move) return;
        CompositionTarget.Rendering -= OnMoveFrame;
        if (!keepSize) Draw(Edge.Turn(move.To));
        if (_arriving is not null && !keepSize) Look(_arriving, 1, 0);
        if (!_struck && _moment is { } moment) Moved?.Invoke(moment);
        _move = null;
        (_leaving, _arriving, _switch, _moment) = (null, null, null, null);
        Lay();
    }

    /// <summary>Drops out of the edge from nothing: as Fuse starts, and when the island comes back after hiding.</summary>
    public void Appear()
    {
        var to = _shown;
        var arriving = Showing;
        Draw(Edge.Turn(new(Edge.Turn(to).Width * .55, 0)));
        if (arriving is not null) arriving.Opacity = 0;
        Morph(to, null, null, arriving, null, appear: true);
    }

    private DispatcherTimer? _settle;

    /// <summary>Hears each move of the island, as it hits: after the wind-up, at the start of the strong move. At once when nothing moves.</summary>
    public Action<UiMoment>? Moved { get; set; }

    /// <summary>The time from the start of a move to its strong part.</summary>
    internal static TimeSpan WindUp(Size from, Size to) => new IslandMove(from, to).Strike;

    /// <summary>Large enough for the move at once, then just large enough for where it ended.</summary>
    private void Resize(Size during, Size after, TimeSpan time)
    {
        _settle?.Stop();
        SetRoom(time == TimeSpan.Zero ? after : during);
        if (time == TimeSpan.Zero) return;
        _settle = new DispatcherTimer { Interval = time };
        _settle.Tick += (_, _) =>
        {
            _settle.Stop();
            SetRoom(after);
        };
        _settle.Start();
    }

    /// <summary>The surface for this shape: room past it for the overshoot, and along a side edge for its shoulders too.</summary>
    private void SetRoom(Size shape)
    {
        var room = Edge.IsSide()
            ? new Size(Math.Max(SurfaceHeight, shape.Width * 1.06 + 14), Math.Max(SideSurface, shape.Height * 1.06 + 2 * (EdgeEnd + _tail)))
            : new Size(SurfaceWidth, Math.Max(SurfaceHeight, Top + shape.Height * 1.06 + 14));
        if (Math.Abs(room.Width - Surface.Width) < .5 && Math.Abs(room.Height - Surface.Height) < .5) return;
        Surface = room;
        (Width, Height) = (room.Width, room.Height);
        Draw(new(_pill.Width, _pill.Height));
        RoomChanged?.Invoke();
    }

    /// <summary>Tia squashes, hops and lands with the new shape.</summary>
    private void Hop()
    {
        var slot = Slot;
        if (!MotionEnabled)
        {
            slot.RenderTransform = Transform.Identity;
            return;
        }
        var (scaleX, lift) = (new ScaleTransform(), new TranslateTransform());
        var size = slot.Width;
        (scaleX.CenterX, scaleX.CenterY) = (size / 2, size);
        slot.RenderTransform = new TransformGroup { Children = { scaleX, lift } };
        var duration = TimeSpan.FromMilliseconds(560);
        DoubleAnimationUsingKeyFrames Frames(params (double Value, double At, KeySpline? Ease)[] frames)
        {
            var animation = new DoubleAnimationUsingKeyFrames { Duration = duration };
            foreach (var (value, at, ease) in frames)
                animation.KeyFrames.Add(ease is null ? new LinearDoubleKeyFrame(value, KeyTime.FromPercent(at)) : new SplineDoubleKeyFrame(value, KeyTime.FromPercent(at), ease));
            return animation;
        }
        scaleX.BeginAnimation(ScaleTransform.ScaleXProperty, Frames((1, 0, null), (1.1, .22, In), (.93, .55, Hit), (1.04, .8, Rest), (1, 1, null)));
        scaleX.BeginAnimation(ScaleTransform.ScaleYProperty, Frames((1, 0, null), (.84, .22, In), (1.1, .55, Hit), (.96, .8, Rest), (1, 1, null)));
        lift.BeginAnimation(TranslateTransform.YProperty, Frames((0, 0, null), (2, .22, In), (-6, .55, Hit), (0, .8, Rest), (0, 1, null)));
    }

    private static TextBlock Line(string text, double size, FontWeight weight) => new()
    {
        Text = text,
        FontSize = size,
        FontWeight = weight,
        Foreground = Ink.Paper,
        VerticalAlignment = VerticalAlignment.Center,
        FontFamily = Ink.Body,
    };

    /// <summary>The language changed.</summary>
    public void Relabel()
    {
        _ask.Text = Words.Get(Offer);
        foreach (var (key, word) in Keys.Zip(new[] { "IslandAdjustKey", "IslandAskKey", "IslandTermsKey" }))
        {
            key.Word = Words.Get(word);
            AutomationProperties.SetName(key, key.Word);
        }
    }

    public void Stop()
    {
        _tick.Stop();
        _watch.Stop();
        _settle?.Stop();
        CompositionTarget.Rendering -= OnMoveFrame;
    }
}

/// <summary>A key on the island's menu: its word and the key that does the same, on a raised dark cap that turns orange under the pointer.</summary>
internal sealed class Keycap : Button
{
    private readonly string _key;
    private string _word;
    private bool _isSelected, _showsKey;

    public Keycap(string word, string key, Action press)
    {
        (_word, _key) = (word, key);
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        Focusable = false;
        AutomationProperties.SetName(this, word);
        Click += (_, _) => press();
        MouseEnter += (_, _) => InvalidateVisual();
        MouseLeave += (_, _) => InvalidateVisual();
        PreviewMouseLeftButtonDown += (_, _) => InvalidateVisual();
        PreviewMouseLeftButtonUp += (_, _) => InvalidateVisual();
    }

    public string Word
    {
        get => _word;
        set
        {
            _word = value;
            InvalidateMeasure();
            InvalidateVisual();
        }
    }
    public string Key => _key;

    /// <summary>Draws the key beside the word. The cap is as wide without it, so nothing moves when it comes.</summary>
    public bool ShowsKey
    {
        get => _showsKey;
        set
        {
            if (value == _showsKey) return;
            _showsKey = value;
            AutomationProperties.SetAcceleratorKey(this, value ? _key : "");
            InvalidateVisual();
        }
    }

    public bool IsSelected
    {
        get => _isSelected;
        set
        {
            _isSelected = value;
            InvalidateVisual();
        }
    }

    private FormattedText Text(string text, double size, FontWeight weight, Brush ink, FontFamily family) =>
        new(text, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, new Typeface(family, FontStyles.Normal, weight, FontStretches.Normal), size, ink, VisualTreeHelper.GetDpi(this).PixelsPerDip);

    protected override Size MeasureOverride(Size constraint)
    {
        var (word, key) = (Text(_word, 13.5, FontWeights.Bold, Ink.Paper, Ink.Body), Text(_key, 10, FontWeights.Bold, Ink.Paper, new FontFamily("Consolas")));
        return new(14 + word.WidthIncludingTrailingWhitespace + 8 + key.Width + 14, 41);
    }

    protected override void OnRender(DrawingContext dc)
    {
        var lit = _isSelected || IsMouseOver;
        var pressed = IsPressed;
        var face = new Rect(0, pressed ? 3 : 0, ActualWidth, 38);
        if (!pressed) dc.DrawRoundedRectangle(Ink.Solid(Color.FromRgb(0x11, 0x11, 0x11)), null, face with { Y = 3 }, 9, 9);
        dc.DrawRoundedRectangle(lit ? Ink.Orange : Ink.Solid(Color.FromRgb(0x3A, 0x38, 0x34)), null, face, 9, 9);
        var ink = lit ? Ink.Iron : Ink.Paper;
        var word = Text(_word, 13.5, FontWeights.Bold, ink, Ink.Body);
        var key = Text(_key, 10, FontWeights.Bold, ink, new FontFamily("Consolas"));
        dc.DrawText(word, new Point(_showsKey ? 14 : (ActualWidth - word.WidthIncludingTrailingWhitespace) / 2, face.Y + (38 - word.Height) / 2));
        if (!_showsKey) return;
        dc.PushOpacity(.6);
        dc.DrawText(key, new Point(14 + word.WidthIncludingTrailingWhitespace + 8, face.Y + (38 - key.Height) / 2 + 1));
        dc.Pop();
    }
}

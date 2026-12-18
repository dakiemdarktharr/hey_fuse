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
/// Fuse's home: a cast-iron pill centred at the top of the screen. It changes shape for what it shows, always in three phases:
/// a small wind-up the other way, the strong move past the mark, and a relaxed settle on it.
/// </summary>
internal sealed class IslandView : Grid
{
    /// <summary>WPF units. The surface is wide and tall enough for the largest shape and its overshoot.</summary>
    public const double Top = 10, SurfaceWidth = 560, SurfaceHeight = 96;
    public static readonly Size IdleSize = new(150, 36), HoverSize = new(236, 36), MenuSize = new(520, 64);
    private const double IdleTia = 26, MenuTia = 40, PanelTia = 30;
    /// <summary>Room on a panel's left for Tia, and how far down she sits on a tall one, in WPF units.</summary>
    public const double TiaRoom = 50, PanelTiaTop = 8;
    /// <summary>The rounding of a panel's shape: a pill while it is one line high, a rounded card past that.</summary>
    public static double Radius(Size shape) => Math.Min(shape.Height / 2, 30);

    // The prototype's three easings: wind-up, hit, rest (CSS cubic-bezier control points).
    // Frozen, so any thread may read them.
    internal static readonly KeySpline In = Frozen(new(.5, 0, .8, .35)), Hit = Frozen(new(.12, .9, .22, 1)), Rest = Frozen(new(.4, 0, .3, 1));

    private static KeySpline Frozen(KeySpline spline)
    {
        spline.Freeze();
        return spline;
    }

    private readonly Border _pill;
    private readonly Canvas _inside = new() { ClipToBounds = false };
    private readonly Grid _idle;
    private readonly StackPanel _menu;
    /// <summary>One line under the keycaps, such as a key another app has taken.</summary>
    private readonly TextBlock _note;
    private const double NoteRoom = 22;

    private Size MenuShape => _note.Visibility == Visibility.Visible ? new(MenuSize.Width, MenuSize.Height + NoteRoom) : MenuSize;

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
            Morph(MenuShape);
            Lay();
        }
    }
    private readonly Canvas _idleTia = new() { Width = IdleTia, Height = IdleTia }, _menuTia = new() { Width = MenuTia, Height = MenuTia }, _panelTia = new() { Width = PanelTia, Height = PanelTia };
    private readonly TextBlock _ask, _clock;
    private readonly DispatcherTimer _tick;
    private readonly TiaView _tia;
    private Size _shown = IdleSize;

    public IslandView(TiaView tia, Func<DateTime>? now = null)
    {
        _tia = tia;
        _now = now ?? (() => DateTime.Now);
        Width = SurfaceWidth;
        Height = SurfaceHeight;
        _ask = Line(Words.Get("IslandAsk"), 13, FontWeights.Bold);
        _ask.Margin = new(10, 0, 0, 0);
        _ask.Visibility = Visibility.Collapsed;
        _clock = Line("", 13, FontWeights.SemiBold);
        _clock.Margin = new(10, 0, 0, 0);
        _clock.Typography.NumeralAlignment = FontNumeralAlignment.Tabular;
        AutomationProperties.SetAutomationId(_clock, "IslandClock");
        _idle = new Grid { Height = IdleSize.Height };
        var group = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Children = { _idleTia, _ask, _clock } };
        _idle.Children.Add(group);

        Keys =
        [
            new Keycap(Words.Get("IslandAskKey"), "1", () => Chosen?.Invoke(MenuChoice.Ask)).Id("IslandAsk"),
            new Keycap(Words.Get("IslandReviewKey"), "2", () => Chosen?.Invoke(MenuChoice.Review)).Id("IslandReview"),
            new Keycap(Words.Get("IslandCircleKey"), "C", () => Chosen?.Invoke(MenuChoice.Region)).Id("IslandCircle"),
        ];
        Keys[0].IsSelected = true;
        _menu = new StackPanel { Orientation = Orientation.Horizontal, Height = MenuSize.Height, Visibility = Visibility.Collapsed };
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

        _pill = new Border
        {
            Background = Ink.Iron,
            BorderBrush = Ink.Rim,
            BorderThickness = new(1),
            CornerRadius = new(IdleSize.Height / 2),
            Width = IdleSize.Width,
            Height = IdleSize.Height,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new(0, Top, 0, 0),
            ClipToBounds = true,
            Child = _inside,
            Cursor = Cursors.Hand,
        };
        AutomationProperties.SetAutomationId(_pill, "Island");
        AutomationProperties.SetName(_pill, "Fuse");
        Children.Add(_pill);
        _pill.SizeChanged += (_, _) => Lay();
        _pill.MouseEnter += (_, _) => Sense();
        _pill.MouseLeave += (_, _) => Sense();
        _watch = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(30) };
        _watch.Tick += (_, _) => Sense();
        _pill.MouseLeftButtonUp += (_, e) => e.Handled = Click();
        Seat(_idleTia, IdleTia);

        _tick = new DispatcherTimer { Interval = TimeSpan.FromSeconds(15) };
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
    public IReadOnlyList<Keycap> Keys { get; }
    /// <summary>The size the pill is going to, in WPF units: where it ends up, not where an animation has it now.</summary>
    public Size Shape => _shown;
    public string Clock => _clock.Text;
    public bool ShowsAskLabel => _ask.Visibility == Visibility.Visible;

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
            return slot.IsVisible || slot.ActualWidth > 0 ? slot.TranslatePoint(new(slot.Width / 2, slot.Height * .92), this) : new(SurfaceWidth / 2, Top + IdleSize.Height);
        }
    }

    private Canvas Slot => State switch { IslandState.Menu => _menuTia, IslandState.Panel => _panelTia, _ => _idleTia };
    private double SlotSize => State switch { IslandState.Menu => MenuTia, IslandState.Panel => PanelTia, _ => IdleTia };

    /// <summary>The surface must be this tall, in WPF units, for the shape it is going to and its overshoot.</summary>
    public double Room { get; private set; } = SurfaceHeight;
    /// <summary>The shape needs a taller or shorter surface.</summary>
    public event Action? RoomChanged;

    /// <summary>Takes the shape of the panel lying over it. A panel that grows or shrinks calls this again.</summary>
    /// <param name="moment">A new panel and what it is, for its sound; null when the same panel only changes size, which is silent.</param>
    public void Hold(Size shape, UiMoment? moment = null)
    {
        if (State == IslandState.Panel && shape == _shown) return;
        var opening = State != IslandState.Panel;
        Strike(moment ?? (opening ? UiMoment.PanelOpened : UiMoment.PanelResized), shape);
        if (opening)
        {
            State = IslandState.Panel;
            IsHovered = false;
            _ask.Visibility = Visibility.Collapsed;
            _idle.Visibility = _menu.Visibility = Visibility.Collapsed;
            Seat(_panelTia, PanelTia);
        }
        // One line high, she sits in its middle; on a taller one she stays at the top beside its first line.
        Canvas.SetTop(_panelTia, shape.Height <= 60 ? (shape.Height - PanelTia) / 2 : PanelTiaTop);
        Morph(shape);
        if (opening) Hop();
    }

    /// <param name="quiet">The move makes no sound of its own, as when held keys open the menu: that has its own sound.</param>
    public void Show(IslandState state, bool quiet = false)
    {
        if (state == State || state == IslandState.Panel) return;
        if (!quiet) Strike(state == IslandState.Menu ? UiMoment.MenuOpened : UiMoment.IslandClosed, state == IslandState.Menu ? MenuShape : IdleSize);
        State = state;
        IsHovered = false;
        _ask.Visibility = Visibility.Collapsed;
        _idle.Visibility = state == IslandState.Idle ? Visibility.Visible : Visibility.Collapsed;
        _menu.Visibility = state == IslandState.Menu ? Visibility.Visible : Visibility.Collapsed;
        Seat(Slot, SlotSize);
        var size = state == IslandState.Menu ? MenuShape : IdleSize;
        Morph(size);
        Reveal(state == IslandState.Menu ? _menu : _idle);
        Hop();
        Lay();
    }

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
        if (State != IslandState.Idle)
        {
            _watch.Stop();
            return;
        }
        if (!_watch.IsEnabled) _watch.Start();
        var now = _clockwork.Elapsed;
        if (now < _morphEnds) return;
        var at = Pointer();
        if (!IsHovered)
        {
            _outSince = TimeSpan.MinValue;
            if (at is { } p && Centred(IdleSize, 0).Contains(p)) Hover(true);
            else _watch.Stop();
            return;
        }
        if (at is { } inside && Centred(HoverSize, LeaveMargin).Contains(inside))
        {
            _outSince = TimeSpan.MinValue;
            return;
        }
        if (_outSince == TimeSpan.MinValue) _outSince = now;
        if (now - _outSince < LeaveAfter) return;
        _outSince = TimeSpan.MinValue;
        Hover(false);
    }

    /// <summary>A shape the pill takes, where it sits in this view, grown by a margin on every side.</summary>
    private static Rect Centred(Size shape, double margin) =>
        new((SurfaceWidth - shape.Width) / 2 - margin, Top - margin, shape.Width + 2 * margin, shape.Height + 2 * margin);

    internal void Hover(bool on)
    {
        if (State != IslandState.Idle || on == IsHovered) return;
        IsHovered = on;
        Strike(on ? UiMoment.IslandHovered : UiMoment.IslandLeft, on ? HoverSize : IdleSize);
        _ask.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        Morph(on ? HoverSize : IdleSize);
        Lay();
    }

    private void Tick() => _clock.Text = Now().ToString("HH:mm", CultureInfo.InvariantCulture);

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
        Canvas.SetTop(_menu, (MenuSize.Height - _menu.DesiredSize.Height) / 2);
        Canvas.SetTop(_note, MenuSize.Height - 6);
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

    /// <summary>Wind-up the other way, the strong move past the mark, a relaxed settle. 480 to 720 ms, longer for a longer way.</summary>
    private void Morph(Size to)
    {
        var from = _shown;
        _shown = to;
        _pill.CornerRadius = new(Radius(to));
        Resize(Math.Max(from.Height, to.Height) * 1.06, to.Height, MotionEnabled ? MorphTime(from, to) : TimeSpan.Zero);
        if (!MotionEnabled)
        {
            _pill.BeginAnimation(WidthProperty, null);
            _pill.BeginAnimation(HeightProperty, null);
            (_pill.Width, _pill.Height) = (to.Width, to.Height);
            return;
        }
        var (now, nowHeight) = (_pill.ActualWidth > 0 ? _pill.ActualWidth : from.Width, _pill.ActualHeight > 0 ? _pill.ActualHeight : from.Height);
        var grows = to.Width * to.Height >= from.Width * from.Height;
        var duration = MorphTime(from, to);
        _morphEnds = _clockwork.Elapsed + duration;
        _pill.BeginAnimation(WidthProperty, Phases(now, now * (grows ? .94 : 1.035), to.Width * (grows ? 1.035 : .97), to.Width, duration));
        _pill.BeginAnimation(HeightProperty, Phases(nowHeight, nowHeight * (grows ? .9 : 1.06), to.Height * (grows ? 1.05 : .95), to.Height, duration));
    }

    private DispatcherTimer? _settle, _strike;

    /// <summary>Hears each move of the island, as it hits: after the wind-up, at the start of the strong move. At once when nothing moves.</summary>
    public Action<UiMoment>? Moved { get; set; }

    /// <summary>The time from the start of a move to its strong part.</summary>
    internal static TimeSpan WindUp(Size from, Size to) => MorphTime(from, to) * .2;

    private void Strike(UiMoment moment, Size to)
    {
        _strike?.Stop();
        if (Moved is not { } moved) return;
        if (!MotionEnabled)
        {
            moved(moment);
            return;
        }
        _strike = new DispatcherTimer { Interval = WindUp(_shown, to) };
        _strike.Tick += (_, _) =>
        {
            _strike.Stop();
            moved(moment);
        };
        _strike.Start();
    }

    /// <summary>Tall enough for the move at once, then just tall enough for where it ended.</summary>
    private void Resize(double during, double after, TimeSpan time)
    {
        _settle?.Stop();
        SetRoom(Math.Max(SurfaceHeight, Top + during + 14));
        if (time == TimeSpan.Zero)
        {
            SetRoom(Math.Max(SurfaceHeight, Top + after * 1.06 + 14));
            return;
        }
        _settle = new DispatcherTimer { Interval = time };
        _settle.Tick += (_, _) =>
        {
            _settle.Stop();
            SetRoom(Math.Max(SurfaceHeight, Top + after * 1.06 + 14));
        };
        _settle.Start();
    }

    private void SetRoom(double room)
    {
        if (Math.Abs(room - Room) < .5) return;
        Room = Height = room;
        RoomChanged?.Invoke();
    }

    internal static TimeSpan MorphTime(Size from, Size to) =>
        TimeSpan.FromMilliseconds(Math.Min(720, 480 + Math.Abs(to.Width - from.Width) * .25 + Math.Abs(to.Height - from.Height) * .35));

    /// <summary>The three phases as key frames: wind-up to 20 %, the hit to 62 %, the settle to the end.</summary>
    internal static DoubleAnimationUsingKeyFrames Phases(double from, double windUp, double past, double to, TimeSpan duration) => new()
    {
        Duration = duration,
        FillBehavior = FillBehavior.HoldEnd,
        KeyFrames =
        {
            new DiscreteDoubleKeyFrame(from, KeyTime.FromPercent(0)),
            new SplineDoubleKeyFrame(windUp, KeyTime.FromPercent(.2), In),
            new SplineDoubleKeyFrame(past, KeyTime.FromPercent(.62), Hit),
            new SplineDoubleKeyFrame(to, KeyTime.FromPercent(1), Rest),
        },
    };

    /// <summary>New content waits out the wind-up, then comes in as the shape lands.</summary>
    private void Reveal(UIElement content)
    {
        if (!MotionEnabled)
        {
            content.BeginAnimation(OpacityProperty, null);
            content.Opacity = 1;
            return;
        }
        var duration = TimeSpan.FromMilliseconds(Math.Max(380, MorphTime(IdleSize, MenuSize).TotalMilliseconds));
        content.BeginAnimation(OpacityProperty, new DoubleAnimationUsingKeyFrames
        {
            Duration = duration,
            KeyFrames = { new DiscreteDoubleKeyFrame(0, KeyTime.FromPercent(0)), new LinearDoubleKeyFrame(0, KeyTime.FromPercent(.28)), new SplineDoubleKeyFrame(1, KeyTime.FromPercent(.75), Hit) },
        });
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
        _ask.Text = Words.Get("IslandAsk");
        foreach (var (key, word) in Keys.Zip(new[] { "IslandAskKey", "IslandReviewKey", "IslandCircleKey" }))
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
        _strike?.Stop();
    }
}

/// <summary>A key on the island's menu: its word and the key that does the same, on a raised dark cap that turns orange under the pointer.</summary>
internal sealed class Keycap : Button
{
    private readonly string _key;
    private string _word;
    private bool _isSelected;

    public Keycap(string word, string key, Action press)
    {
        (_word, _key) = (word, key);
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        Focusable = false;
        AutomationProperties.SetName(this, word);
        AutomationProperties.SetAcceleratorKey(this, key);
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
        dc.DrawText(word, new Point(14, face.Y + (38 - word.Height) / 2));
        dc.PushOpacity(.6);
        dc.DrawText(key, new Point(14 + word.WidthIncludingTrailingWhitespace + 8, face.Y + (38 - key.Height) / 2 + 1));
        dc.Pop();
    }
}

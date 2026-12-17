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

namespace Fuse.Overlay.Island;

/// <summary>What the island is showing.</summary>
internal enum IslandState
{
    /// <summary>Tia and the time; hovering adds "Ask Fuse".</summary>
    Idle,
    /// <summary>The three ways to start, as keycaps. Also while the keys are held.</summary>
    Menu,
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
    private const double IdleTia = 26, MenuTia = 40;

    // The prototype's three easings: wind-up, hit, rest (CSS cubic-bezier control points).
    internal static readonly KeySpline In = new(.5, 0, .8, .35), Hit = new(.12, .9, .22, 1), Rest = new(.4, 0, .3, 1);

    private readonly Border _pill;
    private readonly Canvas _inside = new() { ClipToBounds = false };
    private readonly Grid _idle;
    private readonly StackPanel _menu;
    private readonly Canvas _idleTia = new() { Width = IdleTia, Height = IdleTia }, _menuTia = new() { Width = MenuTia, Height = MenuTia };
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

        _pill = new Border
        {
            Background = Ink.Iron,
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
        _pill.MouseEnter += (_, _) => Hover(true);
        _pill.MouseLeave += (_, _) => Hover(false);
        _pill.MouseLeftButtonUp += (_, e) => e.Handled = Click();
        Hold(_idleTia, IdleTia);

        _tick = new DispatcherTimer { Interval = TimeSpan.FromSeconds(15) };
        _tick.Tick += (_, _) => Tick();
        Tick();
        _tick.Start();
    }

    public IslandState State { get; private set; }
    public bool IsHovered { get; private set; }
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
            var slot = State == IslandState.Menu ? _menuTia : _idleTia;
            UpdateLayout();
            return slot.IsVisible || slot.ActualWidth > 0 ? slot.TranslatePoint(new(slot.Width / 2, slot.Height * .92), this) : new(SurfaceWidth / 2, Top + IdleSize.Height);
        }
    }

    public void Show(IslandState state)
    {
        if (state == State) return;
        State = state;
        IsHovered = false;
        _ask.Visibility = Visibility.Collapsed;
        _idle.Visibility = state == IslandState.Idle ? Visibility.Visible : Visibility.Collapsed;
        _menu.Visibility = state == IslandState.Menu ? Visibility.Visible : Visibility.Collapsed;
        Hold(state == IslandState.Menu ? _menuTia : _idleTia, state == IslandState.Menu ? MenuTia : IdleTia);
        var size = state == IslandState.Menu ? MenuSize : IdleSize;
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

    internal void Hover(bool on)
    {
        if (State != IslandState.Idle || on == IsHovered) return;
        IsHovered = on;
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
        foreach (var content in new FrameworkElement[] { _idle, _menu })
        {
            content.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            Canvas.SetLeft(content, (width - content.DesiredSize.Width) / 2);
            Canvas.SetTop(content, (height - content.DesiredSize.Height) / 2);
        }
    }

    /// <summary>Tia, sized for the slot she sits in. She is one view, so she moves between slots.</summary>
    private void Hold(Canvas slot, double size)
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
        _pill.CornerRadius = new(to.Height / 2);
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
        _pill.BeginAnimation(WidthProperty, Phases(now, now * (grows ? .94 : 1.035), to.Width * (grows ? 1.035 : .97), to.Width, duration));
        _pill.BeginAnimation(HeightProperty, Phases(nowHeight, nowHeight * (grows ? .9 : 1.06), to.Height * (grows ? 1.05 : .95), to.Height, duration));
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
        var slot = State == IslandState.Menu ? _menuTia : _idleTia;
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

    public void Stop() => _tick.Stop();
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

using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Island;

namespace Fuse.Overlay.Panels;

/// <summary>
/// Half a disc hanging from the Ask island, its commands a short list down it, each a little off the straight line as if laid by hand.
/// The one on the pick row is chosen; the wheel and the arrows move the list straight up and down, round and round, and the disc's
/// outline cuts off what has gone past it. The wheel is followed smoothly; an arrow is one wound-up step.
/// </summary>
internal sealed class AskFan : Canvas
{
    /// <summary>
    /// The disc's radius in WPF units. The disc is narrower than the Ask island above it by more than the island's round ends, so it
    /// hangs from the island's straight bottom edge.
    /// </summary>
    public const double Radius = 184;
    /// <summary>The small concave curve each end of the flat top flares out in, into the island's bottom edge.</summary>
    public const double Shoulder = 8;
    /// <summary>The least distance from one command's row to the next; taller chips spread the rows to keep this much between them.</summary>
    private const double Pitch = 32, Between = 5;
    /// <summary>How many rows above and below the pick row show before they have faded out.</summary>
    private const double Showing = 2.4;
    /// <summary>How far a command's own offset takes it off the straight line, either way.</summary>
    internal const double Wobble = 12;

    /// <summary>
    /// The wheel: one notch is one command, and the fan never travels faster than one command per <see cref="Fastest"/>. A flick queues
    /// up to <see cref="Queue"/> commands ahead and glides there; a precision wheel's small steps move it a little at a time.
    /// </summary>
    public const double Notch = 120;
    public static readonly TimeSpan Fastest = TimeSpan.FromMilliseconds(120);
    private const double Queue = 6;
    /// <summary>A slightly underdamped spring, so a stop settles with a small overshoot.</summary>
    private const double Stiffness = 330, Damping = 28;
    /// <summary>After the wheel has been quiet this long, a part-way turn finishes to the nearest command.</summary>
    private static readonly TimeSpan Quiet = TimeSpan.FromMilliseconds(140);

    private readonly IReadOnlyList<CommandEntry> _commands;
    private readonly List<PaperButton> _buttons = [];

    public static readonly DependencyProperty TurnProperty = DependencyProperty.Register(nameof(Turn), typeof(double), typeof(AskFan),
        new FrameworkPropertyMetadata(0.0, FrameworkPropertyMetadataOptions.AffectsArrange));
    public static readonly DependencyProperty SpreadProperty = DependencyProperty.Register(nameof(Spread), typeof(double), typeof(AskFan),
        new FrameworkPropertyMetadata(1.0, FrameworkPropertyMetadataOptions.AffectsArrange | FrameworkPropertyMetadataOptions.AffectsRender));

    /// <summary>How far down from the fan's flat top the island above it ends: its shoulders meet the island there.</summary>
    public double Seam { get; init; }

    public AskFan(IReadOnlyList<CommandEntry> commands, Action<CommandEntry> run)
    {
        _commands = commands;
        Width = Radius * 2;
        Height = Radius + 2;
        ClipToBounds = false;
        System.Windows.Documents.TextElement.SetForeground(this, Ink.Paper);
        AutomationProperties.SetAutomationId(this, "AskFan");
        foreach (var command in commands)
        {
            var button = new PaperButton(ButtonLook.Chip, command.Label, () => run(command)) { MaxWidth = 140 }.Id(Commands.AutomationId(command.Id));
            // Upright and straight, so a turning fan does not tilt its words.
            Paper.SetSlip(button, SlipKind.None);
            _buttons.Add(button);
            Children.Add(button);
        }
        Mark();
        Unloaded += (_, _) =>
        {
            if (_following) StopFollowing();
        };
    }

    public bool MotionEnabled { get; set; } = true;

    /// <summary>Which command is at the bottom, counted in commands and still turning between them.</summary>
    public double Turn
    {
        get => (double)GetValue(TurnProperty);
        private set => SetValue(TurnProperty, value);
    }

    /// <summary>How far open: 0 folded at the hinge, 1 open.</summary>
    public double Spread
    {
        get => (double)GetValue(SpreadProperty);
        private set => SetValue(SpreadProperty, value);
    }

    /// <summary>Where the fan is going, in commands; part-way while a precision wheel is turning it.</summary>
    private double _goal;
    private double _speed;
    private TimeSpan _quietFor;
    private bool _following;

    /// <summary>The command the fan is turning to, which Enter runs.</summary>
    public CommandEntry? Current => _commands.Count == 0 ? null : _commands[Wrap((int)Math.Round(_goal))];

    /// <summary>The commands as the fan turns them past the bottom, from the one there now.</summary>
    public IReadOnlyList<string> Order => [.. Enumerable.Range(0, _commands.Count).Select(k => _commands[Wrap((int)Math.Round(_goal) + k)].Id)];


    /// <summary>Puts the fan at any turn at once, between commands too: for tests and pictures.</summary>
    internal void TurnTo(double turn)
    {
        BeginAnimation(TurnProperty, null);
        Turn = turn;
        Mark();
        UpdateLayout();
    }

    /// <summary>Frames are stepped by the screen's own refresh; tests step them by hand.</summary>
    internal bool Driven { get; set; } = true;

    /// <summary>A wheel's turn, as WPF gives it: negative is down, which moves the list up and the next command onto the pick row.</summary>
    public void Wheel(int delta)
    {
        if (delta == 0 || _commands.Count < 2) return;
        var whole = Math.Round(Turn);
        _goal = Math.Clamp(_goal - delta / Notch, whole - Queue, whole + Queue);
        _quietFor = TimeSpan.Zero;
        if (!MotionEnabled)
        {
            // Without motion only whole commands are shown: small steps add up until they make one.
            BeginAnimation(TurnProperty, null);
            Turn = Math.Round(_goal);
            Mark();
            return;
        }
        if (_following) return;
        // Takes over from an arrow's step where it is.
        var now = Turn;
        BeginAnimation(TurnProperty, null);
        Turn = now;
        _speed = 0;
        _following = true;
        if (Driven) System.Windows.Media.CompositionTarget.Rendering += OnFrame;
    }

    private readonly System.Diagnostics.Stopwatch _frames = new();

    private void OnFrame(object? sender, EventArgs e)
    {
        var elapsed = _frames.IsRunning ? _frames.Elapsed : TimeSpan.FromMilliseconds(16);
        _frames.Restart();
        Advance(elapsed);
    }

    /// <summary>One frame of the wheel's follow: a spring towards where the wheel has sent the fan, no faster than the limit.</summary>
    internal void Advance(TimeSpan elapsed)
    {
        if (!_following) return;
        // A long stall is not let through as one big jump.
        var dt = Math.Min(elapsed.TotalSeconds, 1 / 30.0);
        _quietFor += elapsed;
        if (_quietFor >= Quiet) _goal = Math.Round(_goal);
        var fastest = 1 / Fastest.TotalSeconds;
        _speed += (Stiffness * (_goal - Turn) - Damping * _speed) * dt;
        _speed = Math.Clamp(_speed, -fastest, fastest);
        var turn = Turn + _speed * dt;
        if (_quietFor >= Quiet && Math.Abs(_goal - turn) < .002 && Math.Abs(_speed) < .02)
        {
            turn = _goal;
            _speed = 0;
            StopFollowing();
        }
        Turn = turn;
        Mark();
    }

    private void StopFollowing()
    {
        _following = false;
        _frames.Reset();
        System.Windows.Media.CompositionTarget.Rendering -= OnFrame;
    }

    /// <summary>Moves by whole commands, one wound-up step: a positive count brings the next ones onto the pick row.</summary>
    public void Rotate(int by)
    {
        if (by == 0 || _commands.Count < 2) return;
        if (_following) StopFollowing();
        _goal = Math.Round(_goal) + by;
        var to = _goal;
        Mark(to);
        if (!MotionEnabled)
        {
            BeginAnimation(TurnProperty, null);
            Turn = to;
            return;
        }
        var from = Turn;
        var way = Math.Sign(to - from);
        // The three phases, as everything else on the island moves: back a little, past the mark, settled.
        BeginAnimation(TurnProperty, Phases(from, from - way * .14, to + way * .07, to, TimeSpan.FromMilliseconds(380)));
    }

    /// <summary>Unfolds from the hinge as the island makes its strong move, past open and back.</summary>
    public void Open()
    {
        if (!MotionEnabled)
        {
            BeginAnimation(SpreadProperty, null);
            Spread = 1;
            return;
        }
        Spread = 0;
        BeginAnimation(SpreadProperty, Phases(0, 0, 1.06, 1, TimeSpan.FromMilliseconds(560)));
    }

    private static DoubleAnimationUsingKeyFrames Phases(double from, double windUp, double past, double to, TimeSpan time)
    {
        var phases = new DoubleAnimationUsingKeyFrames
        {
            Duration = time,
            KeyFrames =
            {
                new DiscreteDoubleKeyFrame(from, KeyTime.FromPercent(0)),
                new SplineDoubleKeyFrame(windUp, KeyTime.FromPercent(.2), IslandView.In),
                new SplineDoubleKeyFrame(past, KeyTime.FromPercent(.62), IslandView.Hit),
                new SplineDoubleKeyFrame(to, KeyTime.FromPercent(1), IslandView.Rest),
            },
        };
        phases.Freeze();
        return phases;
    }

    private int Wrap(int index) => ((index % _commands.Count) + _commands.Count) % _commands.Count;

    /// <summary>How many rows below the pick row a command is, the short way round; negative is above.</summary>
    private double Slots(int index)
    {
        var n = _commands.Count;
        var d = (index - Turn) % n;
        if (d < -n / 2.0) d += n;
        if (d >= n / 2.0) d -= n;
        return d;
    }

    /// <summary>Orange on the command nearest the pick row as the list moves, or on where a step is going.</summary>
    private void Mark(double? at = null)
    {
        var chosen = _commands.Count == 0 ? -1 : Wrap((int)Math.Round(at ?? Turn));
        for (var i = 0; i < _buttons.Count; i++) _buttons[i].IsSelected = i == chosen;
    }

    /// <summary>
    /// Each command's own small offset from the straight line down the middle, and a hair up or down from its row, the same every time:
    /// the list looks laid by hand and keeps its shape as it moves.
    /// </summary>
    internal static (double X, double Y) Nudge(int index) =>
        (((index * 37 + 5) % 9 - 4) / 4.0 * Wobble, ((index * 53 + 17) % 5 - 2) * .8);

    /// <summary>The distance between rows, and the pick row's centre below the flat top, for the chips as they measure.</summary>
    private (double Pitch, double Pick) Rows()
    {
        var tallest = _buttons.Count == 0 ? 0 : _buttons.Max(b => b.DesiredSize.Height);
        var pitch = Math.Max(Pitch, tallest + Between);
        // Two rows above it, the first just under the island's edge.
        return (pitch, Seam + 4 + tallest / 2 + 2 * pitch);
    }

    /// <summary>
    /// Where each command lies this frame: on its own straight path down the disc, upright, a row apart. Those far from the pick row
    /// fade, and the disc's outline cuts off whatever reaches past it.
    /// </summary>
    internal IReadOnlyList<(int Index, Rect Place, double Seen)> Layout()
    {
        var n = _commands.Count;
        var (pitch, pick) = Rows();
        var open = Math.Clamp(Spread, 0, 1);
        var placed = new List<(int, Rect, double)>();
        for (var i = 0; i < n; i++)
        {
            var slot = Slots(i);
            // Faded as it nears the ends of the list's reach, and where the list wraps round.
            var seen = Math.Clamp((Showing - Math.Abs(slot)) / .6, 0, 1) * Math.Clamp((n / 2.0 - Math.Abs(slot)) * 2, 0, 1) * open;
            if (seen <= 0) continue;
            var size = _buttons[i].DesiredSize;
            var nudge = Nudge(i);
            // Opening, the rows come down out of the island.
            var y = Seam + (pick + slot * pitch + nudge.Y - Seam) * open;
            var x = Radius + nudge.X;
            placed.Add((i, new Rect(x - size.Width / 2, y - size.Height / 2, size.Width, size.Height), seen));
        }
        return placed;
    }

    /// <summary>What of the fan shows: the disc below the island's edge.</summary>
    internal Geometry Window()
    {
        var disc = new EllipseGeometry(new Point(Radius, 0), Radius - 2, Radius - 2);
        var below = new RectangleGeometry(new Rect(0, Seam + 1, 2 * Radius, Radius));
        var window = new CombinedGeometry(GeometryCombineMode.Intersect, disc, below);
        window.Freeze();
        return window;
    }

    /// <summary>All four corners inside the window, a hair in from its outline.</summary>
    internal bool OnDisc(Rect r)
    {
        bool In(double x, double y) => y >= Seam + 1 && Math.Pow(x - Radius, 2) + y * y <= Math.Pow(Radius - 2, 2);
        return In(r.Left, r.Top) && In(r.Right, r.Top) && In(r.Left, r.Bottom) && In(r.Right, r.Bottom);
    }

    protected override Size ArrangeOverride(Size arrangeSize)
    {
        var laid = Layout().ToDictionary(p => p.Index);
        for (var i = 0; i < _buttons.Count; i++)
        {
            var button = _buttons[i];
            if (laid.TryGetValue(i, out var spot))
            {
                button.Arrange(spot.Place);
                button.Opacity = spot.Seen;
                // Clicked only where it is plainly shown: mostly faded or mostly cut off by the outline, it is out of reach.
                button.IsHitTestVisible = spot.Seen > .5 && Window().FillContains(new Point(spot.Place.X + spot.Place.Width / 2, spot.Place.Y + spot.Place.Height / 2));
                button.Clip = OnDisc(spot.Place) ? null : Cut(spot.Place);
                button.Visibility = Visibility.Visible;
            }
            else
            {
                button.Arrange(new Rect(new Point(Radius, 0), button.DesiredSize));
                button.Visibility = Visibility.Hidden;
            }
        }
        return arrangeSize;
    }

    /// <summary>The window, as a chip at this place sees it.</summary>
    private Geometry Cut(Rect place)
    {
        var cut = Window().Clone();
        cut.Transform = new TranslateTransform(-place.X, -place.Y);
        cut.Freeze();
        return cut;
    }

    protected override Size MeasureOverride(Size constraint)
    {
        foreach (var button in _buttons) button.Measure(new Size(150, double.PositiveInfinity));
        return new Size(Width, Height);
    }

    protected override void OnRender(DrawingContext dc)
    {
        var open = Math.Clamp(Spread, 0, 1.1) * 90;
        if (open <= 0) return;
        var hinge = new Point(Radius, 0);
        Point At(double degrees, double r) => new(Radius - r * Math.Sin(degrees * Math.PI / 180), r * Math.Cos(degrees * Math.PI / 180));
        var sector = new StreamGeometry();
        using (var g = sector.Open())
        {
            g.BeginFigure(hinge, true, true);
            g.LineTo(At(-open, Radius), true, true);
            g.ArcTo(At(open, Radius), new Size(Radius, Radius), 0, open > 90, SweepDirection.Clockwise, true, true);
        }
        sector.Freeze();
        dc.DrawGeometry(Ink.Iron, null, sector);
        // The rim on the curve only: the flat top lies under the island.
        var rim = new StreamGeometry();
        using (var g = rim.Open())
        {
            g.BeginFigure(At(-open, Radius - .5), false, false);
            g.ArcTo(At(open, Radius - .5), new Size(Radius - .5, Radius - .5), 0, open > 90, SweepDirection.Clockwise, true, true);
        }
        rim.Freeze();
        dc.DrawGeometry(null, Ink.Pen(Ink.Rim, 1), rim);
        if (open >= 89) Shoulders(dc);
        // Two small ticks at the pick row's ends, where the chosen command sits.
        var (_, pick) = Rows();
        var row = Seam + (pick - Seam) * Math.Clamp(Spread, 0, 1);
        var half = Math.Sqrt(Math.Max(0, Math.Pow(Radius - 14, 2) - row * row));
        var pen = Ink.Pen(Ink.Seam, 1.5);
        dc.DrawLine(pen, new Point(Radius - half, row), new Point(Radius - half + 7, row));
        dc.DrawLine(pen, new Point(Radius + half - 7, row), new Point(Radius + half, row));
    }

    /// <summary>
    /// Where the open disc meets the island's bottom edge, each end flares out in a small concave curve, as the island does where it
    /// meets the top of the screen, so the island and the fan are one outline.
    /// </summary>
    private void Shoulders(DrawingContext dc)
    {
        var (seam, s) = (Seam, Shoulder);
        double XOn(double y) => Radius - Math.Sqrt(Radius * Radius - y * y);
        foreach (var side in new[] { -1, 1 })
        {
            Point P(double x, double y) => new(side < 0 ? x : 2 * Radius - x, y);
            var (meet, low) = (XOn(seam), XOn(seam + s));
            var fill = new StreamGeometry();
            var edge = new StreamGeometry();
            using (var g = fill.Open())
            {
                g.BeginFigure(P(-s, 0), true, true);
                g.LineTo(P(-s, seam), true, true);
                g.QuadraticBezierTo(P(meet, seam), P(low, seam + s), true, true);
                g.LineTo(P(meet + 2, 0), true, true);
            }
            using (var g = edge.Open())
            {
                g.BeginFigure(P(-s, seam - .5), false, false);
                g.QuadraticBezierTo(P(meet - .5, seam - .5), P(low - .5, seam + s), true, true);
            }
            fill.Freeze();
            edge.Freeze();
            dc.DrawGeometry(Ink.Iron, null, fill);
            dc.DrawGeometry(null, Ink.Pen(Ink.Rim, 1), edge);
        }
    }

    /// <summary>The widest the fan's black reaches, shoulders included, in its own units.</summary>
    internal static double Reach => 2 * (Radius + Shoulder);
}

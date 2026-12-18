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
/// Half a disc hanging from the Ask island, its commands upright in a band across it, loosely in three rings as if laid by hand.
/// The one nearest the bottom is chosen; the wheel and the arrows turn the whole cluster around the hinge, so the next commands come
/// in at one end and the last ones leave at the other, round and round. The wheel is followed smoothly; an arrow is one wound-up step.
/// </summary>
internal sealed class AskFan : Canvas
{
    /// <summary>The disc's radius, and the band the commands lie in, in WPF units; how far apart they are round the arc, in degrees.</summary>
    /// The disc is narrower than the Ask island above it by more than the island's round ends, so it hangs from the island's straight
    /// bottom edge.
    public const double Radius = 184, Inner = 94, Step = 36;
    /// <summary>The three rings a command's centre sits on before its own small offset.</summary>
    private static readonly double[] Rings = [113, 137, 159];
    /// <summary>The small concave curve each end of the flat top flares out in, into the island's bottom edge.</summary>
    public const double Shoulder = 8;
    /// <summary>How far round a command may go before it has faded out: past the fan's flat top it is gone.</summary>
    private const double Fades = 96, FadeWidth = 22;
    /// <summary>Kept this far inside the rim and below the hinge.</summary>
    private const double Inset = 8;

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

    /// <summary>Where each command is now, in degrees from straight down, clockwise; past <see cref="Fades"/> it is not seen.</summary>
    internal double AngleOf(int index) => Spread * (Step * Slots(index) + Nudge(index).Degrees);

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

    /// <summary>A wheel's turn, as WPF gives it: negative is down, which brings the next commands to the bottom.</summary>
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

    /// <summary>Turns by whole commands, one wound-up step: a positive count brings the next ones to the bottom.</summary>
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

    /// <summary>How many places from the bottom a command is, the short way round.</summary>
    private double Slots(int index)
    {
        var n = _commands.Count;
        var d = (index - Turn) % n;
        if (d < -n / 2.0) d += n;
        if (d >= n / 2.0) d -= n;
        return d;
    }

    /// <summary>Orange on the command nearest the bottom as the fan turns, or on where a step is going.</summary>
    private void Mark(double? at = null)
    {
        var chosen = _commands.Count == 0 ? -1 : Wrap((int)Math.Round(at ?? Turn));
        for (var i = 0; i < _buttons.Count; i++) _buttons[i].IsSelected = i == chosen;
    }

    /// <summary>
    /// Each command's own small offset from its ring and its place round the arc, the same every time: the cluster looks laid by hand
    /// and keeps its shape as it turns.
    /// </summary>
    internal static (double Ring, double Degrees) Nudge(int index) =>
        (Rings[(index * 2 + 1) % 3] + ((index * 53 + 17) % 11 - 5) * 1.2, ((index * 37 + 5) % 9 - 4) * .9);

    /// <summary>Where each command lies this frame: on the disc, upright, never over another; one with no room left is not shown.</summary>
    internal IReadOnlyList<(int Index, Rect Place, double Seen)> Layout()
    {
        var n = _commands.Count;
        var placed = new List<(int, Rect, double)>();
        // The nearest the bottom first: when two would meet, the one further round gives way.
        foreach (var i in Enumerable.Range(0, n).OrderBy(i => Math.Abs(Slots(i))))
        {
            var angle = AngleOf(i);
            var seen = Math.Clamp((Fades - Math.Abs(angle)) / FadeWidth, 0, 1) * Math.Clamp((n / 2.0 - Math.Abs(Slots(i))) * 2, 0, 1) * Math.Clamp(Spread, 0, 1);
            if (seen <= 0) continue;
            var size = _buttons[i].DesiredSize;
            Rect? spot = null;
            // From its own ring inwards, then outwards, in small steps; then a little further round each way: the first place on the disc
            // clear of the others.
            var ring = Nudge(i).Ring;
            var radii = Enumerable.Range(0, 40).Select(k => k % 2 == 0 ? ring - k / 2 * 4 : ring + (k + 1) / 2 * 4).Where(r => r >= Inner && r <= Radius).ToArray();
            foreach (var aside in new[] { 0.0, 6, -6, 12, -12, 18, -18 })
            {
                var radians = (angle + Math.Sign(angle == 0 ? 1 : angle) * aside) * Math.PI / 180;
                foreach (var r in radii)
                {
                    var (x, y) = (Radius - r * Math.Sin(radians), r * Math.Cos(radians) * Spread);
                    var rect = new Rect(x - size.Width / 2, y - size.Height / 2, size.Width, size.Height);
                    if (!OnDisc(rect) || placed.Any(p => Inflated(p.Item2).IntersectsWith(rect))) continue;
                    spot = rect;
                    break;
                }
                if (spot is not null) break;
            }
            if (spot is { } found) placed.Add((i, found, seen));
        }
        return placed;
    }

    private static Rect Inflated(Rect r) => new(r.X - 3, r.Y - 2, r.Width + 6, r.Height + 4);

    /// <summary>All four corners inside the rim and below the hinge.</summary>
    internal static bool OnDisc(Rect r)
    {
        static bool In(double x, double y) => y >= Inset && Math.Pow(x - Radius, 2) + y * y <= Math.Pow(Radius - Inset, 2);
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
                button.IsHitTestVisible = spot.Seen > .5;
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
        // A faint arc at the band's inner edge, the hub the commands turn round.
        var track = new StreamGeometry();
        using (var g = track.Open())
        {
            var r = Inner - 8;
            g.BeginFigure(At(-open * .9, r), false, false);
            g.ArcTo(At(open * .9, r), new Size(r, r), 0, false, SweepDirection.Clockwise, true, true);
        }
        track.Freeze();
        dc.DrawGeometry(null, Ink.Pen(Ink.Seam, 1), track);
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

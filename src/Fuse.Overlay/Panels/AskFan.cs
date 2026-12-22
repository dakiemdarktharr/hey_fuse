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
/// A small black slab hanging from the Ask island, its commands a short list down it, each a little off the straight line as if laid
/// by hand. The one on the pick row is chosen; the wheel and the arrows move the list straight up and down, round and round, and the
/// slab's edge cuts off what has gone past it. The wheel is followed smoothly; an arrow is one wound-up step.
/// </summary>
internal sealed class AskFan : Canvas
{
    /// <summary>
    /// The slab's height in WPF units, its flat top included: about five rows. Its width is what its widest command needs, and never so
    /// much that it would reach the round ends of the Ask island it hangs from.
    /// </summary>
    public const double Tall = 160, Most = 300, Least = 130;
    public double Wide { get; private set; } = Most;
    /// <summary>The small concave curve each side flares out in at the top, into the island's bottom edge, as the island does at the screen's.</summary>
    public const double Shoulder = Fuse.Overlay.Island.Notch.Shoulder;
    /// <summary>The least distance from one command's row to the next; taller chips spread the rows to keep this much between them.</summary>
    private const double Pitch = 32, Between = 5;
    /// <summary>How many rows above and below the pick row show before they have faded out.</summary>
    private const double Showing = 2.4;
    /// <summary>How far a command's own offset takes it off the straight line, either way.</summary>
    internal const double Wobble = 8;
    /// <summary>The widest a command may be and still lie whole on the slab, its offset, its shadow and the slab's sides included.</summary>
    internal const double Widest = Most - 2 * (Wobble + 6);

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

    /// <summary>It stands on the island instead of hanging from it, as when the island is on the bottom edge.</summary>
    public bool Up { get; init; }

    public AskFan(IReadOnlyList<CommandEntry> commands, Action<CommandEntry> run)
    {
        _commands = commands;
        Height = Tall;
        ClipToBounds = false;
        System.Windows.Documents.TextElement.SetForeground(this, Ink.Paper);
        AutomationProperties.SetAutomationId(this, "AskFan");
        foreach (var command in commands)
        {
            var button = new PaperButton(ButtonLook.Chip, command.Label, () => run(command)) { MaxWidth = Widest }.Id(Commands.AutomationId(command.Id));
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
        // In the middle of what shows below the island, two rows above it and two below.
        return (pitch, Seam + (Tall - Seam) / 2);
    }

    /// <summary>
    /// Where each command lies this frame: on its own straight path down the slab, upright, a row apart. Those far from the pick row
    /// fade, and the slab's edge cuts off whatever reaches past it.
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
            var y = Seam + (pick + (Up ? -slot : slot) * pitch + nudge.Y - Seam) * open;
            if (Up) y = Tall - y;
            var x = Wide / 2 + nudge.X;
            placed.Add((i, new Rect(x - size.Width / 2, y - size.Height / 2, size.Width, size.Height), seen));
        }
        return placed;
    }

    /// <summary>How far down the slab reaches this frame: opening, it comes down out of the island, a little past and back.</summary>
    internal double Drawn => Seam + (Tall - Seam) * Math.Clamp(Spread, 0, 1.1);

    /// <summary>The slab's black below the island's edge, its shoulders included, in the fan's own units.</summary>
    internal Geometry Outline()
    {
        var outline = Fuse.Overlay.Island.Notch.Outline(Wide, Math.Max(1, Drawn - Seam)).Clone();
        outline.Transform = new MatrixTransform(1, 0, 0, Up ? -1 : 1, 0, Up ? Tall - Seam : Seam);
        outline.Freeze();
        return outline;
    }

    /// <summary>What of the list shows: the slab below the island's edge, a hair in from its sides and bottom.</summary>
    internal Geometry Window()
    {
        var shows = Math.Max(0, Math.Min(Drawn, Tall) - Seam - 2);
        var inside = new RectangleGeometry(new Rect(1, Up ? Tall - Seam - 1 - shows : Seam + 1, Wide - 2, shows));
        var window = new CombinedGeometry(GeometryCombineMode.Intersect, Outline(), inside);
        window.Freeze();
        return window;
    }

    /// <summary>All four corners inside the window.</summary>
    internal bool Inside(Rect r)
    {
        var window = Window();
        return new[] { r.TopLeft, r.TopRight, r.BottomLeft, r.BottomRight }.All(window.FillContains);
    }

    protected override Size ArrangeOverride(Size arrangeSize)
    {
        var laid = Layout().ToDictionary(p => p.Index);
        var window = Window();
        for (var i = 0; i < _buttons.Count; i++)
        {
            var button = _buttons[i];
            if (laid.TryGetValue(i, out var spot))
            {
                button.Arrange(spot.Place);
                button.Opacity = spot.Seen;
                // Clicked only where it is plainly shown: mostly faded or mostly cut off by the outline, it is out of reach.
                button.IsHitTestVisible = spot.Seen > .5 && window.FillContains(new Point(spot.Place.X + spot.Place.Width / 2, spot.Place.Y + spot.Place.Height / 2));
                button.Clip = Inside(spot.Place) ? null : Cut(window, spot.Place);
                button.Visibility = Visibility.Visible;
            }
            else
            {
                button.Arrange(new Rect(new Point(Wide / 2, 0), button.DesiredSize));
                button.Visibility = Visibility.Hidden;
            }
        }
        return arrangeSize;
    }

    /// <summary>The window, as a chip at this place sees it.</summary>
    private static Geometry Cut(Geometry window, Rect place)
    {
        var cut = window.Clone();
        cut.Transform = new TranslateTransform(-place.X, -place.Y);
        cut.Freeze();
        return cut;
    }

    protected override Size MeasureOverride(Size constraint)
    {
        foreach (var button in _buttons) button.Measure(new Size(Widest, double.PositiveInfinity));
        Wide = Math.Clamp(Math.Ceiling(_buttons.Select(b => b.DesiredSize.Width).DefaultIfEmpty().Max()) + 2 * (Wobble + 6), Least, Most);
        return new Size(Wide, Tall);
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (Spread <= 0) return;
        dc.PushTransform(new MatrixTransform(1, 0, 0, Up ? -1 : 1, 0, Up ? Tall : 0));
        // The flat top lies under the island; below its edge the slab and its shoulders are one outline with it.
        dc.DrawRectangle(Ink.Iron, null, new Rect(0, 0, Wide, Seam + .5));
        dc.PushTransform(new TranslateTransform(0, Seam));
        var drawn = Math.Max(1, Drawn - Seam);
        dc.DrawGeometry(Ink.Iron, null, Fuse.Overlay.Island.Notch.Outline(Wide, drawn));
        // The rim on the sides and bottom only, as the island's.
        dc.DrawGeometry(null, Ink.Pen(Ink.Rim, 1), Fuse.Overlay.Island.Notch.Rim(Wide, drawn));
        dc.Pop();
        dc.Pop();
    }

    /// <summary>The widest the fan's black reaches, shoulders included, in its own units.</summary>
    internal double Reach => Wide + 2 * Shoulder;
}

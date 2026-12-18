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
/// Half a disc hanging from the Ask island, its commands upright along the arc. The one at the bottom is chosen; the wheel and the
/// arrows turn the fan around its hinge, so the next commands come in at one end and the last ones leave at the other, round and round.
/// </summary>
internal sealed class AskFan : Canvas
{
    /// <summary>The disc's radius, how far out the commands sit, and how far apart they are, in WPF units and degrees.</summary>
    public const double Radius = 212, Reach = 156, Step = 40;
    /// <summary>How far round a command may go before it has faded out: past the fan's flat top it is gone.</summary>
    private const double Fades = 100, FadeWidth = 24;

    private readonly IReadOnlyList<CommandEntry> _commands;
    private readonly List<PaperButton> _buttons = [];

    public static readonly DependencyProperty TurnProperty = DependencyProperty.Register(nameof(Turn), typeof(double), typeof(AskFan),
        new FrameworkPropertyMetadata(0.0, FrameworkPropertyMetadataOptions.AffectsArrange));
    public static readonly DependencyProperty SpreadProperty = DependencyProperty.Register(nameof(Spread), typeof(double), typeof(AskFan),
        new FrameworkPropertyMetadata(1.0, FrameworkPropertyMetadataOptions.AffectsArrange | FrameworkPropertyMetadataOptions.AffectsRender));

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

    private int _target;

    /// <summary>The command at the bottom, which Enter runs.</summary>
    public CommandEntry? Current => _commands.Count == 0 ? null : _commands[Wrap(_target)];

    /// <summary>The commands as the fan turns them past the bottom, from the one there now.</summary>
    public IReadOnlyList<string> Order => [.. Enumerable.Range(0, _commands.Count).Select(k => _commands[Wrap(_target + k)].Id)];

    /// <summary>Where each command is now, in degrees from straight down, clockwise; past <see cref="Fades"/> it is not seen.</summary>
    internal double AngleOf(int index) => Spread * Step * Slots(index);

    /// <summary>Turns by whole commands: a positive count brings the next ones to the bottom.</summary>
    public void Rotate(int by)
    {
        if (by == 0 || _commands.Count < 2) return;
        _target += by;
        Mark();
        var to = (double)_target;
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

    private void Mark()
    {
        for (var i = 0; i < _buttons.Count; i++) _buttons[i].IsSelected = i == Wrap(_target);
    }

    protected override Size ArrangeOverride(Size arrangeSize)
    {
        var n = _commands.Count;
        for (var i = 0; i < n; i++)
        {
            var button = _buttons[i];
            var angle = AngleOf(i);
            var radians = angle * Math.PI / 180;
            var (x, y) = (Radius - Reach * Math.Sin(radians), Reach * Math.Cos(radians) * Spread);
            var size = button.DesiredSize;
            // Centred on its place, but kept on the disc: a long one near the rim slides inwards along its row.
            var (top, bottom) = (y - size.Height / 2, y + size.Height / 2);
            var half = Math.Sqrt(Math.Max(0, Radius * Radius - bottom * bottom)) - 10;
            var left = Math.Clamp(x - size.Width / 2, Radius - half, Math.Max(Radius - half, Radius + half - size.Width));
            button.Arrange(new Rect(new Point(left, top), size));
            // Faded out round the far ends, and near the place where a short list jumps from one end to the other.
            var seen = Math.Clamp((Fades - Math.Abs(angle)) / FadeWidth, 0, 1) * Math.Clamp((n / 2.0 - Math.Abs(Slots(i))) * 2, 0, 1) * Spread;
            button.Opacity = seen;
            button.IsHitTestVisible = seen > .5;
            button.Visibility = seen > 0 ? Visibility.Visible : Visibility.Hidden;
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
        // A faint inner arc, the track the commands ride on.
        var track = new StreamGeometry();
        using (var g = track.Open())
        {
            var r = Reach + 26;
            g.BeginFigure(At(-open * .9, r), false, false);
            g.ArcTo(At(open * .9, r), new Size(r, r), 0, false, SweepDirection.Clockwise, true, true);
        }
        track.Freeze();
        dc.DrawGeometry(null, Ink.Pen(Ink.Seam, 1), track);
    }
}

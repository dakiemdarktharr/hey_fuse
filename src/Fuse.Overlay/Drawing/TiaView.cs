using System.Diagnostics;
using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;

namespace Fuse.Overlay.Drawing;

/// <summary>Which way Tia points. Her drawing points up and to the right; the others are that drawing turned or mirrored.</summary>
internal enum PointDirection { UpRight, UpLeft, DownRight, DownLeft }

/// <summary>Tia, 64 units wide, with room around her for hops and stretches. Vector shapes; only the soft flame core is a bitmap.</summary>
internal sealed class TiaView : FrameworkElement
{
    /// <summary>The part that counts as Tia for placement and dragging, inside the larger view.</summary>
    public const double BodyWidth = 76, BodyHeight = 74;
    /// <summary>Room for the highest hop and the widest splat.</summary>
    public static readonly Thickness Room = new(24, 48, 24, 14);
    public static readonly Size ViewSize = new(BodyWidth + Room.Left + Room.Right, BodyHeight + Room.Top + Room.Bottom);

    private const double ArtSize = 64, ArtX = 5, ArtY = 9;
    private static readonly TimeSpan RestAfter = TimeSpan.FromSeconds(12);

    private readonly DrawingVisual _ground = new(), _figure = new();
    private readonly Stopwatch _clock = new();
    private TiaArt? _art;
    private TimeSpan _lastFrame;

    public TiaView()
    {
        AddVisualChild(_ground);
        AddVisualChild(_figure);
        Width = ViewSize.Width;
        Height = ViewSize.Height;
        using var dc = _ground.RenderOpen();
        dc.DrawEllipse(Ink.Ground, null, new Point(Room.Left + 37.5, Room.Top + BodyHeight - 6), 17.5, 3);
    }

    public bool MotionEnabled
    {
        get;
        set
        {
            if (value == field) return;
            field = value;
            // Turned off or on in Windows while she is in sight: at once, not at her next mood.
            if (Mood != MascotMood.Hidden) Play(Rig.For(Mood));
        }
    } = true;
    public MascotMood Mood { get; private set; } = MascotMood.Hidden;
    public TiaMotion Motion { get; private set; } = TiaMotion.Still;
    public PointDirection Direction { get; private set; }
    /// <summary>True while frames are being drawn. False means Tia costs nothing.</summary>
    public bool IsMoving { get; private set; }

    protected override int VisualChildrenCount => 2;
    protected override Visual GetVisualChild(int index) => index == 0 ? _ground : _figure;

    public void Show(MascotMood mood, PointDirection direction = PointDirection.UpRight)
    {
        if (mood == MascotMood.Hidden)
        {
            Stop();
            (Mood, Motion) = (mood, TiaMotion.Still);
            return;
        }
        if (mood == Mood && direction == Direction) return;
        if (mood != Mood) _art = TiaArt.Load(mood);
        (Mood, Direction) = (mood, direction);
        Play(Rig.For(mood));
    }

    /// <summary>Leaning while being dragged.</summary>
    public void Lean(double units)
    {
        Stop();
        Motion = TiaMotion.Still;
        if (MotionEnabled) Draw(new(new Pose(0, 0, Math.Clamp(units / 6, -18, 18), .9, 1.1), Pose.Rest, Math.Clamp(-units / 5, -22, 22), 0, 1));
    }

    public void Play(TiaMotion motion)
    {
        if (_art is null) return;
        Motion = MotionEnabled ? motion : TiaMotion.Still;
        _clock.Restart();
        _lastFrame = TimeSpan.Zero;
        Draw(Rig.At(Motion, TimeSpan.Zero));
        if (Motion == TiaMotion.Still) Stop();
        else if (!IsMoving)
        {
            CompositionTarget.Rendering += OnFrame;
            IsMoving = true;
        }
    }

    /// <summary>Draws one moment of a motion without playing it.</summary>
    internal void Seek(TiaMotion motion, TimeSpan time)
    {
        Stop();
        Draw(Rig.At(Motion = motion, time));
    }

    public void Stop()
    {
        if (!IsMoving) return;
        CompositionTarget.Rendering -= OnFrame;
        IsMoving = false;
    }

    private void OnFrame(object? sender, EventArgs e) => Step(_clock.Elapsed);

    internal void Step(TimeSpan now)
    {
        var loops = Rig.Loops(Motion);
        // Slow loops do not need every screen refresh.
        if (loops && now - _lastFrame < TimeSpan.FromMilliseconds(30)) return;
        _lastFrame = now;
        if (!loops && now >= Rig.Duration(Motion))
        {
            // Pointing then holds still, so the tip stays on its target.
            if (Mood == MascotMood.Pointing) Rest();
            else Play(Mood switch { MascotMood.Thinking => TiaMotion.Thinking, MascotMood.Talking => TiaMotion.Talk, _ => TiaMotion.Idle });
        }
        // After a few breaths she stands still: a screen that never changes should cost nothing.
        else if (Motion is TiaMotion.Idle or TiaMotion.Talk && now >= RestAfter) Rest();
        else Draw(Rig.At(Motion, now));
    }

    private void Rest()
    {
        Stop();
        Motion = TiaMotion.Still;
        Draw(RigFrame.Rest);
    }

    private void Draw(RigFrame frame)
    {
        var art = _art!;
        art.Cord.DashStyle = new DashStyle(art.Cord.DashStyle.Dashes, frame.CordOffset / art.Cord.Thickness);
        if (art.Mouth is not null) art.Mouth.Transform = new ScaleTransform(1, frame.Mouth, 54, 61.5);

        using var dc = _figure.RenderOpen();
        dc.PushTransform(new TranslateTransform(Room.Left + ArtX, Room.Top + ArtY));
        Push(dc, frame.Actor, new Point(ArtSize / 2, ArtSize * .85));
        dc.PushTransform(new ScaleTransform(ArtSize / TiaArt.Box, ArtSize / TiaArt.Box));
        if (Mood == MascotMood.Pointing) dc.PushTransform(new MatrixTransform(Turn(Direction)));
        dc.PushTransform(new RotateTransform(frame.TailAngle, TiaArt.TailOrigin.X, TiaArt.TailOrigin.Y));
        dc.DrawDrawing(art.Tail);
        dc.Pop();
        Push(dc, frame.Head, art.HeadOrigin);
        foreach (var part in art.Head.Children.Cast<DrawingGroup>())
        {
            if (part.Children[0] is GeometryDrawing { Brush: var brush } && brush == Ink.FlameCore)
                Smudge.Small.Draw(dc, $"tia {Mood}", part.Bounds, VisualTreeHelper.GetDpi(this).DpiScaleX * ArtSize / TiaArt.Box, d => d.DrawDrawing(part));
            else dc.DrawDrawing(part);
        }
    }

    private static void Push(DrawingContext dc, Pose pose, Point origin)
    {
        var m = Matrix.Identity;
        m.ScaleAt(pose.ScaleX, pose.ScaleY, origin.X, origin.Y);
        m.RotateAt(pose.Angle, origin.X, origin.Y);
        m.Translate(pose.X, pose.Y);
        dc.PushTransform(new MatrixTransform(m));
    }

    /// <summary>Within the 96-unit box, so her body never leaves its place.</summary>
    private static Matrix Turn(PointDirection direction)
    {
        var m = Matrix.Identity;
        const double middle = TiaArt.Box / 2;
        if (direction is PointDirection.DownRight or PointDirection.DownLeft) m.RotateAt(90, middle, middle);
        if (direction is PointDirection.UpLeft or PointDirection.DownLeft) m.ScaleAt(-1, 1, middle, middle);
        return m;
    }

    private static readonly Dictionary<MascotMood, Point> CordEnds = [];

    /// <summary>The loose end of her cord in this mood, measured from the body's top left corner: where the guide's brush cord comes out.</summary>
    public static Point CordEnd(MascotMood mood)
    {
        if (mood == MascotMood.Hidden) mood = MascotMood.Idle;
        if (CordEnds.TryGetValue(mood, out var known)) return known;
        var cord = (GeometryDrawing)((DrawingGroup)TiaArt.Load(mood).Tail.Children[^1]).Children[0];
        var figure = cord.Geometry.GetFlattenedPathGeometry().Figures[^1];
        var end = figure.Segments[^1] switch
        {
            PolyLineSegment line => line.Points[^1],
            LineSegment line => line.Point,
            _ => figure.StartPoint,
        };
        return CordEnds[mood] = new(ArtX + end.X * ArtSize / TiaArt.Box, ArtY + end.Y * ArtSize / TiaArt.Box);
    }

    /// <summary>Where the pointing tip lands, measured from the body's top left corner.</summary>
    public static Point TipOffset(PointDirection direction)
    {
        var tip = Turn(direction).Transform(TiaArt.PointingTip);
        return new(ArtX + tip.X * ArtSize / TiaArt.Box, ArtY + tip.Y * ArtSize / TiaArt.Box);
    }
}

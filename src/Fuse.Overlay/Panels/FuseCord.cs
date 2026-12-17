using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>How a burning cord ends: the spark reaches the bomb, or it goes out.</summary>
internal enum CordEnd { Pop, Fizzle }

/// <summary>
/// Fuse's wait: a short cord burning towards a small bomb. With no measure of the work it burns ever slower and never reaches the bomb;
/// with one it never passes what is done. Only the work being done sets it off. With animations off in Windows it stands still.
/// </summary>
internal sealed class FuseCord : FrameworkElement
{
    public const double CordWidth = 132, CordHeight = 36;
    /// <summary>Unmeasured work never shows more burnt than this.</summary>
    public const double MostUnmeasured = .92;
    /// <summary>The share of the current step the spark may creep into before that step is reported done.</summary>
    public const double IntoStep = .85;
    /// <summary>How long unmeasured work takes to burn about two thirds of the way.</summary>
    public static readonly TimeSpan Pace = TimeSpan.FromSeconds(14), StepPace = TimeSpan.FromSeconds(6);

    internal static readonly Color Rope = Color.FromRgb(0xC9, 0xA2, 0x6B), Ember = Color.FromRgb(0xFF, 0xC2, 0x3D);
    private readonly bool _moves;
    private readonly DispatcherTimer? _timer;
    private TimeSpan _since;
    private double _from, _ceiling = MostUnmeasured;
    private bool _isMeasured;

    /// <param name="after">The cord this one takes over from when its panel is rebuilt, so the spark carries on where it was.</param>
    public FuseCord(bool moves, FuseCord? after = null)
    {
        _moves = moves;
        if (after is not null)
        {
            (_from, _ceiling, _isMeasured) = (after.Burnt(), after._ceiling, after._isMeasured);
            Clock = after.Clock;
            _since = Clock();
        }
        Width = CordWidth;
        Height = CordHeight;
        IsHitTestVisible = false;
        AutomationProperties.SetName(this, Words.Get("Working"));
        Paper.SetSlip(this, SlipKind.None);
        Clock ??= Stopwatch.StartNew() is var watch ? () => watch.Elapsed : null!;
        if (!moves) return;
        // About 30 frames a second is plenty for a spark, and costs nothing while the panel is gone.
        _timer = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(33) };
        _timer.Tick += (_, _) => InvalidateVisual();
        Loaded += (_, _) => _timer.Start();
        Unloaded += (_, _) => _timer.Stop();
    }

    /// <summary>Time since the cord was lit. Tests set their own.</summary>
    internal Func<TimeSpan> Clock { get; set; }

    public bool IsMeasured => _isMeasured;
    /// <summary>It burns on with time; otherwise it is drawn still.</summary>
    public bool Moves => _moves;

    /// <summary>Work that can be measured: <paramref name="done"/> of it is finished, and the part under way is <paramref name="step"/> long.</summary>
    public void Measure(double done, double step)
    {
        done = Math.Clamp(done, 0, 1);
        var now = Clock();
        // Never back: a step reported done can only move the spark on.
        _from = _isMeasured || _moves ? Math.Max(Burnt(now), done) : done;
        _ceiling = Math.Max(_from, Math.Min(.97, done + Math.Max(0, step) * IntoStep));
        _since = now;
        _isMeasured = true;
        AutomationProperties.SetItemStatus(this, Words.Get("WorkingDone", (int)Math.Round(done * 100)));
        InvalidateVisual();
    }

    /// <summary>The share of the cord burnt at this moment, 0 to 1.</summary>
    public double Burnt(TimeSpan now)
    {
        if (!_moves) return _isMeasured ? _from : MostUnmeasured / 3;
        var pace = _isMeasured ? StepPace : Pace;
        var t = Math.Max(0, (now - _since).TotalSeconds);
        return _ceiling - (_ceiling - _from) * Math.Exp(-t / pace.TotalSeconds);
    }

    public double Burnt() => Burnt(Clock());

    /// <summary>Where the bomb's middle is, in this element's units.</summary>
    public static Point BombCenter => new(CordWidth - 13, CordHeight / 2 + 4);

    protected override void OnRender(DrawingContext dc)
    {
        var now = Clock();
        var burnt = Burnt(now);
        var path = Path();
        var at = path.Length * burnt;
        // What has burnt is a faint line of ash; what is left is rope.
        DrawRope(dc, path, 0, at, ash: true);
        DrawRope(dc, path, at, path.Length, ash: false);
        DrawBomb(dc, BombCenter, 1);
        var spark = path.At(at);
        if (_moves) DrawSmoke(dc, spark, now);
        DrawSpark(dc, spark, _moves ? now.TotalSeconds : 0, 1);
    }

    // ---- Drawing, shared with the ending

    /// <summary>A gentle hand-drawn S from the left edge to the bomb's cap.</summary>
    internal static CordPath Path()
    {
        var points = new List<Point>();
        // Low in its box, so the smoke has room to rise inside it.
        double start = 13, end = CordWidth - 25, mid = CordHeight / 2 + 5;
        for (var i = 0; i <= 40; i++)
        {
            var x = start + (end - start) * i / 40;
            var u = i / 40.0;
            points.Add(new(x, mid + 4.2 * Math.Sin(u * Math.PI * 1.6 + .5) * (1 - u * .55) - u * 3));
        }
        return new(points);
    }

    internal static void DrawRope(DrawingContext dc, CordPath path, double from, double to, bool ash)
    {
        if (to - from < .5) return;
        var line = path.Segment(from, to);
        if (ash)
        {
            dc.DrawGeometry(null, Ink.Pen(Ink.Solid(Color.FromArgb(90, Ink.IronColor.R, Ink.IronColor.G, Ink.IronColor.B)), 1.2, dash: new DashStyle([1.5, 2.5], 0)), line);
            return;
        }
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 4.6), line);
        dc.DrawGeometry(null, Ink.Pen(Ink.Solid(Rope), 2.4), line);
        // The twist of the rope, a tick every few units.
        for (var d = Math.Ceiling(from / 5) * 5 + 2.5; d < to - 1; d += 5)
        {
            var (p, dir) = (path.At(d), path.Direction(d));
            var across = new Vector(-dir.Y, dir.X);
            dc.DrawLine(Ink.Pen(Ink.Iron, .9), p - across * 1.1 - dir * .8, p + across * 1.1 + dir * .8);
        }
    }

    internal static void DrawBomb(DrawingContext dc, Point center, double opacity)
    {
        if (opacity <= 0) return;
        dc.PushOpacity(opacity);
        // The cap the cord goes into, then the round body with a shine.
        dc.DrawRoundedRectangle(Ink.Iron, null, new Rect(center.X - 14.5, center.Y - 6.5, 7, 6), 1.5, 1.5);
        dc.DrawEllipse(Ink.Iron, Ink.Pen(Ink.Iron, 1.5), center, 10.5, 10);
        dc.DrawGeometry(null, Ink.Pen(Ink.Solid(Ink.Mix(Ink.IronColor, Ink.PaperColor, .55)), 2), new PathGeometry([new PathFigure(center + new Vector(-6, -3), [new ArcSegment(center + new Vector(-2, -7), new Size(7, 7), 0, false, SweepDirection.Clockwise, true)], false)]));
        dc.Pop();
    }

    /// <param name="flicker">Seconds; the rays change length with it. Zero holds them still.</param>
    internal static void DrawSpark(DrawingContext dc, Point at, double flicker, double size)
    {
        if (size <= 0) return;
        var rays = new StreamGeometry();
        using (var g = rays.Open())
        {
            const int count = 8;
            for (var i = 0; i < count * 2; i++)
            {
                var angle = Math.PI * i / count + flicker * 1.7;
                var reach = (i % 2 == 0 ? 6.2 + 1.6 * Math.Sin(flicker * 23 + i) : 2.6) * size;
                var p = at + new Vector(Math.Cos(angle), Math.Sin(angle)) * reach;
                if (i == 0) g.BeginFigure(p, true, true);
                else g.LineTo(p, true, true);
            }
        }
        rays.Freeze();
        dc.DrawGeometry(Ink.Orange, Ink.Pen(Ink.Iron, 1), rays);
        dc.DrawEllipse(Ink.Solid(Ember), null, at, 2.3 * size, 2.3 * size);
    }

    /// <summary>A few puffs that leave the spark, rise and thin out.</summary>
    private static void DrawSmoke(DrawingContext dc, Point spark, TimeSpan now)
    {
        const double life = 1.4;
        for (var i = 0; i < 4; i++)
        {
            var age = (now.TotalSeconds + i * life / 4) % life / life;
            var p = spark + new Vector(-3 - age * 7 + Math.Sin(i * 2.1 + age * 4) * 2, -4 - age * 12);
            var alpha = (byte)(110 * (1 - age));
            dc.DrawEllipse(Ink.Solid(Color.FromArgb(alpha, 0x9A, 0x96, 0x8C)), null, p, 1.6 + age * 3.4, 1.6 + age * 3.4);
        }
    }
}

/// <summary>A polyline that can be measured along its length.</summary>
internal sealed class CordPath
{
    private readonly Point[] _points;
    private readonly double[] _at;

    public CordPath(IReadOnlyList<Point> points)
    {
        _points = [.. points];
        _at = new double[_points.Length];
        for (var i = 1; i < _points.Length; i++) _at[i] = _at[i - 1] + (_points[i] - _points[i - 1]).Length;
    }

    public double Length => _at[^1];
    public Point End => _points[^1];

    public Point At(double distance)
    {
        var (i, share) = Find(distance);
        return _points[i] + (_points[i + 1] - _points[i]) * share;
    }

    public Vector Direction(double distance)
    {
        var (i, _) = Find(distance);
        var v = _points[i + 1] - _points[i];
        v.Normalize();
        return v;
    }

    public Geometry Segment(double from, double to)
    {
        var line = new StreamGeometry();
        using (var g = line.Open())
        {
            g.BeginFigure(At(from), false, false);
            var inside = _points.Where((_, i) => _at[i] > from && _at[i] < to).ToList();
            inside.Add(At(to));
            g.PolyLineTo(inside, true, true);
        }
        line.Freeze();
        return line;
    }

    private (int Index, double Share) Find(double distance)
    {
        distance = Math.Clamp(distance, 0, Length);
        var i = Math.Max(0, Array.BinarySearch(_at, distance) is var found && found >= 0 ? found - 1 : ~found - 1);
        i = Math.Min(i, _points.Length - 2);
        var span = _at[i + 1] - _at[i];
        return (i, span <= 0 ? 0 : (distance - _at[i]) / span);
    }
}

/// <summary>
/// The last moment of a cord, laid over whatever came after it so that nothing waits for it:
/// the spark runs into the bomb and it pops into smoke, or the spark goes out. Gone after <see cref="Length"/>.
/// </summary>
internal sealed class CordEnding : FrameworkElement
{
    public static readonly TimeSpan Length = TimeSpan.FromMilliseconds(400);
    private static readonly TimeSpan Run = TimeSpan.FromMilliseconds(90);
    private readonly double _burnt;
    private readonly DispatcherTimer _timer;

    /// <param name="burnt">How far the cord had burnt, so the ending starts where the wait stopped.</param>
    public CordEnding(CordEnd end, double burnt)
    {
        (End, _burnt) = (end, burnt);
        Width = FuseCord.CordWidth + 40;
        Height = FuseCord.CordHeight + 40;
        IsHitTestVisible = false;
        Focusable = false;
        Clock = Stopwatch.StartNew() is var watch ? () => watch.Elapsed : null!;
        _timer = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(16) };
        _timer.Tick += (_, _) =>
        {
            if (Clock() < Length)
            {
                InvalidateVisual();
                return;
            }
            _timer.Stop();
            (Parent as System.Windows.Controls.Panel)?.Children.Remove(this);
            Ended?.Invoke();
        };
        _timer.Start();
    }

    public CordEnd End { get; }
    /// <summary>Time since the result came. Tests set their own.</summary>
    internal Func<TimeSpan> Clock { get; set; }
    public event Action? Ended;

    /// <summary>Where the bomb sits inside this element.</summary>
    public static Point Bomb => FuseCord.BombCenter + new Vector(20, 20);

    protected override void OnRender(DrawingContext dc)
    {
        var t = Clock();
        if (t >= Length) return;
        dc.PushTransform(new TranslateTransform(20, 20));
        var path = FuseCord.Path();
        var bomb = FuseCord.BombCenter;
        if (End == CordEnd.Pop) Pop(dc, path, bomb, t);
        else Fizzle(dc, path, bomb, t);
        dc.Pop();
    }

    private void Pop(DrawingContext dc, CordPath path, Point bomb, TimeSpan t)
    {
        if (t < Run)
        {
            // The rest of the cord goes in one breath.
            var share = t / Run;
            var at = path.Length * (_burnt + (1 - _burnt) * share);
            FuseCord.DrawRope(dc, path, at, path.Length, ash: false);
            FuseCord.DrawBomb(dc, bomb, 1);
            FuseCord.DrawSpark(dc, path.At(at), t.TotalSeconds, 1.1);
            return;
        }
        var u = (t - Run) / (Length - Run);
        // A burst first, then smoke that spreads and thins out as the result shows through it.
        if (u < .45)
        {
            var burst = u / .45;
            FuseCord.DrawBomb(dc, bomb, 1 - burst * 2);
            FuseCord.DrawSpark(dc, bomb, 0, 1.6 + burst * 2.4);
        }
        for (var i = 0; i < 6; i++)
        {
            var angle = i * Math.PI / 3 + .4;
            var reach = 4 + u * 20;
            var r = (5 + u * 9) * (i % 2 == 0 ? 1 : .8);
            var alpha = (byte)(220 * (1 - u) * (1 - u));
            var p = bomb + new Vector(Math.Cos(angle) * reach, Math.Sin(angle) * reach * .75 - u * 6);
            dc.DrawEllipse(Ink.Solid(Color.FromArgb(alpha, 0xE9, 0xE4, 0xD8)), Ink.Pen(Ink.Solid(Color.FromArgb((byte)(alpha * .6), Ink.IronColor.R, Ink.IronColor.G, Ink.IronColor.B)), 1.2), p, r, r);
        }
    }

    private void Fizzle(DrawingContext dc, CordPath path, Point bomb, TimeSpan t)
    {
        var u = t / Length;
        var at = path.Length * _burnt;
        dc.PushOpacity(1 - u * u);
        FuseCord.DrawRope(dc, path, at, path.Length, ash: false);
        FuseCord.DrawBomb(dc, bomb, 1);
        dc.Pop();
        // The spark shrinks to grey, and one thin wisp rises from where it was.
        var spark = path.At(at);
        if (u < .5) FuseCord.DrawSpark(dc, spark, 0, 1 - u * 2);
        var grey = (byte)(150 * (1 - u));
        dc.DrawGeometry(null, Ink.Pen(Ink.Solid(Color.FromArgb(grey, 0x8A, 0x86, 0x7C)), 1.4), new PathGeometry([new PathFigure(spark, [new BezierSegment(spark + new Vector(-4, -5 - u * 6), spark + new Vector(4, -9 - u * 8), spark + new Vector(-1, -14 - u * 10), true)], false)]));
    }
}

using System.Windows;

namespace Fuse.Overlay.Island;

/// <summary>
/// One change of the island's shape, as a plan over time: the old content goes, then the shape moves, then the new content comes.
/// Content never travels with the shape. Growing, the island pulls a pixel or two up into the edge, drops, and settles past and back;
/// shrinking, its height snaps up first and its width follows, and it rests empty a moment before the new content comes.
/// </summary>
internal sealed record IslandMove(Size From, Size To, bool HasOld = true, bool Appear = false)
{
    /// <summary>How far the wind-up pulls the island up into the edge, in WPF units, and for how long.</summary>
    public const double PullUp = 2;
    public static readonly TimeSpan WindUpTime = TimeSpan.FromMilliseconds(60);
    /// <summary>How long new content takes to come in from a blur, once the shape has stopped.</summary>
    public static readonly TimeSpan FadeIn = TimeSpan.FromMilliseconds(120);
    /// <summary>The blur content leaves into and arrives from, in WPF units.</summary>
    public const double Blur = 8;

    public bool Grows => Appear || To.Width * To.Height >= From.Width * From.Height;

    /// <summary>When the old content is gone: within two frames when growing, about 70 ms when shrinking.</summary>
    public TimeSpan Out => !HasOld ? TimeSpan.Zero : Grows ? TimeSpan.FromMilliseconds(35) : TimeSpan.FromMilliseconds(70);

    /// <summary>When the shape starts to move: after the old content is gone.</summary>
    public TimeSpan ShapeStart => Out;

    /// <summary>The strong move: the drop when growing, the snap up when shrinking.</summary>
    public TimeSpan Strike => Grows ? ShapeStart + WindUpTime : ShapeStart;

    private TimeSpan HeightTime => Grows ? TimeSpan.FromMilliseconds(Appear ? 400 : 230) : TimeSpan.FromMilliseconds(130);
    private TimeSpan WidthLag => Grows ? TimeSpan.FromMilliseconds(Appear ? 40 : 20) : TimeSpan.FromMilliseconds(90);
    private TimeSpan WidthTime => Grows ? HeightTime : TimeSpan.FromMilliseconds(300);

    /// <summary>When the shape has stopped, overshoot settled.</summary>
    public TimeSpan ShapeEnd => Max(Strike + HeightTime, Strike + WidthLag + WidthTime);

    /// <summary>When new content starts to come in: as the shape stops, or after a short empty rest when shrinking.</summary>
    public TimeSpan In => ShapeEnd + (Grows ? TimeSpan.Zero : TimeSpan.FromMilliseconds(120));

    public TimeSpan End => In + FadeIn;

    /// <summary>The shape's size at a moment of the move.</summary>
    public Size ShapeAt(TimeSpan t)
    {
        var from = Appear ? new Size(To.Width * .55, 0) : From;
        double height, width;
        if (Grows)
        {
            var windUp = Fraction(t, ShapeStart, WindUpTime);
            var pulled = Math.Max(0, from.Height - PullUp * Math.Sin(windUp * Math.PI / 2));
            var drop = EaseOut(Fraction(t, Strike, HeightTime));
            height = t < Strike ? pulled : pulled + (To.Height - pulled) * drop;
            width = from.Width + (To.Width - from.Width) * Overshoot(Fraction(t, Strike + WidthLag, WidthTime));
        }
        else
        {
            height = from.Height + (To.Height - from.Height) * EaseInOut(Fraction(t, ShapeStart, HeightTime));
            width = from.Width + (To.Width - from.Width) * EaseOut(Fraction(t, ShapeStart + WidthLag, WidthTime));
        }
        return new Size(Math.Max(0, width), Math.Max(0, height));
    }

    /// <summary>How much of the old content shows, 1 to 0, and how blurred it is.</summary>
    public (double Opacity, double Blur) OldAt(TimeSpan t)
    {
        if (!HasOld || t >= Out) return (0, IslandMove.Blur);
        var u = Fraction(t, TimeSpan.Zero, Out);
        return (1 - u, IslandMove.Blur * u);
    }

    /// <summary>How much of the new content shows, 0 to 1, and how blurred it is: nothing at all until the shape has stopped.</summary>
    public (double Opacity, double Blur) NewAt(TimeSpan t)
    {
        if (t < In) return (0, IslandMove.Blur);
        var u = EaseOut(Fraction(t, In, FadeIn));
        return (u, IslandMove.Blur * (1 - u));
    }

    private static TimeSpan Max(TimeSpan a, TimeSpan b) => a > b ? a : b;

    private static double Fraction(TimeSpan t, TimeSpan start, TimeSpan length) =>
        length <= TimeSpan.Zero ? (t >= start ? 1 : 0) : Math.Clamp((t - start) / length, 0, 1);

    private static double EaseOut(double u) => 1 - Math.Pow(1 - u, 3);

    private static double EaseInOut(double u) => u < .5 ? 4 * u * u * u : 1 - Math.Pow(-2 * u + 2, 3) / 2;

    /// <summary>Out past the mark by a few percent and back: the relax of the three phases.</summary>
    private static double Overshoot(double u)
    {
        const double s = .9;
        var v = u - 1;
        return 1 + (s + 1) * v * v * v + s * v * v;
    }
}

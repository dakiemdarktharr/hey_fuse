using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>Tells a hand-drawn closed loop from an open stroke, a scribble or a click, at any size.</summary>
internal static class LassoDetector
{
    private const int MinSide = 16;
    private const double MinArea = 400;
    /// <summary>Allowed distance between the two ends, as a share of the loop's diagonal.</summary>
    private const double MaxGapRatio = 0.20;
    private const double MaxSmallGap = 12;
    private const double MinSweepDegrees = 300;
    /// <summary>Area / length². A circle is 0.080, a loop around one long line of text about 0.009, a retraced line near 0.</summary>
    private const double MinRoundness = 0.006;

    public static LassoGesture? Detect(IReadOnlyList<PixelPoint> stroke, PixelRect monitor)
    {
        foreach (var loop in Candidates([.. stroke]))
            if (IsClosedLoop(loop, out var bounds))
                return new LassoGesture(loop, bounds, monitor);
        return null;
    }

    /// <summary>The whole stroke first, then the stroke without the tails left when the user overshoots the starting point.</summary>
    private static IEnumerable<PixelPoint[]> Candidates(PixelPoint[] stroke)
    {
        if (stroke.Length < 3) yield break;
        yield return stroke;

        var lengths = new double[stroke.Length];
        for (var i = 1; i < stroke.Length; i++) lengths[i] = lengths[i - 1] + Distance(stroke[i - 1], stroke[i]);
        var headEnd = Array.FindIndex(lengths, l => l >= lengths[^1] * 0.25);
        var tailStart = Array.FindIndex(lengths, l => l >= lengths[^1] * 0.75);

        if (FindCrossing(stroke, headEnd, tailStart) is var (first, last)) yield return stroke[first..last];
        var tail = Enumerable.Range(tailStart, stroke.Length - tailStart).MinBy(i => Distance(stroke[0], stroke[i]));
        yield return stroke[..(tail + 1)];
        var head = Enumerable.Range(0, headEnd + 1).MinBy(i => Distance(stroke[^1], stroke[i]));
        yield return stroke[head..];
    }

    private static (int First, int Last)? FindCrossing(PixelPoint[] stroke, int headEnd, int tailStart)
    {
        for (var i = 0; i < headEnd; i++)
            for (var j = stroke.Length - 2; j >= Math.Max(tailStart, i + 2); j--)
                if (Cross(stroke[i], stroke[i + 1], stroke[j], stroke[j + 1]))
                    return (i + 1, j + 1);
        return null;
    }

    private static bool IsClosedLoop(PixelPoint[] loop, out PixelRect bounds)
    {
        bounds = default;
        if (loop.Length < 3) return false;
        int left = loop.Min(p => p.X), top = loop.Min(p => p.Y);
        bounds = new(left, top, loop.Max(p => p.X) - left + 1, loop.Max(p => p.Y) - top + 1);
        if (bounds.Width < MinSide || bounds.Height < MinSide) return false;

        var gap = Distance(loop[0], loop[^1]);
        if (gap > Math.Max(MaxSmallGap, double.Hypot(bounds.Width, bounds.Height) * MaxGapRatio)) return false;

        double twiceArea = 0, length = 0;
        for (var i = 0; i < loop.Length; i++)
        {
            var (a, b) = (loop[i], loop[(i + 1) % loop.Length]);
            twiceArea += (double)a.X * b.Y - (double)b.X * a.Y;
            length += Distance(a, b);
        }
        var area = Math.Abs(twiceArea) / 2;
        return area >= MinArea && area / (length * length) >= MinRoundness && SweepDegrees(loop, bounds) >= MinSweepDegrees;
    }

    /// <summary>How far the stroke travels around a point inside it. The centroid would fail for bent loops, where it can lie outside.</summary>
    private static double SweepDegrees(PixelPoint[] loop, PixelRect bounds)
    {
        var y = bounds.Y + bounds.Height / 2 + 0.5;
        var crossings = new List<(double X, int Turn)>();
        for (var i = 0; i < loop.Length; i++)
        {
            var (a, b) = (loop[i], loop[(i + 1) % loop.Length]);
            if (a.Y < y != b.Y < y) crossings.Add((a.X + (y - a.Y) * (b.X - a.X) / (b.Y - a.Y), a.Y < y ? 1 : -1));
        }
        crossings.Sort();
        // Counting turns instead of pairing crossings keeps a circle drawn twice from looking hollow.
        double x = 0, widest = -1;
        var turns = 0;
        for (var i = 0; i + 1 < crossings.Count; i++)
        {
            turns += crossings[i].Turn;
            var width = crossings[i + 1].X - crossings[i].X;
            if (turns != 0 && width > widest) (widest, x) = (width, crossings[i].X + width / 2);
        }

        double Angle(PixelPoint p) => Math.Atan2(p.Y - y, p.X - x);
        double sweep = 0;
        for (var i = 1; i < loop.Length; i++) sweep += Math.IEEERemainder(Angle(loop[i]) - Angle(loop[i - 1]), Math.Tau);
        return double.RadiansToDegrees(Math.Abs(sweep));
    }

    private static double Distance(PixelPoint a, PixelPoint b) => double.Hypot(a.X - b.X, a.Y - b.Y);

    /// <summary>Touching counts; running along the same line does not.</summary>
    private static bool Cross(PixelPoint a, PixelPoint b, PixelPoint c, PixelPoint d) => Splits(a, b, c, d) && Splits(c, d, a, b);

    private static bool Splits(PixelPoint a, PixelPoint b, PixelPoint p, PixelPoint q) =>
        Side(a, b, p) is var s && Side(a, b, q) is var t && s != t && s * t <= 0;

    private static int Side(PixelPoint a, PixelPoint b, PixelPoint p) =>
        Math.Sign((long)(b.X - a.X) * (p.Y - a.Y) - (long)(b.Y - a.Y) * (p.X - a.X));
}

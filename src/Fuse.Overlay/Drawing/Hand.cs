using System.Globalization;
using System.Text;
using System.Windows;
using System.Windows.Media;

namespace Fuse.Overlay.Drawing;

internal enum PaperShape { Cut, Round, Pill, Square, Card, Sheet, Slab, Tray, Ticket, Scrap, Bubble }

/// <summary>Which edge of a speech shape carries the tail, and whether it sits on the left.</summary>
internal readonly record struct Tail(bool Below, bool Left);

internal enum SlipKind { None, Any, Tilt, Wide }

/// <summary>One small hand error. Angle in degrees, shift in WPF units.</summary>
internal readonly record struct Slip(double Percent, double Angle, double X, double Y, double Scale)
{
    public Matrix Around(double cx, double cy)
    {
        var m = Matrix.Identity;
        m.ScaleAt(Scale, Scale, cx, cy);
        m.RotateAt(Angle, cx, cy);
        m.Translate(X, Y);
        return m;
    }
}

/// <summary>
/// The hand-made look, ported from design/toyetic/toyetic.js. The same seed always gives the same shape, so nothing jumps when redrawn.
/// Never used for pointing, marks or anything placed on the user's work.
/// </summary>
internal static class Hand
{
    public static uint Hash(string text)
    {
        unchecked
        {
            var h = 2166136261u;
            foreach (var c in text)
                // The prototype walks whole characters and takes the first half of a pair.
                if (!char.IsLowSurrogate(c)) h = (h ^ c) * 16777619u;
            h ^= h >> 15;
            h *= 2246822507u;
            return h ^ h >> 13;
        }
    }

    public static Func<double> Random(string seed)
    {
        var a = Hash(seed);
        return () =>
        {
            unchecked
            {
                a += 0x6D2B79F5u;
                var t = (a ^ a >> 15) * (1 | a);
                t = t + (t ^ t >> 7) * (61 | t) ^ t;
                return (t ^ t >> 14) / 4294967296.0;
            }
        };
    }

    private readonly record struct Corner(double X, double Y, double R);

    /// <summary>A closed outline whose sides bow slightly, as if cut by hand. SVG path data, one decimal.</summary>
    public static string CutPath(PaperShape shape, double w, double h, string seed, string bowSeed, Tail? tail = null)
    {
        var points = Outline(shape, w, h, Random(seed), tail);
        var random = Random(bowSeed);
        var d = new StringBuilder();
        for (var i = 0; i < points.Count; i++)
        {
            var p = points[i];
            Corner before = points[(i + points.Count - 1) % points.Count], after = points[(i + 1) % points.Count];
            Point enter = Toward(p, before, p.R), leave = Toward(p, after, p.R), next = Toward(after, p, after.R);
            var length = Length(next.X - leave.X, next.Y - leave.Y);
            var bow = (random() - .5) * Math.Min(6.4, length * .06);
            var mid = new Point((leave.X + next.X) / 2 - (next.Y - leave.Y) / length * bow, (leave.Y + next.Y) / 2 + (next.X - leave.X) / length * bow);
            if (i == 0) d.Append('M').Append(F(enter.X, enter.Y));
            d.Append('Q').Append(F(p.X, p.Y)).Append(' ').Append(F(leave.X, leave.Y)).Append('Q').Append(F(mid.X, mid.Y)).Append(' ').Append(F(next.X, next.Y));
        }
        return d.Append('Z').ToString();

        static double Length(double x, double y) => Math.Sqrt(x * x + y * y) is var l && l == 0 ? 1 : l;
        static Point Toward(Corner a, Corner b, double distance)
        {
            var t = Math.Min(distance / Length(b.X - a.X, b.Y - a.Y), .5);
            return new(a.X + (b.X - a.X) * t, a.Y + (b.Y - a.Y) * t);
        }
        static string F(double x, double y) => N(x) + " " + N(y);
        static string N(double v)
        {
            var rounded = Math.Round(v, 1, MidpointRounding.AwayFromZero);
            return (rounded == 0 ? 0 : rounded).ToString("0.#", CultureInfo.InvariantCulture);
        }
    }

    public static Geometry CutGeometry(PaperShape shape, double w, double h, string seed, Tail? tail = null)
    {
        var geometry = Geometry.Parse(CutPath(shape, w, h, seed, "bow" + seed, tail));
        geometry.Freeze();
        return geometry;
    }

    private static List<Corner> Outline(PaperShape shape, double w, double h, Func<double> random, Tail? tail)
    {
        double Off(double m) => (random() - .5) * 2 * m;
        double R(double v) => v * (1 + Off(.08));
        List<Corner> Box(double radius, double wander) =>
        [
            new(Off(wander), Off(wander), R(radius)), new(w + Off(wander), Off(wander), R(radius)),
            new(w + Off(wander), h + Off(wander), R(radius)), new(Off(wander), h + Off(wander), R(radius)),
        ];
        switch (shape)
        {
            case PaperShape.Cut:
                var s = Math.Min(w * .08, h * .16);
                return
                [
                    new(random() * s, h * .05 * random(), 2), new(w - s * random(), -h * .04 * random(), 2),
                    new(w - s * random() * .4, h * (1 - .07 * random()), 2), new(s * (.4 + random() * .6), h, 2),
                ];
            case PaperShape.Round: return Box(9, 1.1);
            case PaperShape.Pill: return Box(h / 2, 1);
            case PaperShape.Square: return Box(3, 1.4);
            case PaperShape.Card: return Box(24, 2.4);
            case PaperShape.Sheet: return Box(3, 3);
            case PaperShape.Slab: return [new(4, 0, 20), new(w, 5, 9), new(w - 5, h, 22), new(0, h - 4, 7)];
            case PaperShape.Tray:
                const double c = 15;
                return
                [
                    new(c, 1, 3), new(w - c, -1, 3), new(w + 1, c, 3), new(w - 1, h - c * 1.05, 3),
                    new(w - c * .95, h + 1, 3), new(c, h - 1, 3), new(1, h - c, 3), new(-1, c * 1.06, 3),
                ];
            case PaperShape.Ticket:
                const int teeth = 13;
                List<Corner> ticket = [new(0, 1, 5), new(w, -1, 5)];
                for (var i = 0; i <= teeth * 2; i++)
                {
                    var x = w - w * i / (teeth * 2) + (i % (teeth * 2) != 0 ? Off(.6) : 0);
                    ticket.Add(new(x, h - (i % 2 != 0 ? 8 + Off(.6) : 0), .8));
                }
                return ticket;
            default:
                var p = Box(shape == PaperShape.Bubble ? h * .46 : 19, 2.2);
                if (tail is not { } t) return p;
                double tip = t.Left ? w * .17 : w * .83, lean = t.Left ? -7 : 7;
                if (t.Below) p.InsertRange(3, [new(tip + 9, h, 2), new(tip + lean, h + 12, 1), new(tip - 9, h, 2)]);
                else p.InsertRange(1, [new(tip - 9, 0, 2), new(tip + lean, -12, 1), new(tip + 9, 0, 2)]);
                return p;
        }
    }

    /// <summary>
    /// One slip per element: crooked, out of line, or a little off in size. 2 to 8 %, exactly 5 % on average.
    /// Wide pieces are judged over 160 units, or a 5 % slip would look like a fall.
    /// </summary>
    public static IReadOnlyList<Slip> Slips(string key, IReadOnlyList<(SlipKind Kind, Size Size)> items)
    {
        var pick = Random(key);
        var order = items.Select((_, i) => (Rank: pick(), Index: i)).OrderBy(x => x.Rank).Select(x => x.Index).ToArray();
        var result = new Slip[items.Count];
        for (var rank = 0; rank < order.Length; rank++)
        {
            var (kind, size) = items[order[rank]];
            var percent = .02 + .06 * (rank + .5) / items.Count;
            var sign = pick() < .5 ? -1 : 1;
            double w = Math.Max(1, size.Width), h = size.Height;
            var type = kind switch { SlipKind.Tilt => 0, SlipKind.Wide => 1, _ => (int)Math.Floor(pick() * 3) };
            result[order[rank]] = type switch
            {
                0 => new(percent, sign * Math.Atan(percent * Math.Min(w, 160) / w) * 180 / Math.PI, 0, 0, 1),
                1 => new(percent, 0, (kind == SlipKind.Wide ? 1 : sign) * percent * Math.Min(w, 110), sign * percent * Math.Min(h, 40), 1),
                _ => new(percent, 0, 0, 0, 1 + sign * percent),
            };
        }
        return result;
    }
}

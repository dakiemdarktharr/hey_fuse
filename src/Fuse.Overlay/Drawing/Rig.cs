using Fuse.Contracts;

namespace Fuse.Overlay.Drawing;

internal enum TiaMotion { Still, Idle, Hop, Splat, Stretch, Thinking, Point, Confused, Talk, Wink, Startle }

/// <summary>Scale is applied first, then angle, then the shift. Shifts are in Tia's 96-unit box for the head and in WPF units for the whole figure.</summary>
internal readonly record struct Pose(double X, double Y, double Angle, double ScaleX, double ScaleY)
{
    public static readonly Pose Rest = new(0, 0, 0, 1, 1);
}

internal readonly record struct RigFrame(Pose Actor, Pose Head, double TailAngle, double CordOffset, double Mouth)
{
    public static readonly RigFrame Rest = new(Pose.Rest, Pose.Rest, 0, 0, 1);
}

/// <summary>Tia's motions from the approved prototype as plain functions of time, so a frame can be checked without waiting for it.</summary>
internal static class Rig
{
    private readonly record struct Key(double At, Pose Pose);
    private sealed record Motion(double Duration, Key[] Actor, Key[] Head, (double At, double Angle)[] Tail);

    private static Key K(double at, double x = 0, double y = 0, double angle = 0, double sx = 1, double sy = 1) => new(at, new Pose(x, y, angle, sx, sy));
    private static readonly Key[] None = [K(0), K(1)];

    private static readonly Dictionary<TiaMotion, Motion> Motions = new()
    {
        [TiaMotion.Idle] = new(2400, None, [K(0), K(.5, y: -1.6), K(1)], [(0, 0), (.58, 3), (1, 0)]),
        [TiaMotion.Hop] = new(920,
            [K(0), K(.16), K(.33, y: -22, angle: -6), K(.5, y: -38), K(.72, angle: 3), K(.86, y: -4, angle: -1), K(1)],
            [K(0), K(.16, sx: 1.22, sy: .77), K(.29, sx: .84, sy: 1.18), K(.5), K(.73, sx: 1.28, sy: .72), K(.87, sx: .95, sy: 1.06), K(1)],
            [(0, 0), (.19, 9), (.39, -18), (.63, 13), (.83, -8), (1, 0)]),
        [TiaMotion.Splat] = new(1100, None,
            [K(0), K(.18, sx: .9, sy: 1.1), K(.42, sx: 1.48, sy: .35), K(.61, sx: 1.45, sy: .38), K(.8, sx: .78, sy: 1.23), K(.91, sx: 1.08, sy: .92), K(1)],
            [(0, 0), (.47, -22), (.65, -16), (.87, 16), (1, 0)]),
        [TiaMotion.Stretch] = new(900, None,
            [K(0), K(.2, sx: 1.12, sy: .86), K(.5, sx: .72, sy: 1.28), K(.7, sx: .82, sy: 1.2), K(.88, sx: 1.08, sy: .91), K(1)],
            [(0, 0), (.57, -14), (.85, 8), (1, 0)]),
        [TiaMotion.Thinking] = new(1800, None, [K(0), K(.35, y: -2, angle: -7), K(.65, y: -2, angle: -5), K(1)], [(0, 0), (.48, 8), (1, 0)]),
        [TiaMotion.Point] = new(760,
            [K(0), K(.2, -2, 2), K(.55, 7, -6), K(.8, 5, -4), K(1)],
            [K(0), K(.2, sx: 1.1, sy: .9), K(.55, sx: .91, sy: 1.1), K(1)],
            [(0, 0), (.35, -7), (.7, 6), (1, 0)]),
        [TiaMotion.Confused] = new(1200, None, [K(0), K(.25, angle: -9), K(.52, angle: 7), K(.78, angle: -3), K(1)], [(0, 0), (.38, 6), (.64, -7), (1, 0)]),
        [TiaMotion.Talk] = new(900, None, [K(0), K(.2, sx: 1.03, sy: .97), K(.5, sx: .98, sy: 1.02), K(.8, sx: 1.03, sy: .97), K(1)], [(0, 0), (.5, 4), (1, 0)]),
        [TiaMotion.Wink] = new(1100, None, [K(0), K(.18, angle: 5, sx: 1.04, sy: .96), K(.42, y: -3, angle: -11, sx: .97, sy: 1.04), K(.72, y: -2, angle: -9), K(1)], [(0, 0), (.42, 10), (.72, 7), (1, 0)]),
        [TiaMotion.Startle] = new(1000,
            [K(0), K(.14, y: 2), K(.32, y: -26), K(.5, y: -30), K(.72), K(.84, y: -3), K(1)],
            [K(0), K(.14, sx: 1.16, sy: .82), K(.32, sx: .82, sy: 1.22), K(.5, sx: .9, sy: 1.12), K(.72, sx: 1.18, sy: .84), K(.86, sx: .97, sy: 1.03), K(1)],
            [(0, 0), (.32, -20), (.6, 12), (.85, -5), (1, 0)]),
    };

    public static TimeSpan Duration(TiaMotion motion) => TimeSpan.FromMilliseconds(motion == TiaMotion.Still ? 0 : Motions[motion].Duration);

    public static bool Loops(TiaMotion motion) => motion is TiaMotion.Idle or TiaMotion.Thinking or TiaMotion.Talk;

    /// <summary>The motion played when a mood starts.</summary>
    public static TiaMotion For(MascotMood mood) => mood switch
    {
        MascotMood.Listening => TiaMotion.Stretch,
        MascotMood.Thinking => TiaMotion.Thinking,
        MascotMood.Talking => TiaMotion.Talk,
        MascotMood.Pointing => TiaMotion.Point,
        MascotMood.Happy => TiaMotion.Hop,
        MascotMood.Confused => TiaMotion.Confused,
        MascotMood.Wink => TiaMotion.Wink,
        MascotMood.Surprised => TiaMotion.Startle,
        _ => TiaMotion.Idle,
    };

    public static RigFrame At(TiaMotion motion, TimeSpan time)
    {
        if (motion == TiaMotion.Still) return RigFrame.Rest;
        var m = Motions[motion];
        var ms = Math.Max(0, time.TotalMilliseconds);
        var t = Loops(motion) ? ms % m.Duration / m.Duration : Math.Min(1, ms / m.Duration);
        var eased = EaseInOut(t);
        return new(
            Between(m.Actor, t), Between(m.Head, eased), Between(m.Tail, eased),
            motion == TiaMotion.Thinking ? -9 * (ms % 900 / 900) : 0,
            motion == TiaMotion.Talk ? .4 + .6 * Math.Abs(ms % 420 / 210 - 1) : 1);
    }

    private static Pose Between(Key[] keys, double t)
    {
        var i = Segment(keys.Length, n => keys[n].At, t, out var p);
        Pose a = keys[i].Pose, b = keys[i + 1].Pose;
        return new(Mix(a.X, b.X, p), Mix(a.Y, b.Y, p), Mix(a.Angle, b.Angle, p), Mix(a.ScaleX, b.ScaleX, p), Mix(a.ScaleY, b.ScaleY, p));
    }

    private static double Between((double At, double Angle)[] keys, double t)
    {
        var i = Segment(keys.Length, n => keys[n].At, t, out var p);
        return Mix(keys[i].Angle, keys[i + 1].Angle, p);
    }

    private static int Segment(int count, Func<int, double> at, double t, out double within)
    {
        var i = 0;
        while (i < count - 2 && t >= at(i + 1)) i++;
        within = (t - at(i)) / (at(i + 1) - at(i));
        return i;
    }

    private static double Mix(double a, double b, double t) => a + (b - a) * t;

    /// <summary>CSS ease-in-out, cubic-bezier(.42, 0, .58, 1).</summary>
    public static double EaseInOut(double t)
    {
        if (t <= 0) return 0;
        if (t >= 1) return 1;
        double low = 0, high = 1;
        for (var i = 0; i < 20; i++)
        {
            var mid = (low + high) / 2;
            if (3 * (1 - mid) * (1 - mid) * mid * .42 + 3 * (1 - mid) * mid * mid * .58 + mid * mid * mid < t) low = mid;
            else high = mid;
        }
        return 3 * (1 - low) * low * low + low * low * low;
    }
}

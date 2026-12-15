using System.Windows.Media;

namespace Fuse.Overlay.Drawing;

/// <summary>The WCAG 2 contrast ratio, from 1 (the same) to 21 (black on white).</summary>
internal static class Contrast
{
    /// <summary>Normal text needs this much (WCAG AA).</summary>
    public const double ForText = 4.5;

    public static double Ratio(Color a, Color b)
    {
        double la = Luminance(a), lb = Luminance(b);
        return (Math.Max(la, lb) + .05) / (Math.Min(la, lb) + .05);
    }

    private static double Luminance(Color c) => .2126 * Channel(c.R) + .7152 * Channel(c.G) + .0722 * Channel(c.B);

    private static double Channel(byte value)
    {
        var v = value / 255.0;
        return v <= .04045 ? v / 12.92 : Math.Pow((v + .055) / 1.055, 2.4);
    }
}

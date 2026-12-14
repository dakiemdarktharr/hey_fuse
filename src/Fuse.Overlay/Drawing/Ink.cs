using System.Windows.Media;

namespace Fuse.Overlay.Drawing;

/// <summary>The approved palette. Cardboard, cast iron, neon orange, and mixes of the three.</summary>
internal static class Ink
{
    public static readonly Color PaperColor = Color.FromRgb(0xF4, 0xF0, 0xE6);
    public static readonly Color IronColor = Color.FromRgb(0x25, 0x24, 0x21);
    public static readonly Color OrangeColor = Color.FromRgb(0xFF, 0x5C, 0x00);
    public static readonly Color FlameCoreColor = Mix(OrangeColor, PaperColor, .50);

    public static readonly Brush Paper = Solid(PaperColor);
    public static readonly Brush Iron = Solid(IronColor);
    public static readonly Brush Orange = Solid(OrangeColor);
    public static readonly Brush FlameCore = Solid(FlameCoreColor);
    public static readonly Brush Muted = Solid(Mix(IronColor, PaperColor, .72));
    public static readonly Brush Line = Solid(Mix(IronColor, PaperColor, .24));
    public static readonly Brush Tray = Solid(Mix(PaperColor, Color.FromRgb(0xB8, 0x8A, 0x55), .86));
    public static readonly Brush Ring = Solid(Mix(PaperColor, IronColor, .70));
    public static readonly Brush SoftCast = Solid(Color.FromArgb(77, IronColor.R, IronColor.G, IronColor.B));
    public static readonly Brush Shade = Solid(Color.FromArgb(120, IronColor.R, IronColor.G, IronColor.B));
    public static readonly Brush Ground = Solid(Color.FromArgb(0x25, IronColor.R, IronColor.G, IronColor.B));

    public static readonly FontFamily Body = new("Segoe UI");
    public static readonly FontFamily Display = new("Segoe UI Black, Segoe UI");
    public static readonly FontFamily Code = new("Consolas");

    public static Color Mix(Color a, Color b, double share) => Color.FromRgb(
        (byte)Math.Round(a.R * share + b.R * (1 - share)), (byte)Math.Round(a.G * share + b.G * (1 - share)), (byte)Math.Round(a.B * share + b.B * (1 - share)));

    public static Brush Solid(Color color)
    {
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        return brush;
    }

    public static Pen Pen(Brush brush, double width, PenLineCap cap = PenLineCap.Round, DashStyle? dash = null)
    {
        var pen = new Pen(brush, width) { StartLineCap = cap, EndLineCap = cap, DashCap = PenLineCap.Flat, LineJoin = PenLineJoin.Round };
        if (dash is not null) pen.DashStyle = dash;
        pen.Freeze();
        return pen;
    }

    /// <summary>WCAG contrast ratio between two opaque colors.</summary>
    public static double Contrast(Color a, Color b)
    {
        double x = Luminance(a), y = Luminance(b);
        return (Math.Max(x, y) + .05) / (Math.Min(x, y) + .05);

        static double Luminance(Color c) => .2126 * Linear(c.R) + .7152 * Linear(c.G) + .0722 * Linear(c.B);
        static double Linear(byte v) => v / 255.0 is var s && s <= .04045 ? s / 12.92 : Math.Pow((s + .055) / 1.055, 2.4);
    }
}

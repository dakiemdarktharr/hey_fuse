using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Island;

/// <summary>
/// The four screen edges as one: every shape is worked out as if it hung from the top edge, its width running along the edge and its
/// height away from it, and turned to the edge it is on.
/// </summary>
internal static class Edges
{
    public static bool IsSide(this ScreenEdge edge) => edge is ScreenEdge.Left or ScreenEdge.Right;

    /// <summary>A size as it is on the screen, given along and away from the edge, or the other way round.</summary>
    public static Size Turn(this ScreenEdge edge, Size size) => edge.IsSide() ? new(size.Height, size.Width) : size;

    /// <summary>From a shape hung from the top edge to the same shape on this edge. The size is as on the screen.</summary>
    public static Matrix From(this ScreenEdge edge, double width, double height) => edge switch
    {
        ScreenEdge.Bottom => new(1, 0, 0, -1, 0, height),
        ScreenEdge.Left => new(0, 1, 1, 0, 0, 0),
        ScreenEdge.Right => new(0, 1, -1, 0, width, 0),
        _ => Matrix.Identity,
    };
}

/// <summary>
/// The island's black shape, grown out of the top edge of the screen: a flat top flush with the edge, its two top corners flaring
/// outwards in a small concave curve so it comes out of the bezel, and rounded bottom corners that round more as it grows. Its rim of
/// light runs down the sides and along the bottom, and fades out towards the edge.
/// </summary>
internal sealed class Notch : Decorator
{
    /// <summary>How far each shoulder flares out past the shape's sides, in WPF units.</summary>
    public const double Shoulder = 8;
    /// <summary>The bottom corners' rounding: compact, and on a tall card.</summary>
    public const double CompactRadius = 12, CardRadius = 24;
    /// <summary>How far down the rim takes to fade in from the edge.</summary>
    private const double RimFade = 16;

    /// <summary>The bottom corners' rounding for a shape this size: it grows with the height, from compact to a card's.</summary>
    public static double Radius(double width, double height) =>
        Math.Max(0, Math.Min(Math.Clamp(CompactRadius + (height - 34) * .4, CompactRadius, CardRadius), Math.Min(width / 2, height - ShoulderFor(height))));

    /// <summary>A shoulder no taller than a third of a shape that is still dropping out of the edge.</summary>
    public static double ShoulderFor(double height) => Math.Min(Shoulder, height / 3);

    /// <summary>
    /// The outline, from the top edge at <c>-shoulder</c> round to <c>width + shoulder</c>, in the shape's own units: (0, 0) is where
    /// the edge meets its left side.
    /// </summary>
    public static Geometry Outline(double width, double height)
    {
        var geometry = new StreamGeometry();
        if (width <= 0 || height <= 0)
        {
            geometry.Freeze();
            return geometry;
        }
        var s = ShoulderFor(height);
        var r = Radius(width, height);
        using (var g = geometry.Open())
        {
            g.BeginFigure(new Point(-s, 0), true, true);
            // The concave shoulder: a quarter circle centred out beside the shape, so the side meets the edge in a fillet.
            g.ArcTo(new Point(0, s), new Size(s, s), 0, false, SweepDirection.Clockwise, true, true);
            g.LineTo(new Point(0, height - r), true, true);
            g.ArcTo(new Point(r, height), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            g.LineTo(new Point(width - r, height), true, true);
            g.ArcTo(new Point(width, height - r), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            g.LineTo(new Point(width, s), true, true);
            g.ArcTo(new Point(width + s, 0), new Size(s, s), 0, false, SweepDirection.Clockwise, true, true);
        }
        geometry.Freeze();
        return geometry;
    }

    /// <summary>The rim: the shape's sides and bottom, without its top along the edge.</summary>
    internal static Geometry Rim(double width, double height)
    {
        var geometry = new StreamGeometry();
        var s = ShoulderFor(height);
        var r = Radius(width, height);
        using (var g = geometry.Open())
        {
            g.BeginFigure(new Point(-s, 0), false, false);
            g.ArcTo(new Point(0, s), new Size(s, s), 0, false, SweepDirection.Clockwise, true, true);
            g.LineTo(new Point(0, height - r), true, true);
            g.ArcTo(new Point(r, height), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            g.LineTo(new Point(width - r, height), true, true);
            g.ArcTo(new Point(width, height - r), new Size(r, r), 0, false, SweepDirection.Counterclockwise, true, true);
            g.LineTo(new Point(width, s), true, true);
            g.ArcTo(new Point(width + s, 0), new Size(s, s), 0, false, SweepDirection.Clockwise, true, true);
        }
        geometry.Freeze();
        return geometry;
    }

    /// <summary>The outline on any edge, in the shape's own units; the size is as on the screen.</summary>
    public static Geometry Outline(double width, double height, ScreenEdge edge) => On(edge, width, height, Outline);

    internal static Geometry Rim(double width, double height, ScreenEdge edge) => On(edge, width, height, Rim);

    private static Geometry On(ScreenEdge edge, double width, double height, Func<double, double, Geometry> draw)
    {
        var turned = edge.Turn(new Size(width, height));
        var geometry = draw(turned.Width, turned.Height);
        if (edge == ScreenEdge.Top) return geometry;
        geometry = geometry.Clone();
        geometry.Transform = new MatrixTransform(edge.From(width, height));
        geometry.Freeze();
        return geometry;
    }

    /// <summary>The edge of the screen it grows out of.</summary>
    public ScreenEdge Edge
    {
        get;
        set
        {
            if (value == field) return;
            field = value;
            InvalidateVisual();
        }
    }

    private static readonly Brush RimFading = Fading();

    private static Brush Fading()
    {
        var rim = ((SolidColorBrush)Ink.Rim).Color;
        var brush = new LinearGradientBrush
        {
            MappingMode = BrushMappingMode.Absolute,
            StartPoint = new Point(0, 0),
            EndPoint = new Point(0, RimFade),
            GradientStops = { new GradientStop(Color.FromArgb(0, rim.R, rim.G, rim.B), 0), new GradientStop(rim, 1) },
        };
        brush.Freeze();
        return brush;
    }

    protected override void OnRender(DrawingContext dc)
    {
        var (width, height) = (ActualWidth, ActualHeight);
        if (width < 1 || height < 1) return;
        // Drawn as if on the top edge and turned, so the rim fades towards whichever edge it is on.
        dc.PushTransform(new MatrixTransform(Edge.From(width, height)));
        var turned = Edge.Turn(new Size(width, height));
        dc.DrawGeometry(Ink.Iron, null, Outline(turned.Width, turned.Height));
        dc.DrawGeometry(null, new Pen(RimFading, 1), Rim(turned.Width - .5, turned.Height - .5));
        dc.Pop();
    }

    protected override void OnRenderSizeChanged(SizeChangedInfo info)
    {
        base.OnRenderSizeChanged(info);
        InvalidateVisual();
    }
}

using System.Windows;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay;

/// <param name="Bounds">Physical pixels.</param>
/// <param name="Work">Bounds without the taskbar.</param>
/// <param name="Scale">Physical pixels per WPF unit: 1.25 at 125 %.</param>
internal sealed record MonitorArea(PixelRect Bounds, PixelRect Work, double Scale);

internal enum PanelSide { Above, Below, Beside }

/// <param name="Bounds">Where the paper itself goes, without its shadow.</param>
/// <param name="Room">The tallest the panel may become on this side.</param>
internal readonly record struct PanelPlace(PixelRect Bounds, PanelSide Side, bool TiaOnLeft, int Room);

/// <summary>Where things go. Pure arithmetic in physical pixels, so every corner and scale can be tested.</summary>
internal static class Placement
{
    /// <summary>Gaps in WPF units, as in the prototype.</summary>
    private const double Gap = 12, Edge = 12;

    public static MonitorArea MonitorAt(IReadOnlyList<MonitorArea> monitors, PixelPoint point)
    {
        if (monitors.Count == 0) throw new InvalidOperationException("Windows reports no monitor.");
        return monitors.FirstOrDefault(m => m.Bounds.Contains(point)) ?? monitors.MinBy(m => Distance(m.Bounds, point))!;
    }

    /// <summary>The main display: the one that holds the desktop's origin. Windows lists monitors in no particular order.</summary>
    public static MonitorArea Primary(IReadOnlyList<MonitorArea> monitors) => MonitorAt(monitors, new(0, 0));

    /// <summary>Above Tia if it fits, then below, then beside, so a panel never covers her. Stays off <paramref name="keepClear"/> when one of those does.</summary>
    /// <param name="panel">WPF units.</param>
    /// <param name="centred">Hung from the island at the top: centred under it rather than lined up with one of its edges.</param>
    public static PanelPlace Panel(PixelRect tia, Size panel, MonitorArea monitor, PixelRect? keepClear = null, bool centred = false)
    {
        // Rounded up: half a pixel too little and WPF cuts the paper off at its edge.
        int gap = Px(Gap, monitor), edge = Px(Edge, monitor), w = (int)Math.Ceiling(panel.Width * monitor.Scale - 1e-6), h = (int)Math.Ceiling(panel.Height * monitor.Scale - 1e-6);
        var work = monitor.Work;
        int left = work.X + edge, top = work.Y + edge, right = work.X + work.Width - edge, bottom = work.Y + work.Height - edge;
        var onLeft = tia.Center.X < work.Center.X;
        var x = Fit(centred ? tia.Center.X - w / 2 : onLeft ? tia.X : tia.X + tia.Width - w, left, right - w);

        int roomAbove = tia.Y - gap - top, roomBelow = bottom - (tia.Y + tia.Height + gap);
        int above = Math.Clamp(h, 1, Math.Max(1, roomAbove)), below = Math.Clamp(h, 1, Math.Max(1, roomBelow)), beside = Math.Min(h, bottom - top);
        PanelPlace[] places =
        [
            new(new(x, tia.Y - gap - above, w, above), PanelSide.Above, onLeft, roomAbove),
            new(new(x, tia.Y + tia.Height + gap, w, below), PanelSide.Below, onLeft, roomBelow),
            new(new(Fit(onLeft ? tia.X + tia.Width + gap : tia.X - gap - w, left, right - w), Fit(tia.Center.Y - beside / 2, top, bottom - beside), w, beside), PanelSide.Beside, onLeft, bottom - top),
        ];
        var fitting = places.Where(p => p.Room >= h && !Overlap(p.Bounds, tia)).ToArray();
        // Nothing fits whole: take the roomier side and let the panel scroll.
        if (fitting.Length == 0) return roomAbove >= roomBelow ? places[0] : places[1];
        if (keepClear is { } clear)
            foreach (var place in fitting)
                if (!Overlap(place.Bounds, clear)) return place;
        return fitting[0];
    }

    /// <summary>Beside the cursor, flipped at the screen edge so she never hides what it points at.</summary>
    public static PixelPoint BesideCursor(PixelPoint cursor, MonitorArea monitor)
    {
        int w = Px(TiaView.BodyWidth, monitor), h = Px(TiaView.BodyHeight, monitor), dx = Px(18, monitor), dy = Px(16, monitor);
        var work = monitor.Work;
        var x = cursor.X + dx + w <= work.X + work.Width ? cursor.X + dx : cursor.X - dx - w;
        var y = cursor.Y + dy + h <= work.Y + work.Height ? cursor.Y + dy : cursor.Y - dy - h;
        return KeepTia(new(x, y), monitor);
    }

    public static PixelPoint KeepTia(PixelPoint at, MonitorArea monitor)
    {
        int w = Px(TiaView.BodyWidth, monitor), h = Px(TiaView.BodyHeight, monitor), edge = Px(8, monitor);
        var work = monitor.Work;
        return new(Fit(at.X, work.X + edge, work.X + work.Width - edge - w), Fit(at.Y, work.Y + edge, work.Y + work.Height - edge - h));
    }

    public static PixelRect TiaBody(PixelPoint at, MonitorArea monitor) => new(at.X, at.Y, Px(TiaView.BodyWidth, monitor), Px(TiaView.BodyHeight, monitor));

    /// <summary>A spot where Tia and a panel of this size both stay off the circled region, or where she already is when there is none.</summary>
    public static PixelPoint BesideRegion(PixelRect region, Size panel, PixelPoint now, MonitorArea monitor)
    {
        int gap = Px(Gap, monitor), w = Px(TiaView.BodyWidth, monitor), h = Px(TiaView.BodyHeight, monitor);
        var work = monitor.Work;
        int right = region.X + region.Width + gap, left = region.X - gap - w, below = region.Y + region.Height + gap, above = region.Y - gap - h;
        int bottomAligned = region.Y + region.Height - h, farRight = work.X + work.Width, farBottom = work.Y + work.Height;
        PixelPoint[] spots =
        [
            now,
            new(right, bottomAligned), new(left, bottomAligned), new(right, region.Y), new(left, region.Y),
            new(region.X + region.Width - w, below), new(region.X, below), new(region.X + region.Width - w, above), new(region.X, above),
            // The far edge leaves room for a wide panel between her and the region.
            new(farRight, bottomAligned), new(work.X, bottomAligned), new(farRight, farBottom), new(work.X, farBottom),
        ];
        foreach (var spot in spots)
        {
            var kept = KeepTia(spot, monitor);
            var body = TiaBody(kept, monitor);
            var place = Panel(body, panel, monitor, region);
            if (!Overlap(body, region) && !Overlap(place.Bounds, region) && !Overlap(place.Bounds, body)) return kept;
        }
        return KeepTia(now, monitor);
    }

    /// <summary>Puts Tia so her tip touches the edge of the target without covering it.</summary>
    public static (PixelPoint Tia, PointDirection Direction) Pointing(PixelRect target, MonitorArea monitor)
    {
        // Clears the ring drawn around the target.
        var gap = Px(9, monitor);
        int under = target.Y + target.Height + gap, over = target.Y - gap;
        (PointDirection, PixelPoint)[] ways =
        [
            (PointDirection.UpRight, new(target.Center.X, under)), (PointDirection.UpLeft, new(target.Center.X, under)),
            (PointDirection.DownRight, new(target.Center.X, over)), (PointDirection.DownLeft, new(target.Center.X, over)),
            // Full-height targets leave no room above or below.
            (PointDirection.UpRight, new(target.X - gap, target.Center.Y)), (PointDirection.UpLeft, new(target.X + target.Width + gap, target.Center.Y)),
        ];
        foreach (var (direction, tip) in ways)
        {
            var at = FromTip(tip, direction);
            if (KeepTia(at, monitor) == at) return (at, direction);
        }
        // The target fills the screen: point at its middle from inside.
        return (KeepTia(FromTip(target.Center, PointDirection.UpRight), monitor), PointDirection.UpRight);

        PixelPoint FromTip(PixelPoint tip, PointDirection direction)
        {
            var offset = TiaView.TipOffset(direction);
            return new(tip.X - Px(offset.X, monitor), tip.Y - Px(offset.Y, monitor));
        }
    }

    /// <summary>A label next to its target: above, below, right, left; always on the monitor, off the target and off other labels when possible.</summary>
    /// <param name="others">What other marks point at: kept clear when there is room, so a label never hides the thing another mark is about.</param>
    public static PixelRect Label(PixelRect target, int width, int height, MonitorArea monitor, IReadOnlyList<PixelRect> taken, IReadOnlyList<PixelRect>? others = null)
    {
        var gap = Px(6, monitor);
        var area = monitor.Bounds;
        int over = target.Y - gap - height, under = target.Y + target.Height + gap, endAligned = target.X + target.Width - width;
        PixelRect[] spots =
        [
            new(target.X, over, width, height), new(target.X, under, width, height), new(endAligned, over, width, height), new(endAligned, under, width, height),
            new(target.X + target.Width + gap, target.Y, width, height), new(target.X - gap - width, target.Y, width, height),
            // One row further out, for a second label in a corner.
            new(target.X, over - height - gap, width, height), new(target.X, under + height + gap, width, height),
        ];
        PixelRect Keep(PixelRect r) => r with { X = Fit(r.X, area.X, area.X + area.Width - width), Y = Fit(r.Y, area.Y, area.Y + area.Height - height) };
        foreach (var avoidOthers in new[] { true, false })
            foreach (var spot in spots)
            {
                var kept = Keep(spot);
                if (!Overlap(kept, target) && !taken.Any(t => Overlap(t, kept)) && !(avoidOthers && others is not null && others.Any(o => Overlap(o, kept)))) return kept;
            }
        // Crowded: still never on its own target, if any spot allows it.
        return spots.Select(Keep).FirstOrDefault(s => !Overlap(s, target), Keep(spots[0]));
    }

    /// <summary>Image pixels of a capture to screen pixels, right and bottom edges included.</summary>
    public static PixelRect ToScreen(Screenshot source, PixelRect image)
    {
        double sx = (double)source.ScreenBounds.Width / source.Width, sy = (double)source.ScreenBounds.Height / source.Height;
        int left = (int)Math.Round(image.X * sx), top = (int)Math.Round(image.Y * sy);
        int right = (int)Math.Round((image.X + image.Width) * sx), bottom = (int)Math.Round((image.Y + image.Height) * sy);
        return new(source.ScreenBounds.X + left, source.ScreenBounds.Y + top, right - left, bottom - top);
    }

    public static bool Overlap(PixelRect a, PixelRect b) => a.X < b.X + b.Width && b.X < a.X + a.Width && a.Y < b.Y + b.Height && b.Y < a.Y + a.Height;

    public static int Px(double units, MonitorArea monitor) => (int)Math.Round(units * monitor.Scale);

    public static int Fit(int value, int low, int high) => high < low ? low : Math.Clamp(value, low, high);

    private static long Distance(PixelRect r, PixelPoint p)
    {
        long dx = Math.Max(0, Math.Max(r.X - p.X, p.X - (r.X + r.Width - 1))), dy = Math.Max(0, Math.Max(r.Y - p.Y, p.Y - (r.Y + r.Height - 1)));
        return dx * dx + dy * dy;
    }
}

using System.Windows;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Offscreen;

namespace Fuse.Overlay.Tests;

public class PlacementTests
{
    public static TheoryData<int, int, double, int, int> Monitors => new()
    {
        { 1920, 1200, 1, 0, 0 }, { 1920, 1200, 1.25, 0, 0 }, { 2560, 1440, 1.5, 1920, -200 }, { 1920, 1080, 1, -1920, 120 }, { 1366, 768, 1, 0, -768 }, { 3840, 2160, 2, -3840, 0 },
    };

    private static MonitorArea Area((int W, int H, double Scale, int X, int Y) m) => OffscreenStage.Screen(m.W, m.H, m.Scale, m.X, m.Y);

    private static bool Inside(PixelRect inner, PixelRect outer) =>
        inner.X >= outer.X && inner.Y >= outer.Y && inner.X + inner.Width <= outer.X + outer.Width && inner.Y + inner.Height <= outer.Y + outer.Height;

    [Theory, MemberData(nameof(Monitors))]
    public void A_panel_stays_on_screen_and_off_Tia_wherever_she_is(int w, int h, double scale, int x, int y)
    {
        var monitor = Area((w, h, scale, x, y));
        foreach (var panel in new Size[] { new(200, 60), new(300, 230), new(300, 420) })
            for (var fx = 0.0; fx <= 1; fx += .125)
                for (var fy = 0.0; fy <= 1; fy += .125)
                {
                    var at = Placement.KeepTia(new(x + (int)(w * fx), y + (int)(h * fy)), monitor);
                    var tia = Placement.TiaBody(at, monitor);
                    Assert.True(Inside(tia, monitor.Work));
                    var place = Placement.Panel(tia, panel, monitor);
                    Assert.True(Inside(place.Bounds, monitor.Work), $"{place} on {monitor}");
                    Assert.False(Placement.Overlap(place.Bounds, tia), $"{place} covers Tia at {tia}");
                }
    }

    [Fact]
    public void A_panel_taller_than_the_screen_keeps_to_the_roomier_side_and_scrolls()
    {
        var monitor = OffscreenStage.Screen(1366, 768);
        var tia = Placement.TiaBody(new(600, 600), monitor);
        var place = Placement.Panel(tia, new Size(300, 5000), monitor);
        Assert.Equal(PanelSide.Above, place.Side);
        Assert.Equal(place.Room, place.Bounds.Height);
        Assert.True(Inside(place.Bounds, monitor.Work));
    }

    [Theory, MemberData(nameof(Monitors))]
    public void The_pointing_tip_touches_the_target_and_Tia_stays_off_it(int w, int h, double scale, int x, int y)
    {
        var monitor = Area((w, h, scale, x, y));
        int bw = (int)(90 * scale), bh = (int)(32 * scale);
        foreach (var target in new PixelRect[]
        {
            new(x + 4, y + 4, bw, bh), new(x + w - bw - 4, y + 4, bw, bh), new(x + 4, y + h - bh - 60, bw, bh), new(x + w - bw - 4, y + h - bh - 60, bw, bh),
            new(x + w / 2, y + h / 2, bw, bh), new(x + w / 2, y, bw, h),
        })
        {
            var (at, direction) = Placement.Pointing(target, monitor);
            var tia = Placement.TiaBody(at, monitor);
            Assert.True(Inside(tia, monitor.Work));
            var offset = TiaView.TipOffset(direction);
            double tipX = at.X + offset.X * scale, tipY = at.Y + offset.Y * scale;
            var dx = Math.Max(0, Math.Max(target.X - tipX, tipX - (target.X + target.Width)));
            var dy = Math.Max(0, Math.Max(target.Y - tipY, tipY - (target.Y + target.Height)));
            Assert.True(Math.Sqrt(dx * dx + dy * dy) <= 12 * scale, $"The tip is {dx:0},{dy:0} away from {target} ({direction}).");
            Assert.True(dx > 0 || dy > 0, "The tip covers the target.");
        }
    }

    [Theory, MemberData(nameof(Monitors))]
    public void Labels_in_the_corners_stay_on_screen_and_off_their_target(int w, int h, double scale, int x, int y)
    {
        var monitor = Area((w, h, scale, x, y));
        foreach (var target in new PixelRect[] { new(x, y, 40, 20), new(x + w - 40, y, 40, 20), new(x, y + h - 20, 40, 20), new(x + w - 40, y + h - 20, 40, 20) })
        {
            var label = Placement.Label(target, 220, 30, monitor, []);
            Assert.True(Inside(label, monitor.Bounds));
            Assert.False(Placement.Overlap(label, target));
            Assert.False(Placement.Overlap(label, Placement.Label(target, 220, 30, monitor, [label])));
        }
    }

    [Theory, MemberData(nameof(Monitors))]
    public void The_review_opens_beside_the_circled_region(int w, int h, double scale, int x, int y)
    {
        var monitor = Area((w, h, scale, x, y));
        foreach (var region in new PixelRect[] { new(x + w / 4, y + h / 4, w / 3, h / 3), new(x + w / 2, y + h / 2, w / 2, h / 3), new(x, y, w / 2, h / 2) })
        {
            var at = Placement.BesideRegion(region, new Size(300, 300), new(region.Center.X, region.Center.Y), monitor);
            var tia = Placement.TiaBody(at, monitor);
            var panel = Placement.Panel(tia, new Size(300, 300), monitor, region).Bounds;
            Assert.False(Placement.Overlap(tia, region));
            Assert.False(Placement.Overlap(panel, region));
            Assert.False(Placement.Overlap(panel, tia));
        }
    }

    [Fact]
    public void Tia_keeps_off_the_cursor_in_every_corner()
    {
        var monitor = OffscreenStage.Screen(1920, 1080, 1.25, -1920, 0);
        foreach (var cursor in new PixelPoint[] { new(-1920, 0), new(-1, 0), new(-1920, 1079), new(-1, 1079), new(-900, 500) })
        {
            var body = Placement.TiaBody(Placement.BesideCursor(cursor, monitor), monitor);
            Assert.True(Inside(body, monitor.Work));
            Assert.False(body.Contains(cursor));
        }
    }

    [Fact]
    public void Image_pixels_map_to_the_screen_they_were_captured_from()
    {
        // A 4K monitor left of and above the primary one, captured at two thirds size.
        var shot = new Screenshot([], 2576, 1449, new(-3840, -300, 3840, 2160));
        Assert.Equal(new PixelRect(-3840, -300, 3840, 2160), Placement.ToScreen(shot, new(0, 0, 2576, 1449)));
        var half = Placement.ToScreen(shot, new(1288, 0, 1288, 1449));
        Assert.Equal(-1920, half.X);
        Assert.Equal(0, half.X + half.Width);
    }

    [Fact]
    public void A_point_between_monitors_belongs_to_the_nearest_one()
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1, -1920, 0), right = OffscreenStage.Screen(1920, 1200, 1.5);
        Assert.Same(left, Placement.MonitorAt([left, right], new(-500, 1150)));
        Assert.Same(right, Placement.MonitorAt([left, right], new(0, 0)));
    }
}

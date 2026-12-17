using Fuse.Contracts;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;

namespace Fuse.Overlay.Tests;

public partial class OverlayTests
{
    [Fact]
    public Task A_guide_target_under_the_island_sends_it_to_the_nearer_side_until_the_step_ends() => OnUi(async desk =>
    {
        var layer = desk.Overlay.Layer;
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Bấm công cụ Text");
        await Ui.Settle();
        var home = layer.TiaBody;
        var monitor = layer.Monitor;
        PixelRect Island() => layer.IslandAtHome with { X = layer.IslandAtHome.X + layer.TiaBody.X - home.X };

        // A target well clear of the island: it stays home.
        await desk.Overlay.PointAtAsync(new(home.X, 600, 40, 40), "Bấm công cụ Text");
        await Ui.Settle();
        Assert.Equal(home, layer.TiaBody);

        // A toolbar button right under it, a little right of its middle: it goes left, just far enough.
        var target = new PixelRect(home.Center.X + 10, home.Y + 30, 40, 30);
        await desk.Overlay.PointAtAsync(target, "Bấm công cụ Text");
        await Ui.Settle();
        var spare = Placement.Px(12, monitor);
        Assert.True(layer.TiaBody.X < home.X);
        Assert.Equal(target.X - spare, Island().X + Island().Width);
        Assert.Equal(home.Y, layer.TiaBody.Y);
        // The step hangs on the island where it went.
        Assert.False(Placement.Overlap(desk.Overlay.Host.Placed.Bounds, target));

        // The next question brings it home.
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.Equal(home, layer.TiaBody);
    });

    [Fact]
    public Task With_motion_the_island_slides_aside_and_back_over_a_moment() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        var layer = desk.Overlay.Layer;
        desk.Overlay.BeginReply();
        await Ui.Settle();
        var home = layer.TiaBody;
        desk.Stage.MotionEnabled = true;
        _ = desk.Overlay.PointAtAsync(new(home.Center.X + 10, home.Y + 30, 40, 30), "Bấm công cụ Text");
        await Ui.Settle();
        // Not there at once; there within the longest slide.
        Assert.True(layer.TiaBody.X > home.X - 20);
        await Task.Delay(900);
        await Ui.Settle();
        var aside = layer.TiaBody.X;
        Assert.True(aside < home.X - 100);
        desk.Overlay.BeginReply();
        await Task.Delay(900);
        await Ui.Settle();
        Assert.Equal(home, layer.TiaBody);
    });

    [Fact]
    public void The_island_steps_to_the_nearer_side_that_keeps_it_on_screen()
    {
        var monitor = new MonitorArea(new(0, 0, 1000, 600), new(0, 0, 1000, 560), 1.0);
        var island = new PixelRect(330, 10, 340, 52);
        Assert.Equal(0, ScreenLayer.Aside(island, new(500, 200, 40, 40), monitor));
        // Right of the middle: left is nearer.
        Assert.Equal(520 - 12 - 670, ScreenLayer.Aside(island, new(520, 40, 40, 30), monitor));
        // Left of the middle: right is nearer.
        Assert.Equal(460 + 12 - 330, ScreenLayer.Aside(island, new(420, 40, 40, 30), monitor));
        // The nearer side would leave the screen, so the other one.
        Assert.Equal(352 - 100, ScreenLayer.Aside(island with { X = 100 }, new(300, 40, 40, 30), monitor));
        // Neither fits: it stays.
        Assert.Equal(0, ScreenLayer.Aside(island, new(20, 40, 960, 30), monitor));
    }

    [Fact]
    public void A_slide_pulls_back_strikes_past_the_end_and_settles()
    {
        Assert.Equal(0, ScreenLayer.Along(0), 6);
        Assert.Equal(-.04, ScreenLayer.Along(.2), 6);
        Assert.Equal(1.035, ScreenLayer.Along(.62), 6);
        Assert.Equal(1, ScreenLayer.Along(1), 6);
        Assert.InRange(ScreenLayer.Along(.1), -.04, 0);
        Assert.InRange(ScreenLayer.Along(.8), 1, 1.035);
    }
}

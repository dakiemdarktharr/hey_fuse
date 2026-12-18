using System.Windows.Input;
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
        // There within the longest slide.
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
    public Task A_menu_key_another_app_owns_is_said_once_in_the_menu_and_always_logged() => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        var notes = new List<string>();
        desk.Overlay.Noted += notes.Add;
        desk.Stage.TakenElsewhere.Add((Key.D2, ModifierKeys.None));
        desk.ClickTia();
        await Ui.Settle();
        Assert.Equal("Phím 2 đang bị ứng dụng khác dùng; bấm vào đảo để chọn.", island.Note);
        Assert.Equal(IslandView.MenuSize.Height + 22, island.Shape.Height);
        Assert.Contains(notes, n => n.Contains("Menu key 2 is registered by another app"));
        // Put away with the menu; not said again, but still logged.
        desk.Stage.Borrowed(Key.Escape)!();
        await Ui.Settle();
        Assert.Null(island.Note);
        desk.ClickTia();
        await Ui.Settle();
        Assert.Null(island.Note);
        Assert.Equal(IslandView.MenuSize, island.Shape);
        Assert.Equal(2, notes.Count(n => n.Contains("Menu key 2 ")));
        desk.Stage.Borrowed(Key.Escape)!();
        await Ui.Settle();

        // While the keys are held, the line names the whole combination.
        desk.Stage.TakenElsewhere.Add((Key.C, ModifierKeys.Control | ModifierKeys.Windows | ModifierKeys.Alt));
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal("Phím Ctrl+Win+Alt+C đang bị ứng dụng khác dùng; bấm vào đảo để chọn.", island.Note);
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Null(island.Note);
        Assert.Equal("Num 1", FuseOverlay.KeyName(Key.NumPad1, ModifierKeys.None));
    });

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

public partial class OverlayTests
{
    /// <summary>Calls the island's pointer check the way the pill's enter, leave and its timer do, for a while, counting each change of the peek.</summary>
    private static async Task<int> Toggles(IslandView island, int forMs)
    {
        var (changes, was) = (0, island.IsHovered);
        for (var waited = 0; waited < forMs; waited += 10)
        {
            island.Sense();
            await Task.Delay(10);
            if (island.IsHovered == was) continue;
            changes++;
            was = island.IsHovered;
        }
        return changes;
    }

    [Fact]
    public Task A_pointer_resting_at_the_pills_edge_opens_the_peek_once_and_it_stays() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        await Ui.Settle();
        var island = desk.Overlay.Layer.Island;
        island.MotionEnabled = true;
        // Just inside the resting pill's right end: the wind-up shrinks the pill past this point before it grows.
        var right = (IslandView.SurfaceWidth + IslandView.IdleSize.Width) / 2;
        var at = new System.Windows.Point(right - 2, IslandView.Top + IslandView.IdleSize.Height / 2);
        island.Pointer = () => at;
        Assert.Equal(1, await Toggles(island, 1500));
        Assert.True(island.IsHovered);

        // Off the peek's end but inside the margin: it stays open.
        at = new((IslandView.SurfaceWidth + IslandView.HoverSize.Width) / 2 + IslandView.LeaveMargin - 2, at.Y);
        Assert.Equal(0, await Toggles(island, 400));

        // A moment outside, shorter than the wait, and back: still open.
        at = new(at.X + 60, at.Y);
        island.Sense();
        await Task.Delay(40);
        at = new(right - 2, at.Y);
        Assert.Equal(0, await Toggles(island, 300));

        // Gone for good: it closes once, and does not open again while the pointer stays away.
        at = new(at.X + 200, at.Y);
        Assert.Equal(1, await Toggles(island, 1200));
        Assert.False(island.IsHovered);
    });

    [Fact]
    public Task Over_the_peek_but_beside_the_resting_pill_the_pointer_does_not_open_it() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        await Ui.Settle();
        var island = desk.Overlay.Layer.Island;
        var right = (IslandView.SurfaceWidth + IslandView.IdleSize.Width) / 2;
        island.Pointer = () => new System.Windows.Point(right + 20, IslandView.Top + 10);
        Assert.Equal(0, await Toggles(island, 200));
        Assert.False(island.IsHovered);
    });

    [Fact]
    public Task The_island_reads_the_pointer_in_its_own_units() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        await Ui.Settle();
        desk.Overlay.Layer.FollowPointer();
        var body = desk.Overlay.Layer.TiaBody;
        desk.Stage.Cursor = new(body.Center.X, body.Center.Y);
        var at = desk.Overlay.Layer.Island.Pointer()!.Value;
        Assert.Equal(IslandView.SurfaceWidth / 2, at.X, 1);
        Assert.Equal(IslandView.Top + IslandView.IdleSize.Height / 2, at.Y, 1);
    });
}

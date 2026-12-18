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
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal("Phím 2 đang bị ứng dụng khác dùng; bấm vào đảo để chọn.", island.Note);
        Assert.Equal(IslandView.MenuSize.Height + 22, island.Shape.Height);
        Assert.Contains(notes, n => n.Contains("Menu key 2 is registered by another app"));
        // Put away with the menu; not said again, but still logged.
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Null(island.Note);
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Null(island.Note);
        Assert.Equal(IslandView.MenuSize, island.Shape);
        Assert.Equal(2, notes.Count(n => n.Contains("Menu key 2 ")));
        desk.Overlay.SetCursorGlow(false);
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
    public Task A_menu_opened_by_a_click_leaves_every_key_to_the_users_app() => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        desk.ClickTia();
        await Ui.Settle();
        Assert.Equal(IslandState.Menu, island.State);
        foreach (var key in new[] { Key.D1, Key.NumPad1, Key.D2, Key.NumPad2, Key.C, Key.Escape }) Assert.Null(desk.Stage.Borrowed(key));
        // Calling Fuse with the menu open lends it the keys for as long as they are held, and a click made to circle does not end that.
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        desk.Stage.ClickElsewhere();
        Assert.NotNull(desk.Stage.Borrowed(Key.D1));
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Null(desk.Stage.Borrowed(Key.D1));
        Assert.Equal(IslandState.Idle, island.State);
    });

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public Task A_panel_over_the_menu_takes_its_keys_and_keeps_the_islands_shape(bool held) => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        if (held) desk.Overlay.SetCursorGlow(true);
        else desk.ClickTia();
        await Ui.Settle();
        Assert.Equal(IslandState.Menu, island.State);
        desk.Overlay.ShowError("Hỏng.");
        await Ui.Settle();
        var shape = island.Shape;
        Assert.Equal(IslandState.Panel, island.State);
        Assert.Null(desk.Stage.Borrowed(Key.D1));
        // What used to close the menu must not squash the panel into the pill.
        if (held) desk.Overlay.SetCursorGlow(false);
        else desk.Stage.ClickElsewhere();
        await Ui.Settle();
        Assert.Equal(IslandState.Panel, island.State);
        Assert.Equal(shape, island.Shape);
        Assert.NotNull(desk.Panel);
        Assert.Empty(desk.Log);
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

    [Fact]
    public Task Sliding_along_the_top_edge_of_the_screen_onto_the_island_opens_the_peek() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        await Ui.Settle();
        var island = desk.Overlay.Layer.Island;
        island.MotionEnabled = false;
        var pill = All<System.Windows.FrameworkElement>(island).Single(e => System.Windows.Automation.AutomationProperties.GetAutomationId(e) == "Island");
        var left = (IslandView.SurfaceWidth - IslandView.IdleSize.Width) / 2;
        var at = new System.Windows.Point(left - 60, 0);
        island.Pointer = () => at;
        // Pinned against the top of the screen, the pointer comes in sideways: over the shoulder first, then the body, as WPF sees it.
        pill.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = Mouse.MouseEnterEvent });
        for (var x = left - 60; x < left + 30; x += 3)
        {
            at = new(x, 0);
            pill.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice, 0) { RoutedEvent = Mouse.MouseMoveEvent });
            if (island.IsHovered) break;
        }
        Assert.True(island.IsHovered);
        // It opened on the shoulder, before the body: the shoulders are the island too.
        Assert.InRange(at.X, left - Notch.Shoulder, left);
    });

    [Theory]
    [InlineData(0, 0)]
    [InlineData(-6, 0)]
    [InlineData(-2, 1.5)]
    [InlineData(75, 0)]
    [InlineData(155, 0)]
    [InlineData(75, 33)]
    public void The_resting_island_counts_as_under_the_pointer_from_the_top_row_down_shoulders_included(double x, double y)
    {
        var left = (IslandView.SurfaceWidth - IslandView.IdleSize.Width) / 2;
        Assert.True(IslandView.Over(IslandView.IdleSize, new(left + x, y)));
    }

    [Theory]
    [InlineData(-12, 0)]
    [InlineData(-6, 1.5)]
    [InlineData(-3, 20)]
    [InlineData(1, 33.5)]
    [InlineData(75, 36)]
    public void Beside_or_below_the_resting_island_does_not_count(double x, double y)
    {
        var left = (IslandView.SurfaceWidth - IslandView.IdleSize.Width) / 2;
        Assert.False(IslandView.Over(IslandView.IdleSize, new(left + x, y)));
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(1.75)]
    public Task A_pointer_on_the_screens_top_row_over_the_island_opens_the_peek_at_any_scale(double scale) => Ui.RunAsync(async () =>
    {
        // A second screen above and left of the main one, so its top row is not at zero.
        MonitorArea main = OffscreenStage.Screen(), other = OffscreenStage.Screen(1600, 900, scale, -1600, -400);
        using var desk = new Desk(null, main, other);
        desk.Stage.Cursor = new(-800, 0);
        desk.Overlay.Layer.FollowPointer();
        await Ui.Settle();
        var island = desk.Overlay.Layer.Island;
        island.MotionEnabled = false;
        var body = desk.Overlay.Layer.TiaBody;
        Assert.Equal(other.Bounds.Y, body.Y);
        // The very top row of pixels, at the body's left end and over its middle.
        foreach (var x in new[] { body.X + 1, body.Center.X })
        {
            island.Hover(false);
            desk.Stage.Cursor = new(x, other.Bounds.Y);
            island.Sense();
            Assert.True(island.IsHovered, $"no peek with the pointer at ({x}, {other.Bounds.Y})");
        }
    });
}

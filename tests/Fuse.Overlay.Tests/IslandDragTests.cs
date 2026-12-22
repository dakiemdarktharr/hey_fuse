using System.IO;
using System.Windows;
using Fuse.Contracts;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>The island on any edge of the screen: where it goes, what lies over it, and that it stays on the screen.</summary>
public partial class OverlayTests
{
    private static readonly MonitorArea Wide = OffscreenStage.Screen(1920, 1200, 1.25);

    /// <summary>Set to a folder, the pictures are kept there to look at.</summary>
    private static readonly string? Pictures = Environment.GetEnvironmentVariable("FUSE_TEST_PICTURES");

    private static void Keep(Desk desk, string name)
    {
        if (Pictures is { } folder) OffscreenStage.Save(desk.Stage.Picture(Wide), Path.Combine(folder, name + ".png"));
    }

    /// <summary>Presses on the island's middle, moves there in a few steps and lets go, as the mouse does.</summary>
    private static void DragIsland(Desk desk, params PixelPoint[] through)
    {
        var layer = desk.Overlay.Layer;
        desk.Stage.Cursor = layer.TiaBody.Center;
        layer.Island.PressForTest();
        foreach (var point in through)
        {
            desk.Stage.Cursor = point;
            layer.Island.MoveForTest();
        }
        layer.Island.LetGoForTest();
    }

    [Theory]
    [InlineData(1900, 600, ScreenEdge.Right)]
    [InlineData(10, 600, ScreenEdge.Left)]
    [InlineData(960, 1130, ScreenEdge.Bottom)]
    [InlineData(300, 5, ScreenEdge.Top)]
    public Task Dragged_to_an_edge_the_island_stands_on_it_and_is_there_the_next_time(int x, int y, ScreenEdge edge) => OnUi(async desk =>
    {
        var layer = desk.Overlay.Layer;
        DragIsland(desk, new(900, 200), new(x, y));
        await Ui.Settle();
        var (body, work) = (layer.TiaBody, Wide.Work);
        Assert.Equal(edge, layer.Island.Edge);
        Assert.True(edge switch
        {
            ScreenEdge.Right => body.X + body.Width == work.X + work.Width,
            ScreenEdge.Left => body.X == work.X,
            ScreenEdge.Bottom => body.Y + body.Height == work.Y + work.Height,
            _ => body.Y == work.Y,
        }, $"{body}");
        Assert.InRange(edge.IsSide() ? body.Center.Y - y : body.Center.X - x, -14, 14);
        // Saved, and a Fuse started with these settings puts it in the same place.
        Assert.Equal(edge, desk.Settings.Current.IslandEdge);
        using var next = new FuseOverlay(desk.Settings, null, new OffscreenStage(Wide));
        Assert.Equal(body, next.Layer.TiaBody);
        // A drag is not a click: no menu.
        Assert.Equal(IslandState.Idle, layer.Island.State);
    }, monitors: Wide);

    [Fact]
    public Task A_press_that_hardly_moves_is_still_a_click() => OnUi(async desk =>
    {
        var layer = desk.Overlay.Layer;
        var home = layer.TiaBody;
        DragIsland(desk, new PixelPoint(home.Center.X + 3, home.Center.Y + 2));
        await Ui.Settle();
        Assert.Equal(home, layer.TiaBody);
        Assert.Equal(IslandState.Menu, layer.Island.State);
    }, monitors: Wide);

    [Fact]
    public void In_a_corner_the_island_keeps_its_edge_until_the_other_is_clearly_nearer()
    {
        Assert.Equal(ScreenEdge.Top, ScreenLayer.Nearest(new(20, 25), Wide, ScreenEdge.Top).Edge);
        Assert.Equal(ScreenEdge.Left, ScreenLayer.Nearest(new(20, 25), Wide, ScreenEdge.Left).Edge);
        Assert.Equal(ScreenEdge.Left, ScreenLayer.Nearest(new(5, 80), Wide, ScreenEdge.Top).Edge);
        // Let go near the middle, it is in the middle.
        Assert.Equal((ScreenEdge.Top, .5), ScreenLayer.Nearest(new(968, 3), Wide, ScreenEdge.Top));
    }

    [Theory]
    [InlineData(ScreenEdge.Top, .5)]
    [InlineData(ScreenEdge.Top, 0)]
    [InlineData(ScreenEdge.Top, 1)]
    [InlineData(ScreenEdge.Bottom, .5)]
    [InlineData(ScreenEdge.Bottom, 1)]
    [InlineData(ScreenEdge.Left, .5)]
    [InlineData(ScreenEdge.Left, 0)]
    [InlineData(ScreenEdge.Left, 1)]
    [InlineData(ScreenEdge.Right, .5)]
    [InlineData(ScreenEdge.Right, 1)]
    public Task On_every_edge_each_shape_is_whole_on_the_screen_and_its_panel_lies_right_over_it(ScreenEdge edge, double at) => OnUi(async desk =>
    {
        var layer = desk.Overlay.Layer;
        var island = layer.Island;
        layer.Settle(edge, at);
        desk.Overlay.SetMood(MascotMood.Idle);
        await Ui.Settle();
        OnScreen("idle");
        desk.Stage.Cursor = layer.TiaBody.Center;
        island.Sense();
        Assert.True(island.IsHovered);
        OnScreen("peek");
        // Every line of the peek is inside the shape.
        var pill = Pill();
        foreach (var text in All<System.Windows.Controls.TextBlock>(island).Where(t => t.IsVisible || t.ActualWidth > 0 && t.Visibility == Visibility.Visible && t.Text.Length > 0 && t.Text != ""))
        {
            if (System.Windows.Automation.AutomationProperties.GetAutomationId(text) == "IslandNote") continue;
            var box = text.TransformToAncestor(pill).TransformBounds(new Rect(text.RenderSize));
            Assert.True(new Rect(pill.RenderSize).Contains(box), $"{text.Text} at {box} in {pill.RenderSize}");
        }
        desk.Stage.Cursor = new(960, 600);
        island.Show(IslandState.Menu);
        await Ui.Settle();
        OnScreen("menu");
        foreach (var key in island.Keys)
        {
            var box = key.TransformToAncestor(pill).TransformBounds(new Rect(key.RenderSize));
            Assert.True(new Rect(pill.RenderSize).Contains(box), $"{key.Word} at {box} in {pill.RenderSize}");
        }
        island.Show(IslandState.Idle);

        // A long answer, then the text box with its list.
        desk.Overlay.BeginReply();
        for (var i = 0; i < 12; i++) desk.Overlay.AppendReply("The heading and the text under it are nearly the same size. ");
        await Ui.Settle();
        OnScreen("reply");
        Over("reply", desk.Panel!.RenderSize);
        desk.Overlay.SetCommands(SomeCommands);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        OnScreen("ask");
        var fan = Fan(desk);
        var list = OnDesk(fan, desk.Stage.Visible(SurfaceLayer.Panel)!, new Rect(fan.RenderSize));
        Assert.True(list.Top >= 0 && list.Bottom <= Wide.Work.Height && list.Left >= 0 && list.Right <= Wide.Work.Width, $"the list at {list}");
        // It touches the island's own shape and does not lie over it.
        var shape = Shape();
        if (edge == ScreenEdge.Bottom) Assert.InRange(list.Bottom - shape.Top, 0, 6);
        else Assert.InRange(shape.Bottom - list.Top, 0, 6);

        FrameworkElement Pill() => All<FrameworkElement>(island).Single(e => System.Windows.Automation.AutomationProperties.GetAutomationId(e) == "Island");
        Rect Shape() => OnDesk(Pill(), desk.Stage.Visible(SurfaceLayer.Tia)!, new Rect(Pill().RenderSize));
        Rect OnDesk(FrameworkElement e, OffscreenStage.Surface surface, Rect r)
        {
            r = e.TransformToAncestor(surface.Content).TransformBounds(r);
            return new(surface.Bounds.X + r.X * 1.25, surface.Bounds.Y + r.Y * 1.25, r.Width * 1.25, r.Height * 1.25);
        }
        void OnScreen(string what)
        {
            Keep(desk, $"{edge}-{at * 100:0}-{what}");
            var r = Shape();
            var work = Wide.Work;
            Assert.True(r.Left >= -.7 && r.Top >= -.7 && r.Right <= work.Width + .7 && r.Bottom <= work.Height + .7, $"{what} at {r}");
            // Flush with its edge.
            Assert.InRange(edge switch { ScreenEdge.Top => r.Top, ScreenEdge.Left => r.Left, ScreenEdge.Right => work.Width - r.Right, _ => work.Height - r.Bottom }, -1, 1);
        }
        void Over(string what, Size size)
        {
            var (shape, panel) = (Shape(), OnDesk(desk.Panel!, desk.Stage.Visible(SurfaceLayer.Panel)!, new Rect(size)));
            Assert.True(Math.Abs(shape.X - panel.X) <= 1.5 && Math.Abs(shape.Y - panel.Y) <= 1.5 && Math.Abs(shape.Width - panel.Width) <= 2 && Math.Abs(shape.Height - panel.Height) <= 2, $"{what}: island {shape}, panel {panel}");
        }
    }, monitors: Wide);

    [Theory]
    [InlineData(1, 5)]
    [InlineData(12, 59)]
    public Task The_resting_island_is_no_wider_than_what_it_shows(int hour, int minute) => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        island.ClockCulture = () => new System.Globalization.CultureInfo("en-US");
        island.Now = () => new DateTime(2026, 12, 22, hour, minute, 0);
        desk.Overlay.SetMood(MascotMood.Idle);
        await Ui.Settle();
        foreach (var hovered in new[] { false, true })
        {
            island.Hover(hovered);
            await Ui.Settle();
            var clock = All<System.Windows.Controls.TextBlock>(island).Single(t => System.Windows.Automation.AutomationProperties.GetAutomationId(t) == "IslandClock");
            var pill = All<FrameworkElement>(island).Single(e => System.Windows.Automation.AutomationProperties.GetAutomationId(e) == "Island");
            var end = clock.TransformToAncestor(pill).TransformBounds(new Rect(clock.RenderSize)).Right;
            Assert.InRange(pill.ActualWidth - end, 7, 18);
        }
        Keep(desk, $"clock-{hour}");
    }, monitors: Wide);
}

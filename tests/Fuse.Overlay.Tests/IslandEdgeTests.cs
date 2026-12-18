using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>The island grows out of the top edge of the screen, and its content never moves with its shape.</summary>
public sealed class IslandEdgeTests
{
    public static TheoryData<double> Scales => new() { 1, 1.25, 1.5, 1.75 };

    [Theory]
    [MemberData(nameof(Scales))]
    public void The_island_is_flush_with_the_top_edge_with_no_gap_at_any_scale(double scale) => Ui.Run(() =>
    {
        // A second screen above and to the left, so the edge is not at zero.
        MonitorArea main = OffscreenStage.Screen(1920, 1080, 1), other = OffscreenStage.Screen(1600, 900, scale, -1600, -300);
        var stage = new OffscreenStage(main, other) { Cursor = new(-800, 200) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        Assert.Equal(other.Bounds.Y, layer.TiaBody.Y);
        Assert.Equal(other.Bounds.Y, stage.Visible(SurfaceLayer.Tia)!.Bounds.Y);
        // The screen's top row of pixels is black across the island: nothing shows between it and the edge.
        var body = layer.TiaBody;
        var picture = stage.Picture(other, (d, area) => d.DrawRectangle(Brushes.White, null, area), new PixelRect(body.X, other.Bounds.Y, body.Width, 3));
        var row = Row(picture, 0);
        for (var x = 2; x < body.Width - 2; x++) Assert.True(row[x] == Colors.Black, $"pixel {x} of the top row is {row[x]}, not black");
    });

    [Fact]
    public void A_taskbar_along_the_top_keeps_its_edge_and_the_island_hangs_below_it() => Ui.Run(() =>
    {
        var top = new MonitorArea(new(0, 0, 1920, 1080), new(0, 48, 1920, 1032), 1);
        var stage = new OffscreenStage(top);
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        Assert.Equal(48, layer.TiaBody.Y);
    });

    [Fact]
    public void The_island_goes_to_the_screen_of_the_window_being_worked_in() => Ui.Run(() =>
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1.25, -1920, 0), right = OffscreenStage.Screen(2560, 1440, 1.5);
        var stage = new OffscreenStage(left, right) { Cursor = new(-500, 600), WorkingWindow = new(1200, 700) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        layer.FollowPointer();
        Assert.InRange(layer.TiaBody.Center.X, right.Bounds.Center.X - 1, right.Bounds.Center.X + 1);
        stage.WorkingWindow = null;
        layer.FollowPointer();
        Assert.InRange(layer.TiaBody.Center.X, left.Bounds.Center.X - 1, left.Bounds.Center.X + 1);
    });

    [Fact]
    public void Called_on_one_screen_the_menu_stays_there_while_the_users_window_is_on_the_other() => Ui.Run(() =>
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1.25, -1920, 0), right = OffscreenStage.Screen(2560, 1440, 1.5);
        var stage = new OffscreenStage(left, right) { Cursor = new(1200, 700), WorkingWindow = new(1200, 700) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        layer.FollowPointer();
        bool On(MonitorArea monitor) => Math.Abs(layer.TiaBody.Center.X - monitor.Bounds.Center.X) <= 1;
        Assert.True(On(right));
        // The pointer is on the left screen as the keys go down; the window in front stays on the right one.
        stage.Cursor = new(-500, 600);
        layer.SetGlow(true);
        layer.SetMood(MascotMood.Listening);
        Assert.True(On(left));
        layer.FollowPointer();
        Assert.True(On(left));
        // Let go, Fuse works out what was said; the panel to come opens where it was called.
        layer.SetGlow(false);
        layer.FollowPointer();
        layer.SetMood(MascotMood.Thinking);
        layer.FollowPointer();
        Assert.True(On(left));
        layer.SetMood(MascotMood.Idle);
        layer.FollowPointer();
        Assert.True(On(right));
    });

    [Theory]
    [InlineData(150, 34)]
    [InlineData(520, 64)]
    [InlineData(450, 170)]
    public void The_shape_has_a_flat_top_concave_shoulders_and_round_bottom_corners(double width, double height)
    {
        var outline = Notch.Outline(width, height);
        // Flat along the edge, and wider there than the body: the shoulders flare out.
        for (var x = -Notch.Shoulder + 1; x < width + Notch.Shoulder - 1; x += 2) Assert.True(outline.FillContains(new Point(x, .3)), $"top edge open at {x}");
        Assert.False(outline.FillContains(new Point(-Notch.Shoulder - 1, .3)));
        // Concave: just outside the side, below the edge, is not the shape.
        Assert.True(outline.FillContains(new Point(-1.5, .6)));
        Assert.False(outline.FillContains(new Point(-1.5, Notch.Shoulder * .7)));
        Assert.False(outline.FillContains(new Point(-.5, height / 2)));
        Assert.True(outline.FillContains(new Point(.5, height / 2)));
        // Round at the bottom: its corner is cut, its middle is not.
        var radius = Notch.Radius(width, height);
        Assert.False(outline.FillContains(new Point(1, height - 1)));
        Assert.False(outline.FillContains(new Point(width - 1, height - 1)));
        Assert.True(outline.FillContains(new Point(width / 2, height - .5)));
        Assert.True(outline.FillContains(new Point(radius, height - radius)));
    }

    [Fact]
    public void Bottom_corners_round_more_as_the_island_grows()
    {
        Assert.Equal(Notch.CompactRadius, Notch.Radius(150, 34));
        Assert.Equal(Notch.CardRadius, Notch.Radius(450, 170));
        Assert.InRange(Notch.Radius(520, 64), Notch.CompactRadius + 1, Notch.CardRadius);
    }

    public static TheoryData<string> Moves => new() { "appear", "expand", "collapse", "retract", "peek" };

    private static IslandMove MoveFor(string name) => name switch
    {
        "appear" => new(IslandView.IdleSize, IslandView.IdleSize, HasOld: false, Appear: true),
        "expand" => new(IslandView.IdleSize, IslandView.MenuSize),
        "collapse" => new(IslandView.MenuSize, IslandView.IdleSize),
        "retract" => new(new(450, 170), IslandView.IdleSize),
        _ => new(IslandView.IdleSize, IslandView.HoverSize),
    };

    [Theory]
    [MemberData(nameof(Moves))]
    public void No_content_shows_while_the_shape_moves(string name)
    {
        var move = MoveFor(name);
        var before = move.ShapeAt(TimeSpan.Zero);
        for (var ms = 1; ms <= move.End.TotalMilliseconds + 20; ms++)
        {
            var t = TimeSpan.FromMilliseconds(ms);
            var now = move.ShapeAt(t);
            if (Math.Abs(now.Width - before.Width) + Math.Abs(now.Height - before.Height) > 1e-6)
            {
                Assert.Equal(0, move.OldAt(t).Opacity);
                Assert.Equal(0, move.NewAt(t).Opacity);
            }
            before = now;
        }
        Assert.Equal(move.To, move.ShapeAt(move.End));
        Assert.Equal((1, 0), move.NewAt(move.End));
    }

    [Fact]
    public void Growing_pulls_up_into_the_edge_drops_and_settles_past_and_back()
    {
        var move = MoveFor("expand");
        var pulled = move.ShapeAt(move.ShapeStart + IslandMove.WindUpTime);
        Assert.InRange(IslandView.IdleSize.Height - pulled.Height, 1, IslandMove.PullUp + .01);
        var widest = Enumerable.Range(0, (int)move.End.TotalMilliseconds).Max(ms => move.ShapeAt(TimeSpan.FromMilliseconds(ms)).Width);
        Assert.InRange(widest, IslandView.MenuSize.Width + 2, IslandView.MenuSize.Width * 1.06);
        // The grow itself takes about a quarter second, the drop out of nothing about 400 ms.
        Assert.InRange((move.ShapeEnd - move.Strike).TotalMilliseconds, 200, 320);
        var appear = MoveFor("appear");
        Assert.InRange((appear.ShapeEnd - appear.Strike).TotalMilliseconds, 380, 520);
        Assert.Equal(IslandMove.FadeIn, appear.End - appear.In);
    }

    [Theory]
    [InlineData("collapse")]
    [InlineData("retract")]
    public void Shrinking_snaps_its_height_up_first_then_its_width_then_rests_empty(string name)
    {
        var move = MoveFor(name);
        TimeSpan heightDone = TimeSpan.MaxValue, widthDone = TimeSpan.MaxValue;
        for (var ms = 0; ms <= move.End.TotalMilliseconds; ms++)
        {
            var t = TimeSpan.FromMilliseconds(ms);
            var shape = move.ShapeAt(t);
            if (heightDone == TimeSpan.MaxValue && Math.Abs(shape.Height - move.To.Height) < .01) heightDone = t;
            if (widthDone == TimeSpan.MaxValue && Math.Abs(shape.Width - move.To.Width) < .01) widthDone = t;
        }
        Assert.InRange((heightDone - move.ShapeStart).TotalMilliseconds, 100, 160);
        Assert.InRange((widthDone - heightDone).TotalMilliseconds, 150, 320);
        Assert.InRange(move.Out.TotalMilliseconds, 50, 90);
        Assert.InRange((move.In - move.ShapeEnd).TotalMilliseconds, 100, 140);
    }

    [Fact]
    public void On_screen_the_menu_comes_in_only_after_the_shape_has_stopped() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        var island = layer.Island;
        island.MotionEnabled = true;
        island.Driven = false;
        var idle = island.Content!;
        island.Show(IslandState.Menu);
        var menu = island.Content!;
        Assert.NotSame(idle, menu);
        var move = island.Move!;
        // Whenever the shape is neither where it started nor where it ends, it is moving, and nothing shows inside it.
        var (start, end) = (move.ShapeAt(TimeSpan.Zero), move.To);
        bool Hidden(UIElement content) => content.Visibility != Visibility.Visible || content.Opacity == 0;
        var sawMove = false;
        for (var ms = 0; ms <= move.End.TotalMilliseconds; ms += 2)
        {
            island.Pose(TimeSpan.FromMilliseconds(ms));
            var shape = island.Drawn;
            if (shape == start || shape == end) continue;
            sawMove = true;
            Assert.True(Hidden(idle), $"the resting line shows at {ms} ms while the shape moves");
            Assert.True(Hidden(menu), $"the menu shows at {ms} ms while the shape moves");
        }
        island.Pose(move.End);
        Assert.True(sawMove);
        Assert.Null(island.Move);
        Assert.Equal(1, menu.Opacity);
        Assert.Null(menu.Effect);
        Assert.Equal(Visibility.Collapsed, idle.Visibility);
        Assert.Equal(IslandView.MenuSize.Width, island.Drawn.Width, 1);
    });

    [Fact]
    public void Coming_back_after_a_fullscreen_app_the_island_drops_out_of_the_edge_again() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        var island = layer.Island;
        island.MotionEnabled = true;
        island.Driven = false;
        stage.FullscreenOn = stage.Monitors[0];
        layer.FollowPointer();
        Assert.True(layer.IsAway);
        stage.FullscreenOn = null;
        layer.FollowPointer();
        Assert.False(layer.IsAway);
        Assert.True(island.Move is { Appear: true });
        island.Pose(TimeSpan.Zero);
        Assert.True(island.Drawn.Height < 1);
    });

    private static Color[] Row(BitmapSource picture, int y)
    {
        var converted = new FormatConvertedBitmap(picture, PixelFormats.Bgra32, null, 0);
        var width = converted.PixelWidth;
        var pixels = new byte[width * 4];
        converted.CopyPixels(new Int32Rect(0, y, width, 1), pixels, width * 4, 0);
        return Enumerable.Range(0, width).Select(x => Color.FromArgb(pixels[x * 4 + 3], pixels[x * 4 + 2], pixels[x * 4 + 1], pixels[x * 4])).ToArray();
    }
}

using System.Globalization;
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
    /// <summary>The menu as it is on the top edge, near enough for how it moves.</summary>
    private static readonly Size Menu = new(330, 64);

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
        "expand" => new(IslandView.IdleSize, Menu),
        "collapse" => new(Menu, IslandView.IdleSize),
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
        Assert.InRange(widest, Menu.Width + 2, Menu.Width * 1.06);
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
        Assert.Equal(island.MenuShape.Width, island.Drawn.Width, 1);
    });

    /// <summary>The island with its frames posed by hand.</summary>
    private static (OffscreenStage Stage, ScreenLayer Layer, IslandView Island) Posed()
    {
        var stage = new OffscreenStage();
        var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        layer.Island.MotionEnabled = true;
        layer.Island.Driven = false;
        return (stage, layer, layer.Island);
    }

    /// <summary>Plays a move to its end and gives the most its content ever showed.</summary>
    private static double MostSeen(IslandView island, UIElement content)
    {
        var most = 0.0;
        for (var (ms, end) = (0.0, island.Move!.End.TotalMilliseconds); ms <= end; ms += 5)
        {
            island.Pose(TimeSpan.FromMilliseconds(ms));
            if (content.Visibility == Visibility.Visible) most = Math.Max(most, content.Opacity);
        }
        return most;
    }

    [Theory]
    // Cut short before the resting line was gone, while the shape moved, and as the keycaps were coming.
    [InlineData(20, 0)]
    [InlineData(200, 0)]
    [InlineData(-90, .75)]
    public void A_quick_tap_of_the_keys_never_flashes_the_keycaps(double ms, double mostly) => Ui.Run(() =>
    {
        var (_, layer, island) = Posed();
        using var _ = layer;
        var idle = island.Content!;
        island.Show(IslandState.Menu);
        var menu = island.Content!;
        var move = island.Move!;
        island.Pose(ms < 0 ? move.End + TimeSpan.FromMilliseconds(ms) : TimeSpan.FromMilliseconds(ms));
        var seen = menu.Visibility == Visibility.Visible ? menu.Opacity : 0;
        Assert.InRange(seen, 0, mostly);
        island.Show(IslandState.Idle);
        Assert.True(MostSeen(island, menu) <= seen + .001, "The keycaps showed more on their way out than they ever had.");
        Assert.Equal(Visibility.Collapsed, menu.Visibility);
        Assert.Equal((Visibility.Visible, 1.0), (idle.Visibility, idle.Opacity));
    });

    [Theory]
    [InlineData(0)]
    [InlineData(200)]
    [InlineData(-60)]
    public void A_line_under_the_menu_while_it_opens_leaves_the_keycaps_coming(double ms) => Ui.Run(() =>
    {
        var (_, layer, island) = Posed();
        using var _ = layer;
        island.Show(IslandState.Menu);
        var menu = island.Content!;
        island.Pose(ms < 0 ? island.Move!.End + TimeSpan.FromMilliseconds(ms) : TimeSpan.FromMilliseconds(ms));
        var seen = menu.Visibility == Visibility.Visible ? menu.Opacity : 0;
        island.Note = "Ctrl+Win+Alt+2";
        // What already showed does not go away and come again.
        island.Pose(TimeSpan.Zero);
        Assert.Equal(seen, menu.Opacity, 3);
        island.Pose(island.Move!.End);
        Assert.Equal((Visibility.Visible, 1.0), (menu.Visibility, menu.Opacity));
        Assert.Null(menu.Effect);
    });

    [Fact]
    public void A_panel_that_grows_while_it_opens_keeps_Tia() => Ui.Run(() =>
    {
        var (_, layer, island) = Posed();
        using var _ = layer;
        island.Hold(new(330, 60));
        island.Pose(TimeSpan.FromMilliseconds(100));
        island.Hold(new(330, 120));
        island.Pose(island.Move!.End);
        Assert.Equal((Visibility.Visible, 1.0), (island.Content!.Visibility, island.Content.Opacity));
    });

    [Fact]
    public void The_clock_writes_the_time_as_Windows_does_and_turns_with_the_minute() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        var island = layer.Island;
        var now = new DateTime(2026, 12, 18, 15, 4, 48);
        island.ClockCulture = () => CultureInfo.GetCultureInfo("en-GB");
        island.Now = () => now;
        Assert.Equal("15:04", island.Clock);
        // Twelve seconds are left of the minute, not a fixed wait that shows the old minute into the next.
        Assert.InRange(island.NextTick.TotalSeconds, 12, 12.2);
        // The format, the zone or the time itself changed in Windows: shown at once.
        now = now.AddHours(-9);
        island.ClockCulture = () => CultureInfo.GetCultureInfo("en-US");
        stage.ChangeSettings();
        Assert.Equal("6:04 AM", island.Clock.Replace('\u202f', ' '));
    });

    [Fact]
    public void Turning_animations_off_or_on_in_Windows_counts_at_once() => Ui.Run(() =>
    {
        var stage = new OffscreenStage { MotionEnabled = true };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Thinking);
        Assert.True(layer.Tia.IsMoving);
        stage.MotionEnabled = false;
        stage.ChangeSettings();
        Assert.False(layer.Tia.IsMoving);
        layer.Island.Show(IslandState.Menu);
        Assert.Null(layer.Island.Move);
        stage.MotionEnabled = true;
        stage.ChangeSettings();
        Assert.True(layer.Tia.IsMoving);
        Assert.True(layer.Island.MotionEnabled);
    });

    [Fact]
    public void The_pointer_resting_on_the_island_is_looked_for_once_a_second_and_closely_as_it_leaves() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        var island = layer.Island;
        Point at = new(IslandView.SurfaceWidth / 2, 10);
        island.Pointer = () => at;
        Assert.Null(island.Watching);
        island.Sense();
        Assert.True(island.IsHovered);
        island.Sense();
        Assert.Equal(IslandView.Resting, island.Watching);
        // At its edge it may be leaving.
        at = new(IslandView.SurfaceWidth / 2, IslandView.HoverSize.Height + 4);
        island.Sense();
        Assert.Equal(IslandView.Closely, island.Watching);
        Assert.True(island.IsHovered);
        at = new(IslandView.SurfaceWidth / 2, 10);
        island.Sense();
        Assert.Equal(IslandView.Resting, island.Watching);
        // Gone: closed within moments, and then nothing runs.
        at = new(0, 400);
        island.Sense();
        Assert.Equal(IslandView.Closely, island.Watching);
        Thread.Sleep(IslandView.LeaveAfter + TimeSpan.FromMilliseconds(20));
        island.Sense();
        Assert.False(island.IsHovered);
        island.Sense();
        Assert.Null(island.Watching);
    });

    [Fact]
    public Task The_island_slides_all_the_way_home_after_a_step_and_jumps_whole_to_another_screen() => Ui.RunAsync(async () =>
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1, -1920, 200), right = OffscreenStage.Screen();
        var stage = new OffscreenStage(left, right) { Cursor = new(900, 600), WorkingWindow = new(900, 600) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        var home = layer.TiaBody;
        async Task SlideHome()
        {
            stage.MotionEnabled = false;
            await layer.PointAtAsync(new(home.X, home.Y + 10, 60, 40), "", default);
            Assert.NotEqual(home.X, layer.TiaBody.X);
            stage.MotionEnabled = true;
            layer.EndPointing();
        }
        await SlideHome();
        var aside = layer.TiaBody;
        // The look around each second comes in the middle of the slide: it goes on from where it is.
        layer.FollowPointer();
        Assert.Equal(aside, layer.TiaBody);
        // Work moved to the other screen: the island is there whole, its height and its place across both that screen's.
        stage.WorkingWindow = new(-900, 700);
        layer.FollowPointer();
        var there = ScreenLayer.IslandSpot(left);
        Assert.Equal((there.X, there.Y), (layer.TiaBody.X, layer.TiaBody.Y));
        for (var i = 0; i < 5; i++)
        {
            await Task.Delay(30);
            await Ui.Settle();
            Assert.Equal((there.X, there.Y), (layer.TiaBody.X, layer.TiaBody.Y));
        }
    });

    /// <summary>Styles read off real windows covering a whole 1920 x 1200 screen whose taskbar hides itself.</summary>
    [Theory]
    [InlineData(0x15070000, true)] // Codex, maximized: no caption, it draws its own title bar
    [InlineData(0x15C70000, true)] // Claude, maximized
    [InlineData(0x94000000, false)] // a borderless popup, as games and videos are
    [InlineData(0x95000000, false)] // the same, maximized
    public void Only_a_window_without_a_frame_is_taken_for_a_game(long style, bool hasFrame) => Assert.Equal(hasFrame, WindowStage.HasFrame(style));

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

using System.Windows;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Tests;

public partial class OverlayTests
{
    private static async Task<AskFan> FanFor(Desk desk, bool motion = true)
    {
        desk.Overlay.SetCommands(SomeCommands);
        _ = desk.Overlay.AskForTextAsync(new(400, 400));
        await Ui.Settle();
        var fan = Fan(desk);
        fan.Driven = false;
        fan.MotionEnabled = motion;
        return fan;
    }

    /// <summary>Steps the wheel's follow frame by frame, recording where the fan is after each.</summary>
    private static List<double> Frames(AskFan fan, int count, double ms = 8)
    {
        var turns = new List<double>();
        for (var i = 0; i < count; i++)
        {
            fan.Advance(TimeSpan.FromMilliseconds(ms));
            turns.Add(fan.Turn);
        }
        return turns;
    }

    [Fact]
    public Task A_fast_flick_queues_up_and_glides_no_faster_than_one_command_per_120_ms_then_settles_past_and_back() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        // Five notches as fast as a hand can flick.
        for (var i = 0; i < 5; i++) fan.Wheel(-120);
        // Enter during the glide runs where the fan is going.
        Assert.Equal("diagnose", fan.Current!.Id);
        var turns = Frames(fan, 300);
        // Never more than one command in any 120 ms.
        for (var i = 0; i + 15 < turns.Count; i++) Assert.True(turns[i + 15] - turns[i] <= 1.001, $"{turns[i + 15] - turns[i]} at frame {i}");
        // It glides, never jumps: no frame moves it more than a small part of a command.
        Assert.All(turns.Zip(turns.Skip(1)), p => Assert.True(Math.Abs(p.Second - p.First) < .1));
        Assert.InRange(turns.Max(), 5.001, 5.2);
        Assert.Equal(5, turns[^1]);
        Assert.Equal("diagnose", fan.Current!.Id);
    });

    [Fact]
    public Task A_precision_wheel_turns_the_fan_a_little_at_a_time_and_finishes_on_a_command() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        var turns = new List<double>();
        // A trackpad: 30 small steps, one every 16 ms, two commands' worth in all.
        for (var i = 0; i < 30; i++)
        {
            fan.Wheel(-8);
            turns.AddRange(Frames(fan, 2));
        }
        Assert.InRange(turns[^1], 1.5, 2.05);
        Assert.All(turns.Zip(turns.Skip(1)), p => Assert.True(Math.Abs(p.Second - p.First) < .08));
        // Once the wheel is quiet the part-way turn finishes to the nearest command.
        turns = Frames(fan, 200);
        Assert.Equal(2, turns[^1]);
        Assert.Equal("lastReview", fan.Current!.Id);
    });

    [Fact]
    public Task Without_motion_the_wheel_shows_only_whole_commands() => OnUi(async desk =>
    {
        var fan = await FanFor(desk, motion: false);
        fan.Wheel(-50);
        Assert.Equal(0, fan.Turn);
        fan.Wheel(-50);
        Assert.Equal(1, fan.Turn);
        Assert.Equal("undo", fan.Current!.Id);
    });

    [Fact]
    public Task The_arrows_still_step_after_the_wheel_has_turned_it() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        fan.Wheel(-120);
        Frames(fan, 20);
        fan.Rotate(1);
        Assert.Equal("lastReview", fan.Current!.Id);
    });

    [Fact]
    public Task The_commands_lie_in_a_band_on_the_disc_never_over_each_other_however_far_it_has_turned() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        var rings = new HashSet<int>();
        for (var turn = 0.0; turn < SomeCommands.Length; turn += .05)
        {
            fan.TurnTo(turn);
            var laid = fan.Layout();
            foreach (var (index, place, _) in laid)
            {
                Assert.True(AskFan.OnDisc(place), $"{SomeCommands[index].Id} off the disc at {turn}: {place}");
                var centre = new Point(place.X + place.Width / 2, place.Y + place.Height / 2);
                var distance = Math.Sqrt(Math.Pow(centre.X - AskFan.Radius, 2) + centre.Y * centre.Y);
                Assert.InRange(distance, AskFan.Inner - .01, AskFan.Radius);
                rings.Add((int)Math.Round(distance / 10));
                foreach (var (other, there, _) in laid)
                    if (other != index) Assert.False(place.IntersectsWith(there), $"{SomeCommands[index].Id} over {SomeCommands[other].Id} at {turn}");
            }
            // The one at the bottom always has its place, and it is the orange one.
            var nearest = (int)Math.Round(turn) % SomeCommands.Length;
            Assert.Contains(laid, p => p.Index == nearest);
            Assert.True(All<PaperButton>(fan).ElementAt(nearest).IsSelected);
            // More room: at a whole turn, at least five can be seen.
            if (Math.Abs(turn - Math.Round(turn)) < .01) Assert.True(laid.Count(p => p.Seen > .5) >= 5, $"{laid.Count} at {turn}: " + string.Join("; ", laid.Select(p => $"{p.Index} {fan.AngleOf(p.Index):0} {p.Place} {p.Seen:0.00}")) + " sizes " + string.Join(",", All<PaperButton>(fan).Select(b => b.DesiredSize.ToString())));
        }
        // Not one fixed distance: the cluster spreads across the band.
        Assert.True(rings.Max() - rings.Min() >= 4);
    });

    [Fact]
    public void Each_command_keeps_its_own_place_in_the_cluster_every_time()
    {
        Assert.Equal(AskFan.Nudge(3), AskFan.Nudge(3));
        Assert.Equal(3, Enumerable.Range(0, 6).Select(i => AskFan.Nudge(i).Ring > 148 ? 2 : AskFan.Nudge(i).Ring > 125 ? 1 : 0).Distinct().Count());
        Assert.True(Enumerable.Range(0, 6).Select(i => AskFan.Nudge(i).Degrees).Distinct().Count() > 3);
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(1.75)]
    public Task The_fan_hangs_inside_the_Ask_island_clear_of_its_round_ends_at_any_scale(double scale) => OnUi(async desk =>
    {
        var fan = await FanFor(desk, motion: false);
        await Ui.Settle();
        var panel = desk.Panel!;
        var island = desk.Overlay.Layer.Island.Shape;
        // The panel lies over the island, the same width.
        Assert.Equal(island.Width, panel.ActualWidth, 1);
        var end = Fuse.Overlay.Island.Notch.Radius(island.Width, island.Height);
        var left = fan.TranslatePoint(new Point(0, 0), panel).X - AskFan.Shoulder;
        var right = left + AskFan.Reach;
        Assert.True(left >= end, $"the fan's black starts at {left:0.#}, inside the island's round left end ({end:0.#})");
        Assert.True(right <= island.Width - end, $"the fan's black ends at {right:0.#}, inside the island's round right end ({island.Width - end:0.#})");
        // Centred on the island, so both ends are equally clear.
        Assert.Equal(island.Width / 2, (left + right) / 2, 1);
        // Its flat top is under the island's straight bottom edge.
        var top = fan.TranslatePoint(new Point(0, 0), panel).Y;
        Assert.InRange(island.Height - top, 0, 4);
    }, monitors: OffscreenStage.Screen(1920, 1200, scale));
}

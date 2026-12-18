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
    public Task The_commands_move_straight_up_and_down_a_row_apart_never_over_each_other() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        var paths = new Dictionary<int, HashSet<double>>();
        var offsets = new HashSet<double>();
        for (var turn = 0.0; turn < SomeCommands.Length; turn += .05)
        {
            fan.TurnTo(turn);
            var laid = fan.Layout();
            foreach (var (index, place, _) in laid)
            {
                // Each on its own straight vertical path, a little off the middle.
                (paths.TryGetValue(index, out var xs) ? xs : paths[index] = []).Add(Math.Round(place.X + place.Width / 2, 3));
                offsets.Add(Math.Round(place.X + place.Width / 2 - AskFan.Wide / 2));
                foreach (var (other, there, _) in laid)
                    if (other != index) Assert.False(place.IntersectsWith(there), $"{SomeCommands[index].Id} over {SomeCommands[other].Id} at {turn}");
            }
            // The one on the pick row always shows, and it is the orange one.
            var nearest = (int)Math.Round(turn) % SomeCommands.Length;
            Assert.Contains(laid, p => p.Index == nearest && p.Seen == 1);
            Assert.True(All<PaperButton>(fan).ElementAt(nearest).IsSelected);
            if (Math.Abs(turn - Math.Round(turn)) > .01) continue;
            // At a whole turn five show, the chosen one in the middle of them. It and its neighbours are whole on the slab; the outer two
            // may be cut by its edge, as a list is by the edge of its window, but most of each shows.
            var shown = laid.Where(p => p.Seen > .5).OrderBy(p => p.Place.Y).ToList();
            Assert.True(shown.Count >= 5, $"{shown.Count} at {turn}");
            Assert.Equal(nearest, shown[shown.Count / 2].Index);
            var window = fan.Window();
            foreach (var (index, place, _) in shown)
            {
                var near = Math.Abs(shown.FindIndex(p => p.Index == index) - shown.Count / 2) <= 1;
                if (near) Assert.True(fan.Inside(place), $"{SomeCommands[index].Id} cut off at {turn}: {place}");
                else Assert.True(window.FillContains(new Point(place.X + place.Width / 2, place.Y + place.Height / 2)), $"{SomeCommands[index].Id} mostly gone at {turn}: {place}");
            }
        }
        Assert.All(paths.Values, xs => Assert.Single(xs));
        Assert.All(offsets, x => Assert.InRange(x, -AskFan.Wobble, AskFan.Wobble));
        Assert.True(offsets.Count >= 3);
    });

    [Fact]
    public Task Down_the_wheel_moves_the_list_up_and_brings_the_next_command_onto_the_pick_row() => OnUi(async desk =>
    {
        var fan = await FanFor(desk, motion: false);
        double Y(string id) => fan.Layout().Single(p => SomeCommands[p.Index].Id == id).Place.Y;
        var (review, undo) = (Y("review"), Y("undo"));
        Assert.True(undo > review);
        fan.Wheel(-120);
        fan.UpdateLayout();
        Assert.Equal("undo", fan.Current!.Id);
        Assert.InRange(Y("undo") - review, -2, 2);
        Assert.True(Y("review") < review);
    });

    [Fact]
    public void Each_command_keeps_its_own_place_off_the_line_every_time()
    {
        Assert.Equal(AskFan.Nudge(3), AskFan.Nudge(3));
        Assert.True(Enumerable.Range(0, 6).Select(i => AskFan.Nudge(i).X).Distinct().Count() > 3);
        Assert.All(Enumerable.Range(0, 20), i => Assert.InRange(AskFan.Nudge(i).X, -AskFan.Wobble, AskFan.Wobble));
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(1.75)]
    public Task The_list_hangs_inside_the_Ask_island_clear_of_its_round_ends_at_any_scale(double scale) => OnUi(async desk =>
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

    [Fact]
    public Task The_list_is_a_small_slab_with_the_islands_corners() => OnUi(async desk =>
    {
        var fan = await FanFor(desk, motion: false);
        var outline = fan.Outline();
        var bounds = outline.Bounds;
        // Square to the island: flat top on its edge, straight sides, a flat bottom, as tall as about five rows.
        Assert.Equal(-AskFan.Shoulder, bounds.Left, 1);
        Assert.Equal(AskFan.Wide + AskFan.Shoulder, bounds.Right, 1);
        Assert.Equal(AskFan.Tall, bounds.Bottom, 1);
        Assert.True(outline.FillContains(new Point(1, AskFan.Tall / 2)) && outline.FillContains(new Point(AskFan.Wide - 1, AskFan.Tall / 2)));
        Assert.True(outline.FillContains(new Point(AskFan.Wide / 2, AskFan.Tall - 1)));
        // The bottom corners are round like the opened island's, and the shoulders are concave where it meets the island.
        var r = Fuse.Overlay.Island.Notch.CardRadius;
        Assert.False(outline.FillContains(new Point(1, AskFan.Tall - 1)));
        Assert.False(outline.FillContains(new Point(AskFan.Wide - 1, AskFan.Tall - 1)));
        Assert.True(outline.FillContains(new Point(r, AskFan.Tall - 1)));
        Assert.True(outline.FillContains(new Point(-1, fan.Seam + 1)));
        Assert.False(outline.FillContains(new Point(-AskFan.Shoulder + 1, fan.Seam + AskFan.Shoulder - 1)));
        // No disc: what shows of the list is the slab, straight down its sides.
        var window = fan.Window();
        Assert.True(window.FillContains(new Point(3, AskFan.Tall / 2)));
        Assert.True(window.FillContains(new Point(AskFan.Wide - 3, fan.Seam + 3)));
        Assert.False(window.FillContains(new Point(AskFan.Wide / 2, fan.Seam)));
    });

    [Fact]
    public Task Only_a_command_whose_middle_shows_can_be_clicked() => OnUi(async desk =>
    {
        var fan = await FanFor(desk);
        var buttons = All<PaperButton>(fan).ToArray();
        var window = fan.Window();
        for (var turn = 0.0; turn < SomeCommands.Length; turn += .1)
        {
            fan.TurnTo(turn);
            foreach (var (index, place, seen) in fan.Layout())
            {
                var middle = window.FillContains(new Point(place.X + place.Width / 2, place.Y + place.Height / 2));
                Assert.Equal(seen > .5 && middle, buttons[index].IsHitTestVisible);
                // Cut where it reaches past the slab's edge, whole where it does not.
                Assert.Equal(fan.Inside(place), buttons[index].Clip is null);
            }
        }
    });
}

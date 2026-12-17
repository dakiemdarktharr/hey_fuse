using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

public class ScreenLayerTests
{
    [Fact]
    public void Every_mood_is_drawn_and_every_motion_returns_to_rest() => Ui.Run(() =>
    {
        foreach (var mood in Enum.GetValues<MascotMood>().Where(m => m != MascotMood.Hidden))
        {
            var tia = new TiaView { MotionEnabled = false };
            tia.Show(mood);
            Assert.False(tia.IsMoving);
            var bounds = VisualTreeHelper.GetDescendantBounds(tia);
            Assert.True(bounds.Width > 40 && bounds.Height > 40, $"{mood}: {bounds}");
        }
        foreach (var motion in Enum.GetValues<TiaMotion>())
        {
            Assert.Equal(RigFrame.Rest with { CordOffset = 0 }, Rig.At(motion, TimeSpan.Zero));
            if (!Rig.Loops(motion)) Assert.Equal(RigFrame.Rest, Rig.At(motion, TimeSpan.FromSeconds(9)));
        }
        Assert.Equal(-38, Rig.At(TiaMotion.Hop, TimeSpan.FromMilliseconds(460)).Actor.Y, 3);
    });

    [Fact]
    public void No_motion_leaves_the_room_around_Tia() => Ui.Run(() =>
    {
        foreach (var (mood, motion) in new[] { (MascotMood.Happy, TiaMotion.Hop), (MascotMood.Idle, TiaMotion.Splat), (MascotMood.Listening, TiaMotion.Stretch), (MascotMood.Confused, TiaMotion.Confused), (MascotMood.Pointing, TiaMotion.Point) })
        {
            var tia = new TiaView { MotionEnabled = false };
            tia.Show(mood);
            for (var ms = 0; ms <= 1200; ms += 40)
            {
                tia.Seek(motion, TimeSpan.FromMilliseconds(ms));
                var bounds = VisualTreeHelper.GetDescendantBounds(tia);
                // The smear around her flame core fades out to nothing, so a few units are transparent padding.
                Assert.True(bounds.Left > -2 && bounds.Top > -2 && bounds.Right < TiaView.ViewSize.Width + 2 && bounds.Bottom < TiaView.ViewSize.Height + 2, $"{motion} at {ms} ms: {bounds}");
            }
        }
    });

    [Fact]
    public void Resting_Tia_stops_drawing_frames() => Ui.Run(() =>
    {
        var tia = new TiaView();
        tia.Show(MascotMood.Happy);
        Assert.True(tia.IsMoving);
        tia.Step(TimeSpan.FromSeconds(1));
        Assert.Equal(TiaMotion.Idle, tia.Motion);
        tia.Step(TimeSpan.FromSeconds(13));
        Assert.False(tia.IsMoving);
    });

    [Fact]
    public async Task Pointing_sends_the_brush_out_on_the_cord_and_paints_the_target_left_to_right() => await Ui.RunAsync(async () =>
    {
        var monitor = OffscreenStage.Screen(1920, 1080, 1.25, -1920, 0);
        var stage = new OffscreenStage(monitor, OffscreenStage.Screen()) { MotionEnabled = true };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Talking);
        layer.MoveTia(new(400, 700));
        var target = new PixelRect(-600, 300, 110, 36);

        var pointing = layer.PointAtAsync(target, "Căn giữa", default);
        var canvas = Assert.Single(layer.Canvases, c => !c.IsEmpty);
        Assert.Same(monitor, canvas.Monitor);
        // Tia stays where she is; only the brush travels.
        Assert.Equal(new PixelPoint(400, 700), new PixelPoint(layer.TiaBody.X, layer.TiaBody.Y));
        var pad = (int)Math.Round(CanvasView.StrokePad * 1.25);
        Assert.Equal(new PixelRect(-600 - pad, 300 - pad, 110 + pad * 2, 36 + pad * 2), canvas.Stroke);
        layer.StepPaint(.25);
        Assert.Equal(0, canvas.Painted);
        Assert.True(canvas.BrushTip!.Value.X > -600 - pad, $"{canvas.BrushTip}");
        layer.StepPaint(.75);
        Assert.Equal(.5, canvas.Painted, 3);
        Assert.InRange(canvas.BrushTip!.Value.X, -600, -600 + 110);
        Assert.False(pointing.IsCompleted);
        layer.StepPaint(1);
        await pointing;
        Assert.Equal(1, canvas.Painted);
        Assert.Equal(new PixelPoint(400, 700), new PixelPoint(layer.TiaBody.X, layer.TiaBody.Y));
        // She holds the cord as she is, talking on.
        Assert.Equal(MascotMood.Talking, layer.Tia.Mood);

        // Dragged elsewhere, she keeps the stroke and the cord follows her.
        layer.MoveTia(new(500, 600));
        Assert.True(layer.IsPointing);
        Assert.Equal(1, canvas.Painted);

        // Put to rest, she stays in sight while the brush is out.
        layer.SetMood(MascotMood.Idle);
        Assert.Equal(MascotMood.Idle, layer.Tia.Mood);
        Assert.True(layer.IsPointing);
        layer.EndPointing();
        Assert.Equal(MascotMood.Hidden, layer.Tia.Mood);
        Assert.Null(stage.Visible(SurfaceLayer.Canvas));
    });

    [Fact]
    public async Task Cancelling_or_replacing_a_flight_never_leaves_a_task_hanging() => await Ui.RunAsync(async () =>
    {
        var stage = new OffscreenStage { MotionEnabled = true };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Talking);
        using var cancel = new CancellationTokenSource();
        var first = layer.PointAtAsync(new(100, 100, 50, 20), "a", cancel.Token);
        cancel.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => first);
        await Ui.Settle();
        Assert.False(layer.IsPointing);

        var second = layer.PointAtAsync(new(100, 100, 50, 20), "b", default);
        var third = layer.PointAtAsync(new(1500, 900, 50, 20), "c", default);
        await second;
        Assert.False(third.IsCompleted);
        layer.StepPaint(1);
        await third;
        Assert.True(layer.IsPointing);
    });

    [Fact]
    public void Marks_go_to_the_monitor_they_are_on_and_labels_never_overlap() => Ui.Run(() =>
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1.5, -1920, 0), right = OffscreenStage.Screen();
        var stage = new OffscreenStage(left, right);
        using var layer = new ScreenLayer(stage);
        var kinds = Enum.GetValues<MarkKind>();
        layer.ShowMarks([.. kinds.Select((k, i) => new CanvasMark(k, new(300 + i * 30, 300, 120, 40), "Nhãn " + k, null)), new(MarkKind.Box, new(-800, 400, 100, 40), "2", Colors.Blue)]);

        var canvases = layer.Canvases.ToDictionary(c => c.Monitor);
        Assert.Single(canvases[left].Labels);
        var labels = canvases[right].Labels;
        Assert.Equal(kinds.Length, labels.Count);
        for (var i = 0; i < labels.Count; i++)
            for (var j = i + 1; j < labels.Count; j++) Assert.False(Placement.Overlap(labels[i], labels[j]), $"{kinds[i]} and {kinds[j]}");

        layer.ShowMarks([]);
        Assert.Null(stage.Visible(SurfaceLayer.Canvas));
    });

    [Fact]
    public void A_box_is_drawn_exactly_around_its_target_at_every_scale() => Ui.Run(() =>
    {
        foreach (var scale in new[] { 1, 1.25, 1.5 })
        {
            var monitor = OffscreenStage.Screen(1200, 800, scale, -1200, -100);
            var stage = new OffscreenStage(monitor);
            using var layer = new ScreenLayer(stage);
            layer.ShowMarks([new(MarkKind.Highlight, new(-900, 200, 200, 100), null, null)]);
            var image = stage.Picture(monitor);
            Assert.Equal(Ui.At(image, 10, 10), Ui.At(image, 296, 350));
            Assert.NotEqual(Ui.At(image, 10, 10), Ui.At(image, 304, 350));
            Assert.NotEqual(Ui.At(image, 10, 10), Ui.At(image, 496, 396));
            Assert.Equal(Ui.At(image, 10, 10), Ui.At(image, 504, 396));
        }
    });

    [Fact]
    public void A_long_trail_is_continuous_and_clears() => Ui.Run(() =>
    {
        var monitor = OffscreenStage.Screen(1000, 700, 1.25, -1000, 0);
        var stage = new OffscreenStage(monitor);
        using var layer = new ScreenLayer(stage);
        var points = Enumerable.Range(0, 900).Select(i => new PixelPoint(-900 + i * 800 / 900, 350)).ToArray();
        foreach (var chunk in points.Chunk(7)) layer.AddTrail(chunk);
        var image = stage.Picture(monitor);
        for (var x = 105; x < 890; x += 5) Assert.Equal(Ink.OrangeColor, Ui.At(image, x, 350));
        layer.ClearTrail();
        Assert.Null(stage.Visible(SurfaceLayer.Canvas));
    });

    [Fact]
    public void The_glow_follows_the_cursor_and_Tia_stays_with_an_open_panel() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Listening);
        layer.SetGlow(true);
        var glow = stage.Visible(SurfaceLayer.Glow)!;
        Assert.Equal(stage.Cursor, glow.Bounds.Center);
        Assert.False(layer.TiaBody.Contains(stage.Cursor!.Value));
        layer.SetGlow(false);

        layer.HasPanel = true;
        var before = layer.TiaBody;
        stage.Cursor = new(200, 200);
        layer.SetGlow(true);
        Assert.Equal(before, layer.TiaBody);
        layer.SetGlow(false);
        Assert.Null(stage.Visible(SurfaceLayer.Glow));
    });

    [Fact]
    public void A_small_shake_is_a_click_and_a_drag_is_not() => Ui.Run(() =>
    {
        var stage = new OffscreenStage();
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        int clicks = 0, drags = 0;
        layer.TiaClicked += () => clicks++;
        layer.TiaMoved += () => drags += layer.IsTravelling ? 0 : 1;
        layer.BeginDrag(new(500, 500));
        layer.DragTo(new(503, 502));
        layer.EndDrag();
        Assert.Equal((1, 0), (clicks, drags));
        var before = layer.TiaBody;
        layer.BeginDrag(new(500, 500));
        layer.DragTo(new(400, 450));
        layer.EndDrag();
        Assert.Equal((1, 1), (clicks, drags));
        Assert.Equal((before.X - 100, before.Y - 50), (layer.TiaBody.X, layer.TiaBody.Y));
    });

    [Fact]
    public void Unplugging_a_monitor_brings_Tia_back_and_redraws_marks() => Ui.Run(() =>
    {
        MonitorArea left = OffscreenStage.Screen(1920, 1080, 1, -1920, 0), right = OffscreenStage.Screen();
        var stage = new OffscreenStage(left, right) { Cursor = new(-900, 500) };
        using var layer = new ScreenLayer(stage);
        layer.SetMood(MascotMood.Idle);
        layer.ShowMarks([new(MarkKind.Box, new(100, 100, 50, 50), null, null)]);
        stage.ChangeDisplay(right);
        Assert.True(layer.TiaBody.X >= 0);
        Assert.Same(right, Assert.Single(layer.Canvases).Monitor);
        Assert.NotNull(stage.Visible(SurfaceLayer.Canvas));
    });

    [Fact]
    public void Paint_smears_past_its_edge_and_is_cached() => Ui.Run(() =>
    {
        var (image, area) = Smudge.Large.Render(new Rect(0, 0, 86, 23), 1, d => d.DrawRectangle(Ink.Orange, null, new Rect(0, 0, 86, 23)));
        var pixels = Ui.Pixels(image);
        byte Alpha(double x, double y) => pixels[((int)(y - area.Y) * image.PixelWidth + (int)(x - area.X)) * 4 + 3];
        Assert.Equal(255, Alpha(43, 12));
        var outside = Enumerable.Range(0, 86).Count(x => Alpha(x, -2) is > 20 and < 255) + Enumerable.Range(0, 23).Count(y => Alpha(-4, y) is > 20 and < 255);
        Assert.True(outside > 15, $"Only {outside} soft pixels outside the shape.");
    });
}

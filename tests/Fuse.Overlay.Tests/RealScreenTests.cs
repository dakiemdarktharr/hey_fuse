using System.Windows;
using System.Windows.Input;
using Fuse.Contracts;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Tests;

/// <summary>What went wrong on a real screen with 0.5.0: marks left behind, a review that jumped, and labels and the wait on top of what they are about.</summary>
public partial class OverlayTests
{
    private static readonly ScreenMark[] GuideMarks =
    [
        new(MarkKind.Box, new(20, 200, 160, 40), "BOOK NOW!", null),
        new(MarkKind.Box, new(20, 150, 300, 40), "Thanh liên hệ", null),
    ];

    private static Task ShowGuide(Desk desk)
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Bấm công cụ Text rồi sửa hai chỗ này.");
        desk.Overlay.ShowMarks(Samples.Region, GuideMarks);
        return Ui.Settle();
    }

    [Fact]
    public Task Closing_the_answer_takes_its_marks_away_by_the_close_button_or_Escape() => OnUi(async desk =>
    {
        await ShowGuide(desk);
        Assert.Equal(2, desk.Overlay.Layer.Marks.Count);
        All<PaperButton>(desk.Panel!).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Close").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Empty(desk.Overlay.Layer.Marks);
        Assert.All(desk.Overlay.Layer.Canvases, c => Assert.True(c.IsEmpty));

        await ShowGuide(desk);
        desk.Key(Key.Escape);
        await Ui.Settle();
        Assert.Null(desk.Panel);
        Assert.Empty(desk.Overlay.Layer.Marks);
    });

    [Fact]
    public Task Calling_Fuse_again_takes_away_marks_left_from_the_last_answer() => OnUi(async desk =>
    {
        await ShowGuide(desk);
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Empty(desk.Overlay.Layer.Marks);
        desk.Overlay.SetCursorGlow(false);
    });

    [Fact]
    public void A_label_stays_off_what_other_marks_point_at() => Ui.Run(() =>
    {
        var stage = new OffscreenStage(OffscreenStage.Screen(1920, 1200, 1.38));
        using var layer = new ScreenLayer(stage);
        // A button right under a bar, as on a flyer: the button's label must not go up onto the bar, nor either onto its own.
        PixelRect bar = new(300, 250, 420, 56), button = new(300, 320, 220, 56);
        layer.ShowMarks([new(MarkKind.Box, button, "BOOK NOW!", null), new(MarkKind.Box, bar, "Thanh liên hệ", null)]);
        var labels = layer.Canvases.Single().Labels;
        Assert.Equal(2, labels.Count);
        foreach (var label in labels)
            foreach (var target in new[] { bar, button }) Assert.False(Placement.Overlap(label, target), $"{label} on {target}");
    });

    [Fact]
    public Task The_wait_goes_beside_the_area_just_circled_not_over_it() => OnUi(async desk =>
    {
        PixelRect loop = new(700, 400, 420, 320);
        desk.Overlay.SetCursorGlow(true);
        // Tia follows the pointer, so she ends the loop on its edge.
        desk.Overlay.Layer.MoveTia(new(760, 460));
        for (var i = 0; i <= 64; i++)
        {
            var a = i / 64.0 * 2 * Math.PI;
            desk.Overlay.AddTrailPoint(new(loop.X + loop.Width / 2 + (int)(loop.Width / 2 * Math.Cos(a)), loop.Y + loop.Height / 2 + (int)(loop.Height / 2 * Math.Sin(a))));
        }
        desk.Overlay.ClearTrail();
        desk.Overlay.SetCursorGlow(false);
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.Contains(Words.Get("Thinking"), desk.Words);
        Assert.False(Placement.Overlap(desk.Overlay.Host.Placed.Bounds, loop), $"{desk.Overlay.Host.Placed.Bounds}");
        Assert.False(Placement.Overlap(desk.Overlay.Layer.TiaBody, loop));

        // The loop is used once: the next answer, asked by voice, stays where Tia is.
        desk.Overlay.Layer.MoveTia(new(100, 100));
        desk.Overlay.BeginReply();
        await Ui.Settle();
        Assert.Equal(new PixelPoint(100, 100), new PixelPoint(desk.Overlay.Layer.TiaBody.X, desk.Overlay.Layer.TiaBody.Y));
    });

    // ---- A guide, one step at a time

    private static int? GuideStep(Desk desk) => All<Dab>(desk.Panel!).SingleOrDefault(d => System.Windows.Automation.AutomationProperties.GetAutomationId(d) == "GuideStep")?.Number;

    private static async Task Step(Desk desk, string line, PixelRect target)
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply(line);
        await desk.Overlay.PointAtAsync(target, line);
        await Ui.Settle();
    }

    [Fact]
    public Task A_guide_step_is_one_line_its_number_and_Next_with_the_target_painted() => OnUi(async desk =>
    {
        desk.Overlay.SetMood(MascotMood.Talking);
        PixelRect text = new(400, 80, 36, 36), color = new(900, 80, 36, 36);
        await Step(desk, "Bấm công cụ Text", text);
        Assert.Equal(1, GuideStep(desk));
        Assert.Equal(["Bấm công cụ Text", "Tiếp"], desk.Words.Split(" | ").Where(w => w.Length > 1 && w != "Đóng"));
        Assert.Equal(["NextStep"], PanelActions(desk).Where(id => id != "Close"));
        var canvas = Assert.Single(desk.Overlay.Layer.Canvases, c => !c.IsEmpty);
        Assert.Equal(1, canvas.Painted);
        Assert.True(canvas.Stroke!.Value.X < text.X && canvas.Stroke.Value.X + canvas.Stroke.Value.Width > text.X + text.Width);
        // Nothing but the stroke: no label beside it.
        Assert.Empty(canvas.Labels);

        desk.Press("Tiếp");
        await Step(desk, "Chọn ô màu nâu", color);
        Assert.Equal(2, GuideStep(desk));
        Assert.True(Placement.Overlap(canvas.Stroke!.Value, color));
        Assert.False(Placement.Overlap(canvas.Stroke!.Value, text));

        // Closing the guide takes the stroke away; a new question starts again from one.
        All<PaperButton>(desk.Panel!).Single(b => System.Windows.Automation.AutomationProperties.GetAutomationId(b) == "Close").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
        await Ui.Settle();
        Assert.False(desk.Overlay.Layer.IsPointing);
        Assert.All(desk.Overlay.Layer.Canvases, c => Assert.True(c.IsEmpty));
        await Step(desk, "Bấm công cụ Text", text);
        Assert.Equal(1, GuideStep(desk));
    });

    [Fact]
    public Task An_answer_that_points_at_nothing_keeps_its_usual_buttons() => OnUi(async desk =>
    {
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Màu cam hợp với thương hiệu.");
        await Ui.Settle();
        Assert.Null(GuideStep(desk));
        Assert.Contains("NewConversation", PanelActions(desk));
    });

    [Fact]
    public Task The_review_keeps_its_top_when_tabs_change() => OnUi(async desk =>
    {
        // Low on the screen, so the review hangs above Tia.
        var region = Samples.Region with { ScreenBounds = new(60, 760, 400, 300) };
        desk.Overlay.BeginReply();
        desk.Overlay.ShowReview(Samples.Review, region);
        await Ui.Settle();
        Assert.Equal(PanelSide.Above, desk.Overlay.Host.Placed.Side);
        var panel = desk.Panel!;
        double Top()
        {
            desk.Stage.Visible(SurfaceLayer.Panel)!.Picture(1);
            return panel.TranslatePoint(default, (UIElement)panel.Parent).Y;
        }
        var top = Top();
        foreach (var tab in new[] { "Màu", "Bố cục", "Lỗi", "Màu" })
        {
            desk.Press(tab);
            Assert.Equal(top, Top(), 1);
        }
    });
}

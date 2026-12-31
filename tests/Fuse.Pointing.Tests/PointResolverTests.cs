using Fuse.Contracts;

namespace Fuse.Pointing.Tests;

public class PointResolverTests
{
    private static readonly PixelRect Monitor = new(0, 0, 1920, 1200);
    private static readonly UiElement Save = new(1, "Button", "Save (Ctrl+S)", new(100, 100, 24, 24));
    private static readonly UiElement Undo = new(2, "Button", "Undo", new(128, 100, 24, 24));
    private static readonly UiElement Layer = new(3, "ListItem", "Layer 1", new(20, 300, 400, 30));
    private static readonly UiElement Panel = new(4, "Custom", "Canvas", new(500, 150, 1400, 1000));

    private static PixelRect Resolve(PixelPoint image, string label, int? id = null, Screenshot? shot = null, params UiElement[] elements) =>
        new PointResolver().Resolve(new ScreenContext(shot ?? new Screenshot([], 1920, 1200, Monitor), new ForegroundApp(1, "app", "", DesignApp.Unknown, null),
            elements.Length > 0 ? elements : [Save, Undo, Layer, Panel]), new PointTarget(id, image, label));

    private static PixelRect Bare(int x, int y) => new(x, y, 1, 1);

    [Fact]
    public void The_control_the_model_named_wins_over_its_point() => Assert.Equal(Undo.Bounds, Resolve(new(900, 900), "Save", id: 2));

    [Fact]
    public void A_named_control_may_be_large() => Assert.Equal(Panel.Bounds, Resolve(new(0, 0), "", id: 4));

    [Fact]
    public void An_id_that_is_not_in_the_list_falls_back_to_the_point() => Assert.Equal(Bare(900, 900), Resolve(new(900, 900), "Headline", id: 99));

    [Fact]
    public void A_matching_name_nearby_beats_the_control_under_the_point() => Assert.Equal(Save.Bounds, Resolve(new(135, 110), "Save"));

    [Fact]
    public void A_matching_name_far_away_is_something_else() => Assert.Equal(Bare(900, 900), Resolve(new(900, 900), "Save"));

    [Fact]
    public void An_unknown_label_takes_the_small_control_under_the_point() => Assert.Equal(Undo.Bounds, Resolve(new(150, 102), "Hoàn tác"));

    [Fact]
    public void A_point_just_beside_a_small_control_takes_it() => Assert.Equal(Undo.Bounds, Resolve(new(156, 110), "Hoàn tác"));

    [Fact]
    public void A_point_a_little_further_away_stays() => Assert.Equal(Bare(165, 110), Resolve(new(165, 110), "Hoàn tác"));

    [Fact]
    public void A_point_inside_a_large_container_stays() => Assert.Equal(Bare(1200, 650), Resolve(new(1200, 650), "Canvas"));

    [Fact]
    public void The_middle_of_a_row_is_the_row_but_its_end_is_something_in_it()
    {
        Assert.Equal(Layer.Bounds, Resolve(new(230, 315), "hàng này"));
        Assert.Equal(Bare(410, 315), Resolve(new(410, 315), "eye icon"));
    }

    [Fact]
    public void Works_on_a_shrunken_capture_of_a_monitor_left_of_the_primary()
    {
        var shot = new Screenshot([], 2576, 1449, new PixelRect(-3840, 0, 3840, 2160));
        var button = new UiElement(1, "Button", "Export", new(-1940, 1060, 48, 48));
        Assert.Equal(button.Bounds, Resolve(shot.ToImage(button.Bounds.Center), "Xuất", shot: shot, elements: button));
    }

    [Fact]
    public void A_control_reaching_past_the_monitor_is_cut_at_its_edge() =>
        Assert.Equal(new PixelRect(0, 500, 20, 24), Resolve(new(0, 0), "", id: 1, elements: new UiElement(1, "Button", "Pin", new(-10, 500, 30, 24))));

    [Theory]
    [InlineData("Save", "Save (Ctrl+S)", true)]
    [InlineData("Save", "Save As...", true)]
    [InlineData("Save", "Autosave", false)]
    [InlineData("chèn ảnh", "Chèn Ảnh", true)]
    [InlineData("Đổi màu", "doi mau nen", true)]
    [InlineData("", "Save", false)]
    [InlineData("...", "Save", false)]
    public void Compares_names_by_whole_words(string a, string b, bool same) =>
        Assert.Equal(same, PointResolver.IsSameName(PointResolver.Normalize(a), PointResolver.Normalize(b)));

    /// <summary>Some apps cut a name at a fixed length, which can go through an emoji.</summary>
    [Fact]
    public void A_name_with_half_an_emoji_is_compared_like_any_other() => Assert.Equal("save", PointResolver.Normalize("Save \ud83d"));
}

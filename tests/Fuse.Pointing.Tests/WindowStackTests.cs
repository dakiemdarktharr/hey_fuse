using Fuse.Contracts;

namespace Fuse.Pointing.Tests;

public class WindowStackTests
{
    private static readonly PixelRect Monitor = new(0, 0, 1920, 1200);

    private static TopWindow Window(nint handle, PixelRect bounds, nint owner = 0, int process = 1, bool layered = false) =>
        new(handle, owner == 0 ? handle : owner, process, "", "", bounds, layered);

    [Fact]
    public void The_topmost_window_at_the_point_is_the_one_meant()
    {
        var stack = new WindowStack([Window(2, new(100, 100, 200, 200)), Window(1, Monitor, process: 2)], _ => 0);
        Assert.Equal(2, stack.At(new(150, 150))!.Handle);
        Assert.Equal(1, stack.At(new(500, 500))!.Handle);
        Assert.Null(stack.At(new(-5, 0)));
    }

    [Fact]
    public void A_click_through_overlay_hides_nothing()
    {
        var app = Window(1, Monitor);
        var stack = new WindowStack([Window(9, Monitor, process: 9, layered: true), app], _ => 1);
        Assert.Equal(app, stack.At(new(10, 10)));
        Assert.True(stack.IsVisibleAt(app, new(10, 10)));
    }

    [Fact]
    public void Controls_under_another_window_are_not_visible()
    {
        var app = Window(1, Monitor);
        var stack = new WindowStack([Window(2, new(0, 0, 300, 300), process: 2), app], _ => 0);
        Assert.False(stack.IsVisibleAt(app, new(10, 10)));
        Assert.True(stack.IsVisibleAt(app, new(400, 10)));
    }

    [Fact]
    public void Menus_and_dialogs_belong_to_their_main_window_but_a_second_document_does_not()
    {
        var main = Window(1, Monitor);
        var menu = Window(2, new(10, 10, 100, 100), owner: 1);
        var stack = new WindowStack([menu, Window(3, Monitor), main, Window(4, new(5000, 0, 100, 100), owner: 1)], _ => 0);
        Assert.Equal([menu, main], stack.Family(main, Monitor));
    }

    [Fact]
    public void Menus_come_first_then_controls_by_distance_then_text()
    {
        FoundControl[] found =
        [
            new(1, "Text", "Title", new(100, 100, 10, 10)), new(1, "Button", "Far", new(900, 900, 10, 10)),
            new(1, "Button", "Near", new(110, 110, 10, 10)), new(0, "MenuItem", "Copy", new(1500, 900, 10, 10)),
        ];
        var ordered = ScreenReader.Order(found, new(100, 100));
        Assert.Equal(["Copy", "Near", "Far", "Title"], ordered.Select(e => e.Name));
        Assert.Equal([1, 2, 3, 4], ordered.Select(e => e.Id));
    }
}

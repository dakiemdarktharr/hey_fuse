namespace Fuse.FreeStyle.Tests;

public class ControlsTests
{
    private static readonly Node Page = new("Document", "Untitled", Address: "https://www.figma.com/design/abc?x=1"), Window = new("Window", "Untitled - Google Chrome");
    private static Control At(params Node[] upwards) => Controls.Describe(upwards, isPointed: true)!.Value;

    [Theory]
    [InlineData("Group")]
    [InlineData("Text")]
    [InlineData("Image")]
    [InlineData("Custom")]
    [InlineData("Pane")]
    public void Anything_that_can_be_pressed_counts_as_a_button(string kind)
    {
        var publish = new Node(kind, "Publish", CanInvoke: true);
        Assert.Equal(new("Button", "Publish", Site: "https://www.figma.com"), At(publish, Page, Window));
        Assert.Equal("Button", Controls.Describe([publish, Page, Window], isPointed: false)!.Value.Kind);
    }

    [Fact]
    public void Words_and_pictures_take_the_button_they_are_in()
    {
        Assert.Equal(("Button", "Delete"), Short(At(new("Text", "Delete"), new("Group", ""), new("Button", ""), Page, Window)));
        Assert.Equal(("Button", "Delete file"), Short(At(new("Text", "Delete"), new("Button", "Delete file"), new("ListItem", "Row"), Page)));
        Assert.Equal(("Button", ""), Short(At(new("Image", "", CanInvoke: true), Page)));
        static (string, string) Short(Control c) => (c.Kind, c.Name);
    }

    [Fact]
    public void A_canvas_without_words_is_told_apart_from_a_button() => Assert.Equal(Controls.Surface, At(new("Group", "", CanInvoke: true), Page, Window).Kind);

    [Fact]
    public void A_nameless_layer_over_a_button_is_that_button()
    {
        var layer = new Node("Group", "", CanInvoke: true);
        Assert.Equal(new("Button", "Publish", Site: "https://www.figma.com"), At(layer, new("Button", "Publish"), Page, Window) with { IsUnderLayer = false });
        Assert.Equal(new("Button", "Delete", Site: "https://www.figma.com"), At(layer, new("Group", ""), layer, new("Group", "Delete", CanInvoke: true), Page, Window) with { IsUnderLayer = false });
        Assert.Equal(Controls.Surface, At(layer, new("Group", "Toolbar"), Page, Window).Kind);
    }

    [Theory]
    [InlineData("ListItem", "Row", "Ask")]
    [InlineData("ListItem", "", "Ask")]
    [InlineData("Button", "Zoom", "Ask")]
    [InlineData("Button", "Pay now", "Refuse")]
    public void What_lies_under_a_nameless_layer_never_makes_it_harmless(string kind, string name, string ruling)
    {
        var control = At(new("Group", "", CanInvoke: true), new(kind, name), Page, Window);
        Assert.Equal(ruling, Gate.Judge(Lines.Parse("click 1 1", 800, 600)!, new([control], Site: "https://www.figma.com")).Ruling.ToString());
    }

    [Fact]
    public void The_keyboard_is_in_one_element_only() =>
        Assert.Equal("Edit", Controls.Describe([new("Edit", "Name"), new("Button", "Pay"), Page], isPointed: false)!.Value.Kind);

    [Fact]
    public void The_tab_decides_the_site_not_a_frame_in_it()
    {
        Assert.Equal("https://www.figma.com", At(new("Edit", ""), new("Document", "Ad", Address: "https://ads.example/"), Page, Window).Site);
        Assert.Null(At(new("Edit", "Address and search bar"), Window).Site);
        Assert.Null(At(new("Text", "Console"), new("Document", "DevTools", Address: "devtools://devtools/bundled/x.html"), Window).Site);
        Assert.Null(At(new("Text", "x"), new("Document", "No address"), Window).Site);
    }

    [Fact]
    public void Nothing_there_is_not_known() => Assert.Null(Controls.Describe([], isPointed: true));
}

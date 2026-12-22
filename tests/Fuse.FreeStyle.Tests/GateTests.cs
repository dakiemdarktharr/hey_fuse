using Fuse.Contracts;

namespace Fuse.FreeStyle.Tests;

public class GateTests
{
    private const string Site = "https://www.figma.com";
    private static readonly Control Nothing = new("Document", "", Site: Site);
    private static Ruling Judge(string line, Surroundings? at = null) => Gate.Judge(Lines.Parse(line, 800, 600)!, at ?? new([Nothing], Nothing)).Ruling;
    private static Surroundings On(string name, string kind = "Button") => new([new(kind, name, Site: Site)], Site: Site);
    private static Surroundings Into(string name = "", string kind = "Edit", bool isPassword = false) => new([], new(kind, name, isPassword));

    [Theory]
    [InlineData("Send")]
    [InlineData("Publish")]
    [InlineData("Share")]
    [InlineData("Delete page")]
    [InlineData("Xóa")]
    [InlineData("Chia sẻ")]
    [InlineData("Đăng bài")]
    public void Sending_publishing_and_deleting_are_asked_about(string name) => Assert.Equal(Ruling.Ask, Judge("click 1 1", On(name)));

    [Theory]
    [InlineData("Pay now")]
    [InlineData("Upgrade to Pro")]
    [InlineData("Start free trial")]
    [InlineData("Log in")]
    [InlineData("Continue with Google")]
    [InlineData("Đăng nhập")]
    [InlineData("Thanh toán")]
    public void Paying_and_signing_in_are_never_done(string name) => Assert.Equal(Ruling.Refuse, Judge("click 1 1", On(name)));

    [Theory]
    [InlineData("Move", "Button")]
    [InlineData("Postcard frame", "Button")]
    [InlineData("How to send and delete messages", "Text")]
    [InlineData("Payload", "TreeItem")]
    [InlineData("Untitled", "Document")]
    public void Everything_else_is_free(string name, string kind) => Assert.Equal(Ruling.Allow, Judge("click 1 1", On(name, kind)));

    [Theory]
    [InlineData("press win+r", "Refuse")]
    [InlineData("press win+l", "Refuse")]
    [InlineData("press alt+f4", "Refuse")]
    [InlineData("press ctrl+w", "Refuse")]
    [InlineData("press ctrl+l", "Refuse")]
    [InlineData("press ctrl+shift+r", "Refuse")]
    [InlineData("press alt+d", "Refuse")]
    [InlineData("press ctrl+d", "Refuse")]
    [InlineData("press ctrl+shift+k", "Refuse")]
    [InlineData("press ctrl+shift+l", "Refuse")]
    [InlineData("press ctrl+shift+h", "Refuse")]
    [InlineData("press ctrl+k", "Refuse")]
    [InlineData("press ctrl+shift+o", "Refuse")]
    [InlineData("press ctrl+f6", "Refuse")]
    [InlineData("press f6", "Refuse")]
    [InlineData("press f", "Allow")]
    [InlineData("press ctrl+enter", "Ask")]
    [InlineData("press delete", "Ask")]
    [InlineData("press backspace", "Ask")]
    [InlineData("press ctrl+x", "Ask")]
    [InlineData("press ctrl+z", "Allow")]
    [InlineData("press ctrl+v", "Allow")]
    [InlineData("press shift+1", "Allow")]
    [InlineData("press enter", "Allow")]
    public void Keys(string line, string ruling) => Assert.Equal(ruling, Judge(line, new([], Nothing, Site)).ToString());

    [Fact]
    public void Typing_never_reaches_a_password_or_a_card()
    {
        Assert.Equal(Ruling.Refuse, Judge("type \"hello\"", Into(isPassword: true)));
        Assert.Equal(Ruling.Refuse, Judge("type \"1\"", Into("Card number")));
        Assert.Equal(Ruling.Refuse, Judge("type \"4242 4242 4242 4242\""));
        Assert.Equal(Ruling.Allow, Judge("type \"1440\"", Into("Width")));
        Assert.Equal(Ruling.Allow, Judge("type \"0000000000000000\""));
    }

    [Fact]
    public void Enter_in_a_message_box_sends_so_it_is_asked_about()
    {
        var box = Into("Add a comment");
        Assert.Equal(Ruling.Ask, Judge("press enter", box));
        Assert.Equal(Ruling.Allow, Judge("type \"hi\"", box));
    }

    [Fact]
    public void Backspace_right_after_typing_only_corrects() => Assert.Equal(Ruling.Allow, Judge("press backspace", new([], Nothing, JustTyped: true)));

    [Theory]
    [InlineData("chrome", DesignApp.FigmaWeb, "Allow")]
    [InlineData("POWERPNT", DesignApp.PowerPoint, "Allow")]
    [InlineData("mspaint", DesignApp.Unknown, "Allow")]
    [InlineData("chrome", DesignApp.Unknown, "Ask")]
    [InlineData("Code", DesignApp.Unknown, "Ask")]
    [InlineData("explorer", DesignApp.Unknown, "Refuse")]
    [InlineData("WindowsTerminal", DesignApp.Unknown, "Refuse")]
    [InlineData("SystemSettings", DesignApp.Unknown, "Refuse")]
    [InlineData("Fuse", DesignApp.Unknown, "Refuse")]
    [InlineData("", DesignApp.Unknown, "Refuse")]
    public void Unknown_programs_are_asked_about_and_some_are_out_of_bounds(string process, DesignApp app, string ruling) => Assert.Equal(ruling, Gate.WorkIn(process, app).ToString());

    [Fact]
    public void Keys_press_the_button_they_land_on()
    {
        Assert.Equal(Ruling.Ask, Judge("press enter", Into("Publish", "Button")));
        Assert.Equal(Ruling.Ask, Judge("press space", Into("Delete", "Button")));
        Assert.Equal(Ruling.Refuse, Judge("type \" \"", Into("Buy now", "Button")));
        Assert.Equal(Ruling.Allow, Judge("press enter", Into("Width")));
    }

    [Fact]
    public void A_drag_is_judged_at_both_ends()
    {
        Assert.Equal(Ruling.Ask, Judge("drag 1 1 90 90", new([Nothing, new("Button", "Delete")])));
        Assert.Equal(Ruling.Refuse, Judge("drag 1 1 90 90", new([new("Button", "Pay"), Nothing])));
        Assert.Equal(Ruling.Allow, Judge("drag 1 1 90 90", new([Nothing, Nothing])));
    }

    [Fact]
    public void The_browser_around_the_page_is_not_touched()
    {
        var bar = new Control("Edit", "Address and search bar");
        Assert.Equal(Ruling.Refuse, Judge("click 1 1", new([bar], Site: Site)));
        Assert.Equal(Ruling.Refuse, Judge("type \"evil.example\"", new([], bar, Site)));
        Assert.Equal(Ruling.Allow, Judge("click 1 1", new([new("Pane", "")])));
    }

    [Fact]
    public void Something_nameless_is_pressed_freely_only_in_an_editor()
    {
        var canvas = new Control(Controls.Surface, "", Site: Site);
        Assert.Equal(Ruling.Allow, Judge("click 1 1", new([canvas], Site: Site, IsEditor: true)));
        Assert.Equal(Ruling.Ask, Judge("click 1 1", new([canvas], Site: Site)));
        Assert.Equal(Ruling.Ask, Judge("press space", new([], canvas, Site)));
    }

    [Theory]
    [InlineData("https://www.figma.com", DesignApp.FigmaWeb)]
    [InlineData("https://canva.com", DesignApp.Canva)]
    [InlineData("https://figma.com.evil.example", DesignApp.Unknown)]
    [InlineData("https://notfigma.com", DesignApp.Unknown)]
    public void The_address_says_which_app_it_is(string site, DesignApp app) => Assert.Equal(app, Gate.AppOn(site));

    [Fact]
    public void Another_site_is_not_the_page()
    {
        var other = Nothing with { Site = "https://accounts.example.com" };
        Assert.Equal(Ruling.Refuse, Judge("click 1 1", new([other], Site: Site)));
        Assert.Equal(Ruling.Refuse, Judge("paste", new([], other, Site)));
        Assert.Equal(Ruling.Allow, Judge("paste", new([], Nothing, Site)));
    }

    [Theory]
    [InlineData("press a")]
    [InlineData("press ctrl+v")]
    [InlineData("press shift+insert")]
    [InlineData("press enter")]
    [InlineData("paste")]
    [InlineData("type \"x\"")]
    public void Nothing_gets_into_a_secret_field_by_any_way(string line)
    {
        Assert.Equal(Ruling.Refuse, Judge(line, Into(isPassword: true)));
        Assert.Equal(Ruling.Refuse, Judge(line, Into("Card number")));
    }

    [Fact]
    public void A_secret_field_can_be_left()
    {
        Assert.Equal(Ruling.Allow, Judge("press tab", Into(isPassword: true)));
        Assert.Equal(Ruling.Allow, Judge("press escape", Into(isPassword: true)));
    }

    [Fact]
    public void A_name_that_is_missing_or_endless_hides_nothing()
    {
        Assert.Equal(Ruling.Ask, Judge("click 1 1", On("")));
        Assert.Equal(Ruling.Ask, Judge("click 1 1", On(new string('a', 200) + " publish")));
    }
}

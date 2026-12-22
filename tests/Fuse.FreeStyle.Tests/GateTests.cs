namespace Fuse.FreeStyle.Tests;

public class GateTests
{
    private static Ruling Judge(string line, Surroundings? at = null) => Gate.Judge(Lines.Parse(line, 800, 600)!, at ?? new()).Ruling;
    private static Surroundings On(string name, string kind = "Button") => new(kind, name, IsBrowser: true);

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
    [InlineData("", "Button")]
    public void Everything_else_is_free(string name, string kind) => Assert.Equal(Ruling.Allow, Judge("click 1 1", On(name, kind)));

    [Theory]
    [InlineData("press win+r", "Refuse")]
    [InlineData("press win+l", "Refuse")]
    [InlineData("press alt+f4", "Refuse")]
    [InlineData("press ctrl+w", "Refuse")]
    [InlineData("press ctrl+l", "Refuse")]
    [InlineData("press ctrl+shift+r", "Refuse")]
    [InlineData("press ctrl+enter", "Ask")]
    [InlineData("press delete", "Ask")]
    [InlineData("press backspace", "Ask")]
    [InlineData("press ctrl+x", "Ask")]
    [InlineData("press ctrl+z", "Allow")]
    [InlineData("press ctrl+v", "Allow")]
    [InlineData("press shift+1", "Allow")]
    [InlineData("press enter", "Allow")]
    public void Keys(string line, string ruling) => Assert.Equal(ruling, Judge(line, new(IsBrowser: true)).ToString());

    [Fact]
    public void Typing_never_reaches_a_password_or_a_card()
    {
        Assert.Equal(Ruling.Refuse, Judge("type \"hello\"", new(IsPassword: true)));
        Assert.Equal(Ruling.Refuse, Judge("type \"1\"", new(FocusName: "Card number")));
        Assert.Equal(Ruling.Refuse, Judge("type \"4242 4242 4242 4242\""));
        Assert.Equal(Ruling.Allow, Judge("type \"1440\"", new(FocusName: "Width")));
        Assert.Equal(Ruling.Allow, Judge("type \"0000000000000000\""));
    }

    [Fact]
    public void Enter_in_a_message_box_sends_so_it_is_asked_about()
    {
        var box = new Surroundings(FocusName: "Add a comment");
        Assert.Equal(Ruling.Ask, Judge("press enter", box));
        Assert.Equal(Ruling.Ask, Judge("type \"hi\\n\"", box));
        Assert.Equal(Ruling.Allow, Judge("type \"hi\"", box));
    }

    [Fact]
    public void Backspace_right_after_typing_only_corrects() => Assert.Equal(Ruling.Allow, Judge("press backspace", new(JustTyped: true)));

    [Theory]
    [InlineData("chrome", true)]
    [InlineData("POWERPNT", true)]
    [InlineData("mspaint", true)]
    [InlineData("explorer", false)]
    [InlineData("WindowsTerminal", false)]
    [InlineData("powershell", false)]
    [InlineData("SystemSettings", false)]
    [InlineData("Fuse", false)]
    [InlineData("", false)]
    public void Some_programs_are_out_of_bounds(string process, bool may) => Assert.Equal(may, Gate.MayWorkIn(process));
}

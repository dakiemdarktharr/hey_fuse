namespace Fuse.FreeStyle.Tests;

public class LinesTests
{
    private static Act? Parse(string line) => Lines.Parse(line, 800, 600);

    [Theory]
    [InlineData("click 10 20", "At = Spot { Element = , X = 10, Y = 20 }, Button = Left, Count = 1, Shift = False")]
    [InlineData("- click(10, 20)", "X = 10, Y = 20 }, Button = Left, Count = 1")]
    [InlineData("3. double 10,20", "Count = 2")]
    [InlineData("rightclick 10 20", "Button = Right")]
    [InlineData("click #7 Save", "Element = 7")]
    [InlineData("click #7 Right", "Button = Left")]
    [InlineData("click #7 Right align", "Element = 7")]
    [InlineData("click #7 right", "Button = Right")]
    [InlineData("click #7 X2", "Count = 2")]
    [InlineData("click 10 20 Right", "Button = Right")]
    [InlineData("click 10 20 shift x3", "Count = 3, Shift = True")]
    [InlineData("`press Ctrl+Shift+V`", "Press")]
    [InlineData("sleep 300", "Wait { ")]
    [InlineData("paste design", "Paste")]
    [InlineData("drag 1 2 3 4 shift", "Shift = True")]
    [InlineData("scroll 5 5 0 -3", "Down = -3")]
    [InlineData("done “All set.”", "Text = All set.")]
    [InlineData("ask \"Publish it?\"", "Question = Publish it?")]
    public void Commands_are_understood_however_they_are_dressed(string line, string part) => Assert.Contains(part, Parse(line)!.ToString());

    [Theory]
    [InlineData("")]
    [InlineData("# a note")]
    [InlineData("I will click the button now.")]
    [InlineData("Click the blue button")]
    [InlineData("Type the headline into the box")]
    [InlineData("Done with the header, next the footer")]
    public void Prose_is_not_a_command(string line) => Assert.Null(Parse(line));

    [Theory]
    [InlineData("click 900 20", "outside the picture")]
    [InlineData("click -1 20", "outside the picture")]
    [InlineData("click", "needs X Y")]
    [InlineData("click 10 20 hard", "unknown click option")]
    [InlineData("type hello", "quoted")]
    [InlineData("type \"hello", "never ends")]
    [InlineData("press ctrl", "unknown key")]
    [InlineData("press ctrl+a+b", "unknown key")]
    [InlineData("press hyper+x", "unknown key")]
    [InlineData("wait 60000", "wait takes")]
    [InlineData("scroll 1 1 0 500", "at most")]
    public void A_broken_command_does_nothing_and_says_why(string line, string reason) =>
        Assert.Contains(reason, Assert.IsType<Act.Rejected>(Parse(line)).Reason);

    [Fact]
    public void Text_keeps_its_quotes_and_line_breaks()
    {
        Assert.Equal("a \"b\"\nc\\", Assert.IsType<Act.Type>(Parse("""type "a \"b\"\nc\\" """)).Text);
        Assert.IsType<Act.Rejected>(Parse($"type \"{new string('a', 2001)}\""));
    }

    [Theory]
    [InlineData("type \"Don’t stop\"", "Don’t stop")]
    [InlineData("type “Don’t stop”", "Don’t stop")]
    [InlineData("type \"She said “hi”\"", "She said “hi”")]
    [InlineData("type „Xin chào“", "Xin chào")]
    [InlineData("type(‘It’s’)", "It’s")]
    [InlineData("type “a \\”b\\””", "a ”b”")]
    public void Typographic_quotes_in_a_text_are_typed_as_they_are(string line, string text) => Assert.Equal(text, Assert.IsType<Act.Type>(Parse(line)).Text);

    [Fact]
    public void Keys_come_out_with_modifiers_first()
    {
        Assert.Equal(["ctrl", "shift", "v"], Assert.IsType<Act.Press>(Parse("press shift+v+control")).Keys);
        Assert.Equal(["ctrl", "="], Assert.IsType<Act.Press>(Parse("press ctrl++")).Keys);
        Assert.Equal(["esc"], Assert.IsType<Act.Press>(Parse("press Escape")).Keys);
    }
}

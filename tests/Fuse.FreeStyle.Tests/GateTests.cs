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

    /// <summary>Some apps cut a name at a fixed length, which can go through an emoji.</summary>
    [Theory]
    [InlineData("click 1 1")]
    [InlineData("press enter")]
    [InlineData("type \"a b\"")]
    public void A_name_with_half_an_emoji_is_judged_like_any_other(string line)
    {
        Control on = new("Button", "Delete \ud83d", Site: Site);
        Assert.Equal(Ruling.Ask, Judge(line, new([on], on, Site)));
        Assert.Equal(Ruling.Ask, Judge("press enter", Into("Add a comment \ud83d")));
    }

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

    [Fact]
    public void A_backspace_that_takes_a_whole_word_is_asked_about_even_then() => Assert.Equal(Ruling.Ask, Judge("press ctrl+backspace", new([], Nothing, JustTyped: true)));

    [Fact]
    public void In_a_desktop_app_only_known_shortcuts_are_pressed()
    {
        static Surroundings In(bool isDesignApp) => new([], new("Pane", ""), IsDesignApp: isDesignApp);
        // Office's macro editor and list, Blender's console and text editor, developer tools, other files, printing.
        foreach (var keys in (string[])["alt+f11", "alt+f8", "shift+f4", "shift+f11", "f5", "f3", "f12", "ctrl+f9", "ctrl+alt+i", "ctrl+shift+i", "ctrl+shift+j", "ctrl+pagedown", "ctrl+o", "ctrl+p"])
            Assert.Equal((keys, Ruling.Refuse, Ruling.Refuse), (keys, Judge("press " + keys, In(true)), Judge("press " + keys, In(false))));
        foreach (var keys in (string[])["ctrl+a", "ctrl+c", "ctrl+d", "ctrl+g", "ctrl+j", "ctrl+r", "ctrl+t", "ctrl+s", "ctrl+z", "ctrl+shift+g", "ctrl+shift+.", "ctrl+]", "alt+right", "shift+a", "shift+d", "shift+1", "shift+2", "g", "f", "tab", "enter"])
            Assert.Equal((keys, Ruling.Allow), (keys, Judge("press " + keys, In(true))));
        // What a shortcut does in an app Fuse does not know, nobody can say.
        Assert.Equal((Ruling.Refuse, Ruling.Allow), (Judge("press ctrl+e", In(false)), Judge("press ctrl+b", In(false))));
    }

    [Theory]
    [InlineData(false, "Refuse")]
    [InlineData(true, "Allow")]
    public void Only_what_freestyle_copied_is_pasted(bool hasOwnCopy, string expected)
    {
        var ruling = Enum.Parse<Ruling>(expected);
        foreach (var line in (string[])["press ctrl+v", "press ctrl+shift+v", "press shift+insert"])
            Assert.Equal((line, ruling), (line, Judge(line, new([], new("Document", ""), HasOwnCopy: hasOwnCopy, IsDesignApp: true))));
        Assert.Equal(ruling, Judge("press ctrl+v", new([], Nothing, Site, HasOwnCopy: hasOwnCopy)));
        Assert.Equal(ruling, Judge("press enter", Into("Paste", "MenuItem") with { HasOwnCopy = hasOwnCopy }));
        Assert.Equal(ruling, Judge("click 1 1", On("Paste here", "MenuItem") with { HasOwnCopy = hasOwnCopy }));
        Assert.Equal(ruling, Judge("click 1 1", On("Dán", "MenuItem") with { HasOwnCopy = hasOwnCopy }));
        // Fuse's own design is no copy of the user's.
        Assert.Equal(Ruling.Allow, Judge("paste"));
    }

    private static Act Line(string line) => Lines.Parse(line, 800, 600)!;
    private static Act Text(string text) => new Act.Type(text, "");

    /// <summary>What is said about the last of the acts, when the ones before were done. Each in the control beside it.</summary>
    private static Ruling After(params (Act Act, Control Focus)[] acts)
    {
        var typed = new Typed();
        foreach (var (act, focus) in acts[..^1]) typed.Note(act, focus, []);
        var last = acts[^1];
        return Gate.Judge(last.Act, new([], last.Focus, TypedBefore: typed.Before(last.Focus))).Ruling;
    }

    [Fact]
    public void A_card_number_in_parts_is_still_one()
    {
        var box = new Control("Edit", "Notes");
        Assert.Equal(Ruling.Refuse, After((Text("4242 4242 "), box), (Text("4242 4242"), box)));
        Assert.Equal(Ruling.Refuse, After((Text("555555555555444"), box), (Line("press 4"), box)));
        Assert.Equal(Ruling.Refuse, After((Text("42424242"), box), (Line("press space"), box), (Text("4242"), box), (Line("press ctrl+b"), box), (Text("4242"), box)));
        // What stood between the halves was taken back.
        Assert.Equal(Ruling.Refuse, After((Text("42424242x"), box), (Line("press backspace"), box), (Text("42424242"), box)));
        Assert.Equal(Ruling.Refuse, After((Text("42424242👍🏽"), box), (Line("press backspace"), box), (Text("42424242"), box)));
        // One group in each field, reached by Tab or by the page itself.
        (Act, Control) Four(int i) => (Text("4242"), new("Edit", $"{i}"));
        (Act, Control) Tab(int i) => (Line("press tab"), new("Edit", $"{i}"));
        Assert.Equal(Ruling.Refuse, After(Four(1), Four(2), Four(3), Four(4)));
        Assert.Equal(Ruling.Refuse, After(Four(1), Tab(1), Four(2), Tab(2), Four(3), Tab(3), Four(4)));
    }

    [Fact]
    public void Other_digits_around_a_card_number_do_not_hide_it()
    {
        var box = new Control("Edit", "Notes");
        Assert.Equal(Ruling.Refuse, After((Text("942424242"), box), (Text("42424242"), box)));
        Assert.Equal(Ruling.Refuse, After((Text("1234567 4242 4242 4242 4242 99"), box)));
        // The first digits are gone when the rest is typed over them.
        Assert.Equal(Ruling.Refuse, After((Text("77"), box), (Line("press ctrl+a"), box), (Text("4242 4242"), box), (Text(" 4242 4242"), box)));
        Assert.Equal(Ruling.Refuse, After((Text("4242  4242 - 4242  4242"), box)));
    }

    [Fact]
    public void Digits_after_the_cursor_moved_are_asked_about_when_they_could_make_a_card_number()
    {
        var box = new Control("Edit", "Notes");
        // The second half first.
        foreach (var moves in (string[])["press home", "press left", "press shift+left", "press ctrl+left", "press delete", "click 1 1"])
            Assert.Equal((moves, Ruling.Ask), (moves, After((Text("4444 4443"), box), (Line(moves), box), (Text("5555 5555"), box))));
        Assert.Equal(Ruling.Ask, After((Text("4444 444"), box), (Line("press home"), box), (Text("55555"), box), (Line("press 5"), box)));
        (Act, Control) Four(int i, string digits) => (Text(digits), new("Edit", $"{i}"));
        (Act, Control) Back(int i) => (Line("press shift+tab"), new("Edit", $"{i}"));
        Assert.Equal(Ruling.Ask, After(Four(4, "1111"), Back(4), Four(3, "1111"), Back(3), Four(2, "1111"), Back(2), Four(1, "4111")));
        // Numbers of a design are short, and words are no digits.
        Assert.Equal(Ruling.Allow, After((Text("1200"), box), (Line("press up"), box), (Line("press ctrl+a"), box), (Text("1440"), box)));
        Assert.Equal(Ruling.Allow, After((Text("4444 4443 4444"), box), (Line("press home"), box), (Text("Width"), box)));
    }

    [Fact]
    public void What_is_pasted_is_looked_at_like_what_is_typed()
    {
        var box = new Control("Edit", "Notes");
        Surroundings At(Typed typed, string pasted) => new([new("MenuItem", "Paste")], box, TypedBefore: typed.Before(box), HasOwnCopy: true, Pasted: pasted);
        var typed = new Typed();
        foreach (var line in (string[])["press ctrl+v", "click 1 1"])
        {
            Assert.Equal((line, Ruling.Refuse), (line, Judge(line, At(typed, "4242 4242 4242 4242"))));
            Assert.Equal((line, Ruling.Allow), (line, Judge(line, At(typed, "Spring sale"))));
        }
        typed.Note(Text("4242 4242 "), box, []);
        Assert.Equal(Ruling.Refuse, Judge("press ctrl+v", At(typed, "4242 4242")));
        // Pasted first, typed after.
        typed = new();
        typed.Note(Line("press ctrl+v"), box, []);
        typed.NotePasted("4242 4242 ", Line("press ctrl+v"), box);
        Assert.Equal(Ruling.Refuse, Judge("type \"4242 4242\"", At(typed, "")));
    }

    [Fact]
    public void Pasting_by_a_menu_or_leaving_a_field_hides_no_part_of_a_number()
    {
        Control a = new("Edit", "A"), b = new("Edit", "B"), canvas = new("Pane", ""), menu = new("MenuItem", "Zoom in");
        var click = Line("click 1 1");
        static bool IsFree(Typed typed, string text, Control focus) => Gate.Judge(Text(text), new([], focus, TypedBefore: typed.Before(focus), PastedSomewhere: typed.Loose, HereWithPastes: typed.IfPastedHere(focus))).Ruling == Ruling.Allow;
        Ruling Paste(Typed typed, string text)
        {
            Control paste = new("MenuItem", "Paste");
            var ruling = Gate.Judge(click, new([paste], TypedBefore: typed.SoFar, HasOwnCopy: true, Pasted: text, PastedSomewhere: typed.Loose, HereWithPastes: typed.IfPastedHere(null))).Ruling;
            typed.Note(click, Nothing, [paste]);
            typed.NotePasted(text, click, Nothing);
            return ruling;
        }

        // A menu pastes into a field nothing was typed in yet; the rest is typed there.
        foreach (var before in (Control[])[canvas, b])
        {
            var pasted = new Typed();
            pasted.Note(Text("x"), before, []);
            Assert.Equal(Ruling.Allow, Paste(pasted, "42424242"));
            Assert.False(IsFree(pasted, "42424242", a));
            pasted.Note(click, Nothing, [a]);
            Assert.False(IsFree(pasted, "42424242", a));
        }
        // Opening a menu, or pressing a button, starts no new text on a canvas.
        foreach (var (act, there) in ((Act, Control)[])[(Line("rightclick 1 1"), canvas), (click, menu), (Line("press enter"), menu), (Line("press space"), menu)])
        {
            var opened = new Typed();
            opened.Note(Text("42424242"), canvas, []);
            opened.Note(act, there, [there]);
            Assert.False(IsFree(opened, "42424242", canvas));
        }
        // Something else in between, in another field or on the canvas, with or without a click.
        foreach (var between in (Control[])[b, canvas])
            foreach (var isClicked in (bool[])[true, false])
            {
                var left = new Typed();
                left.Note(Text("44444443"), a, []);
                left.Note(Text("7"), between, []);
                if (isClicked) left.Note(click, Nothing, [a]);
                Assert.False(IsFree(left, "55555555", a));
                Assert.True(IsFree(left, "Width", a));
            }
        // Back into the field a Tab left, by any way there is.
        foreach (var way in (string[])["click 1 1", "press shift+tab", "press tab", "press left"])
        {
            var back = new Typed();
            back.Note(Text("42424242"), a, []);
            back.Note(Line("press tab"), a, []);
            back.Note(Line(way), b, [a]);
            Assert.False(IsFree(back, "42424242", a), way);
        }
        // A menu pasted into one field, and another was typed in before the rest came there.
        foreach (var isClicked in (bool[])[true, false])
        {
            var pasted = new Typed();
            Paste(pasted, "42424242");
            pasted.Note(Text("x"), b, []);
            if (isClicked) pasted.Note(click, Nothing, [a]);
            Assert.False(IsFree(pasted, "42424242", a));
        }
        // Another menu paste goes on where the first ended.
        var twice = new Typed();
        Paste(twice, "42424242");
        Assert.Equal(Ruling.Refuse, Paste(twice, "42424242"));
        // What a menu pasted somewhere else breaks up no number: groups in fields of their own, or halves in one.
        var tab = Line("press tab");
        foreach (var junk in (string[])["7 ", "x "])
        {
            var fields = new Typed();
            Paste(fields, junk);
            foreach (var (name, digits) in ((string, string)[])[("1", "4111"), ("2", "1111"), ("3", "1111")])
            {
                fields.Note(Text(digits), new("Edit", name), []);
                fields.Note(tab, new("Edit", name), []);
            }
            Assert.False(IsFree(fields, "1111", new("Edit", "4")), junk);

            var halves = new Typed();
            halves.Note(Text("42424242"), a, []);
            Paste(halves, junk);
            Assert.False(IsFree(halves, "42424242", a), junk);
            // Nor does taking it back take a digit away.
            halves.Note(Line("press backspace"), a, []);
            Assert.False(IsFree(halves, "42424242", a), junk);
        }
        // A menu pastes the second half into the field the first was typed in, after leaving it.
        var after = new Typed();
        after.Note(Text("42424242"), a, []);
        after.Note(tab, a, []);
        Assert.NotEqual(Ruling.Allow, Paste(after, "42424242"));
        // Short numbers stay free after a menu paste.
        var small = new Typed();
        Paste(small, "100");
        Assert.True(IsFree(small, "1440", a));
        // However many Tabs there were among fields called the same, the keyboard may be back in the first.
        for (var tabs = 2; tabs < 6; tabs++)
        {
            var round = new Typed();
            round.Note(Text("42424242"), a, []);
            for (var i = 0; i < tabs; i++) round.Note(tab, a, []);
            Assert.False(IsFree(round, "42424242", a), $"{tabs} tabs");
        }
        // In parts of a field, one of them pasted by a menu: read where it came.
        var parts = new Typed();
        parts.Note(Text("4539"), a, []);
        Paste(parts, "148");
        parts.Note(Text("8"), a, []);
        parts.Note(Text("0343x"), a, []);
        parts.Note(Line("press backspace"), a, []);
        Assert.Equal(Ruling.Refuse, Gate.Judge(Text("6467"), new([], a, TypedBefore: parts.Before(a), PastedSomewhere: parts.Loose, HereWithPastes: parts.IfPastedHere(a))).Ruling);
        // Back in a field after another: what was pasted before it was left is still in front, what came since is behind.
        foreach (var since in new[] { "", "80343" })
        {
            var back = new Typed();
            Ruling Now(string text) => Gate.Judge(Text(text), new([], a, TypedBefore: back.Before(a), PastedSomewhere: back.Loose, HereWithPastes: back.IfPastedHere(a))).Ruling;
            Paste(back, "453914");
            back.Note(Text(since.Length == 0 ? "880343" : "8"), a, []);
            back.Note(Text("x"), b, []);
            Paste(back, since);
            Assert.Equal(Ruling.Refuse, Now("6467"));
            back.Note(Text("64"), a, []);
            Assert.Equal(Ruling.Refuse, Now("67"));
        }
        // Keys pressed on a button leave what is on the canvas there.
        var button = new Typed();
        button.Note(Text("42424242"), canvas, []);
        button.Note(Text("4 "), new("Button", "Zoom"), []);
        Assert.False(button.IsTakenBackIn(canvas));
        Assert.False(IsFree(button, "42424242", canvas));
        // Four groups, one of them in two goes, and something else among them.
        var groups = new Typed();
        foreach (var (name, digits) in ((string, string)[])[("1", "4111"), ("2", "11"), ("Name", "7"), ("3", "1111"), ("4", "1112")]) groups.Note(Text(digits), new("Edit", name), []);
        Assert.False(IsFree(groups, "11", new("Edit", "2")));
    }

    [Fact]
    public void Numbers_in_fields_called_the_same_are_not_one_number()
    {
        var field = new Control("Edit", "");
        var tab = (Line("press tab"), field);
        Assert.Equal(Ruling.Allow, After((Text("1100"), field), tab, (Text("2200"), field), tab, (Text("1440"), field), tab, (Text("1024"), field)));
    }

    [Fact]
    public void Numbers_that_have_nothing_to_do_with_each_other_are_no_card()
    {
        // Together these pass the card check.
        var half = Text("42424242");
        Control x = new("Edit", "X"), canvas = new("Pane", "");
        Assert.Equal(Ruling.Allow, After((half, x), (half, new("Edit", "Y"))));
        Assert.Equal(Ruling.Allow, After((half, x), (Line("press enter"), x), (half, x)));
        // Two texts on a canvas, which is one control for Windows.
        Assert.Equal(Ruling.Allow, After((half, canvas), (Line("click 1 1"), default), (half, canvas)));
    }

    [Fact]
    public void Backspaces_are_counted_and_only_in_the_same_control()
    {
        Control here = new("Edit", "Title"), there = new("Edit", "Name");
        var typed = new Typed();
        typed.Note(Text("ab"), here, []);
        typed.Note(Text("c"), here, []);
        Assert.False(typed.IsTakenBackIn(there));
        for (var i = 0; i < 3; i++)
        {
            Assert.True(typed.IsTakenBackIn(here));
            typed.Note(Line("press backspace"), here, []);
        }
        Assert.False(typed.IsTakenBackIn(here));
        // Anything else in between may have moved the cursor.
        typed.Note(Text("ab"), here, []);
        typed.Note(Line("press left"), here, []);
        Assert.False(typed.IsTakenBackIn(here));
        // An app may take a sign of several parts back at once.
        Assert.Equal([3, 3, 1, 3], new[] { "bạn", "ba\u0323n", "👩‍❤️‍👩!", "a b" }.Select(Gate.TakenBackBy));
    }

    [Theory]
    [InlineData("chrome", DesignApp.FigmaWeb, "Allow")]
    [InlineData("POWERPNT", DesignApp.PowerPoint, "Allow")]
    [InlineData("mspaint", DesignApp.Unknown, "Allow")]
    [InlineData("chrome", DesignApp.Unknown, "Ask")]
    [InlineData("Code", DesignApp.Unknown, "Ask")]
    [InlineData("explorer", DesignApp.Unknown, "Refuse")]
    [InlineData("WindowsTerminal", DesignApp.Unknown, "Refuse")]
    [InlineData("SystemSettings", DesignApp.Unknown, "Refuse")]
    [InlineData("ApplicationFrameHost", DesignApp.Unknown, "Refuse")]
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
    }

    [Fact]
    public void A_name_that_is_missing_or_endless_hides_nothing()
    {
        Assert.Equal(Ruling.Ask, Judge("click 1 1", On("")));
        Assert.Equal(Ruling.Ask, Judge("click 1 1", On(new string('a', 200) + " publish")));
    }
}

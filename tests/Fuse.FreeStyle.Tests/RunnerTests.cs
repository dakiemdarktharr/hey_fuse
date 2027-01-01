using System.Runtime.CompilerServices;
using Fuse.Contracts;

namespace Fuse.FreeStyle.Tests;

public class RunnerTests
{
    private const int Figma = 42, Other = 7;
    private const string Site = "https://www.figma.com";
    private static readonly PixelPoint Start = new(500, 500);

    private sealed class Watch : IUserInputWatch
    {
        public event Action<UserInput>? UserActed;
        public void Act(UserInputKind kind, int x = 0, int y = 0) => UserActed?.Invoke(new(kind, new(x, y)));
        public bool HasListener => UserActed is not null;
    }

    /// <summary>One screen, one browser window, and a script of answers.</summary>
    private sealed class World : IFreeStyleBrain, IScreenCapture, IScreenReader, IEyes, IHand
    {
        public readonly Queue<string> Answers = [];
        public readonly List<FreeStyleTurn> Turns = [];
        public readonly List<string> Did = [];
        public readonly Watch Watch = new();
        public DesignApp App = DesignApp.FigmaWeb;
        public string Process = "chrome";
        public int InFront = Figma, Under = Figma, LetGoes;
        /// <summary>The program every window belongs to; 0 for a Store app that Windows cannot tell.</summary>
        public int BelongsTo = Figma;
        /// <summary>What that program is called.</summary>
        public string? Program;
        public ClipboardState Copied = new(5, Other);
        /// <summary>Changes the clipboard, as the program with that number does.</summary>
        public void CopiedBy(int owner) => Copied = new(Copied.Number + 1, owner);
        public Control? Control = new("Document", "", Site: Site), Focus = new("Document", "", Site: Site);
        public nint Window = 1;
        public string Title = "Page - Figma";
        public bool SameScreen;
        public Action? OnHand;
        public UiElement[] Elements = [new(3, "Button", "Frame", new(1000, 1000, 40, 20))];

        public FreeStyleRunner Runner() => new(this, this, this, Watch) { Eyes = this, Hand = this, SettleMs = (0, 0), CopyPatience = TimeSpan.Zero, ReturnPatience = Patience };
        public TimeSpan Patience = TimeSpan.Zero;
        public string? SiteInWindow;
        /// <summary>What happens when Fuse fetches its window; null when Windows does not allow it.</summary>
        public Action? Fetched;
        public int Fetches;
        public World Says(params string[] answers) { foreach (var a in answers) Answers.Enqueue(a); return this; }

        public async IAsyncEnumerable<string> PlanAsync(FreeStyleTurn turn, [EnumeratorCancellation] CancellationToken ct)
        {
            Turns.Add(turn);
            foreach (var line in (Answers.Count > 1 ? Answers.Dequeue() : Answers.Peek()).Split('\n')) { await Task.Yield(); yield return line; }
        }

        // The picture is half the size of the screen area, which does not start at 0.
        public Task<Screenshot> CaptureMonitorAsync(PixelPoint at, CancellationToken ct) =>
            Task.FromResult(new Screenshot([(byte)(SameScreen ? 0 : Turns.Count)], 800, 600, new(100, 200, 1600, 1200)));
        public Task<Screenshot> CaptureRegionAsync(PixelRect region, CancellationToken ct) => throw new NotSupportedException();
        public Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> ReadAsync(PixelPoint at, TimeSpan budget, CancellationToken ct) =>
            Task.FromResult<(ForegroundApp, IReadOnlyList<UiElement>)>((new(Window, Process, "Page - Figma", App, null), Elements));
        public int ProcessAt(PixelPoint at) => Under;
        public int ProcessInFront() => InFront;
        public int ProcessOf(nint window) => BelongsTo;
        public string? ProcessName(int process) => Program;
        public nint WindowInFront() => Window;
        public ClipboardState Clipboard() => Copied;
        public string? CopiedText = "";
        public Task<string?> CopiedTextAsync() => Task.FromResult(CopiedText);
        public string TitleInFront() => Title;
        public Task<Control?> ControlAtAsync(PixelPoint at, CancellationToken ct) => Task.FromResult(Control);
        public Task<Control?> FocusAsync(CancellationToken ct) => Task.FromResult(Focus);

        public Task<string?> SiteInAsync(nint window, PixelPoint at, bool hasAddressBar, CancellationToken ct) => Task.FromResult(SiteInWindow);
        public Task<bool> BringForwardAsync(nint window, CancellationToken ct)
        {
            Fetches++;
            Fetched?.Invoke();
            return Task.FromResult(Fetched is not null);
        }

        private Task Do(string what) { Did.Add(what); OnHand?.Invoke(); return Task.CompletedTask; }
        public Task MoveAsync(PixelPoint to, CancellationToken ct) => Do($"move {to.X},{to.Y}");
        public Task ClickAsync(PixelPoint at, MouseButton button, int count, bool shift, CancellationToken ct) => Do($"click {at.X},{at.Y}");
        public Task DragAsync(PixelPoint from, PixelPoint to, bool shift, CancellationToken ct) => Do("drag");
        public Task ScrollAsync(PixelPoint at, int right, int down, CancellationToken ct) => Do("scroll");
        public Task TypeAsync(string text, CancellationToken ct) => Do("type " + text);
        public Task PressAsync(IReadOnlyList<string> keys, CancellationToken ct) => Do("press " + string.Join('+', keys));
        public Task PasteAsync(string text, CancellationToken ct) => Do("paste " + text);
        public void LetGo() => LetGoes++;
    }

    private static Task<FreeStyleResult> Run(World w, FreeStyleJob? job = null, bool agrees = false, List<string>? asked = null, List<string>? said = null) =>
        w.Runner().RunAsync(job ?? new("Do it", Start), t => said?.Add(t), (q, _) => { asked?.Add(q); return Task.FromResult(agrees); });

    [Fact]
    public async Task It_acts_where_the_picture_says_looks_again_and_finishes()
    {
        var w = new World().Says("say \"Placing it\"\nclick 400 300\npaste\nclick #3", "done \"It is there.\"");
        var said = new List<string>();
        var result = await Run(w, new("Put it in", Start, [1], "<svg/>", DesignApp.FigmaWeb), said: said);
        Assert.Equal(new(FreeStyleEnd.Done, "It is there.", 2, 3), result);
        Assert.Equal(["click 900,800", "paste <svg/>", "click 1020,1010"], w.Did);
        Assert.Equal(["Placing it"], said);
        Assert.Equal([1], w.Turns[0].Target!);
        Assert.Null(w.Turns[1].Target);
        Assert.Equal(["click 400 300: ok", "paste: ok", "click #3: ok"], w.Turns[1].Results);
        Assert.False(w.Watch.HasListener);
        Assert.Equal(1, w.LetGoes);
    }

    [Fact]
    public async Task Done_right_after_an_action_waits_for_another_look()
    {
        var w = new World().Says("click 1 1\ndone \"yes\"", "done \"yes\"");
        Assert.Equal(2, (await Run(w)).Turns);
        Assert.Contains("not yet", w.Turns[1].Results[^1]);
    }

    [Fact]
    public async Task A_question_is_not_asked_about_another_line_when_its_own_failed()
    {
        var w = new World().Says("ask \"Share it?\"\nclick #99", "click 1 1", "done \"ok\"");
        var asked = new List<string>();
        await Run(w, asked: asked);
        Assert.Empty(asked);
        Assert.Single(w.Did);
    }

    [Fact]
    public async Task After_a_line_that_failed_the_rest_is_not_done()
    {
        var w = new World().Says("click #99\npress ctrl+a\ntype \"x\"", "stuck \"No.\"");
        Assert.Equal(FreeStyleEnd.Stuck, (await Run(w)).End);
        Assert.Empty(w.Did);
        Assert.Contains("no control #99", w.Turns[1].Results[0]);
        Assert.Contains("skipped", w.Turns[1].Results[1]);
    }

    [Fact]
    public async Task A_send_button_is_pressed_only_after_a_yes()
    {
        var w = new World { Control = new("Button", "Publish", Site: Site) }.Says("click 1 1", "done \"ok\"");
        var asked = new List<string>();
        await Run(w, agrees: false, asked: asked);
        Assert.Equal(["Press \"Publish\"?"], asked);
        Assert.Empty(w.Did);
        w = new World { Control = new("Button", "Publish", Site: Site) }.Says("click 1 1", "done \"ok\"");
        await Run(w, agrees: true);
        Assert.Single(w.Did);
    }

    [Fact]
    public async Task What_claude_wants_asked_is_asked_before_the_next_line()
    {
        var w = new World().Says("ask \"Send it to Mai?\"\npress enter", "done \"ok\"");
        var asked = new List<string>();
        await Run(w, agrees: false, asked: asked);
        Assert.Equal(["Send it to Mai?"], asked);
        Assert.Empty(w.Did);
    }

    [Theory]
    [InlineData(UserInputKind.Escape)]
    [InlineData(UserInputKind.Button)]
    [InlineData(UserInputKind.Key)]
    public async Task The_user_reaching_for_the_mouse_or_keyboard_ends_it(UserInputKind kind)
    {
        var w = new World().Says("click 1 1\nclick 2 2\nclick 3 3");
        // Past the short grace at the start.
        w.OnHand = () => { if (w.Did.Count == 2) { Thread.Sleep(750); w.Watch.Act(kind); } };
        var result = await Run(w);
        Assert.Equal((FreeStyleEnd.TookOver, 2), (result.End, w.Did.Count));
        Assert.Equal(1, w.LetGoes);
    }

    [Fact]
    public async Task Clicking_the_answer_to_a_question_is_not_a_takeover()
    {
        var w = new World { Control = new("Button", "Delete", Site: Site) }.Says("click 1 1", "done \"ok\"");
        var result = await w.Runner().RunAsync(new("x", Start), _ => { }, (_, _) => { Thread.Sleep(750); w.Watch.Act(UserInputKind.Button); return Task.FromResult(true); });
        Assert.Equal(FreeStyleEnd.Done, result.End);
    }

    [Fact]
    public async Task It_stays_in_the_window_it_was_called_for()
    {
        var w = new World { Under = Other }.Says("click 1 1", "done \"ok\"");
        await Run(w);
        Assert.Empty(w.Did);
        Assert.Contains("another program's window", w.Turns[1].Results[0]);
        w = new World { InFront = Other }.Says("type \"secret\"", "done \"ok\"");
        await Run(w);
        Assert.Empty(w.Did);
    }

    [Fact]
    public async Task A_window_that_came_in_front_by_itself_is_put_back_and_the_work_goes_on()
    {
        var w = new World().Says("click 1 1", "paste", "done \"ok\"");
        w.OnHand = () => w.InFront = Other;
        w.Fetched = () => { w.InFront = Figma; w.OnHand = null; };
        Assert.Equal(FreeStyleEnd.Done, (await Run(w, new("x", Start, Paste: "<svg/>"))).End);
        Assert.Equal((1, "paste <svg/>"), (w.Fetches, w.Did[^1]));
        w = new World().Says("click 1 1", "paste", "done \"ok\"");
        w.OnHand = () => w.Window = 2;
        w.Fetched = () => { w.Window = 1; w.OnHand = null; };
        Assert.Equal(FreeStyleEnd.Done, (await Run(w, new("x", Start, Paste: "<svg/>"))).End);
        Assert.Equal(2, w.Did.Count);
    }

    [Fact]
    public async Task When_Fuse_cannot_fetch_its_window_the_user_can_and_that_is_no_takeover()
    {
        var w = new World { Patience = TimeSpan.FromSeconds(20) }.Says("click 1 1", "done \"ok\"");
        w.OnHand = () => w.Window = 2;
        var said = new List<string>();
        var result = await w.Runner().RunAsync(new("x", Start), t =>
        {
            said.Add(t);
            if (t.StartsWith("Bring")) { Thread.Sleep(750); w.Watch.Act(UserInputKind.Button); w.Window = 1; }
        }, (_, _) => Task.FromResult(true));
        Assert.Equal((FreeStyleEnd.Done, 1), (result.End, w.Fetches));
        Assert.Equal(["Bring your design back to the front…", "Going on…"], said);
    }

    [Fact]
    public async Task A_page_that_is_not_found_at_the_point_is_found_in_its_window()
    {
        var w = new World { Control = new("Window", "Fuse"), SiteInWindow = "https://figma.com" }.Says("press v", "done \"ok\"");
        Assert.Equal(FreeStyleEnd.Done, (await Run(w, new("x", Start, StaysOn: DesignApp.FigmaWeb))).End);
        Assert.Equal(["press v"], w.Did);
        w = new World { Control = new("Window", "Fuse"), SiteInWindow = "https://evil.example" }.Says("press v");
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, new("x", Start, StaysOn: DesignApp.FigmaWeb)));
    }

    [Fact]
    public async Task It_undoes_its_own_changes_and_never_the_users()
    {
        var w = new World().Says("drag 1 1 90 90\npress ctrl+z", "paste\npress shift+2\npress ctrl+z", "press ctrl+z", "done \"ok\"");
        await Run(w, new("x", Start, Paste: "<svg/>"));
        Assert.Equal(["drag", "paste <svg/>", "press shift+2", "press ctrl+z"], w.Did);
        Assert.Contains("the user's", w.Turns[1].Results[1]);
        Assert.Contains("the user's", w.Turns[3].Results[0]);
    }

    [Theory]
    [InlineData("click 1 1", "Button", "Undo")]
    [InlineData("click 1 1", "MenuItem", "Hoàn tác")]
    [InlineData("press enter", "MenuItem", "Step backward")]
    [InlineData("press space", "Button", "Undo")]
    [InlineData("press alt+backspace", "Pane", "")]
    [InlineData("press ctrl+alt+z", "Pane", "")]
    public async Task Every_way_to_undo_counts(string line, string kind, string name)
    {
        var w = new World { Process = "photoshop", App = DesignApp.Unknown, Control = new(kind, name), Focus = new(kind, name) }.Says(line, "done \"ok\"");
        await Run(w, agrees: true);
        Assert.Empty(w.Did);
        Assert.Contains("the user's", w.Turns[1].Results[0]);
    }

    [Theory]
    [InlineData("double 1 1")]
    [InlineData("click 1 1 x3")]
    [InlineData("type \"  \"")]
    public async Task One_paste_is_no_leave_to_undo_twice(string line)
    {
        var w = new World { Process = "photoshop", App = DesignApp.Unknown, Control = new("Document", ""), Focus = new("Document", "") }.Says("paste", line, "done \"ok\"");
        w.OnHand = () => w.Control = w.Focus = new("Button", "Undo");
        await Run(w, new("x", Start, Paste: "<svg/>"), agrees: true);
        Assert.Equal(["paste <svg/>"], w.Did);
    }

    [Theory]
    [InlineData("press alt+e", "Document")]
    [InlineData("press alt+1", "Document")]
    [InlineData("press f10", "Document")]
    [InlineData("press u", "MenuItem")]
    [InlineData("press shift+u", "Menu")]
    [InlineData("type \"u\"", "MenuItem")]
    public async Task Menus_are_not_worked_by_letter(string line, string focus)
    {
        var w = new World { Process = "photoshop", App = DesignApp.Unknown, Control = new("Document", ""), Focus = new(focus, "") }.Says(line, "done \"ok\"");
        await Run(w, agrees: true);
        Assert.Empty(w.Did);
        Assert.Contains("refused", w.Turns[1].Results[0]);
    }

    [Fact]
    public async Task Esc_is_never_pressed_because_other_programs_listen_for_it()
    {
        var w = new World().Says("press esc", "done \"ok\"");
        await Run(w);
        Assert.Empty(w.Did);
        Assert.Contains("Click an empty part", w.Turns[1].Results[0]);
    }

    [Theory]
    [InlineData("figma.com/design/abc?node-id=0-1", "https://figma.com")]
    [InlineData("https://www.figma.com/file", "https://www.figma.com")]
    [InlineData("landing page ideas", null)]
    [InlineData("figma", null)]
    [InlineData("chrome://settings", null)]
    [InlineData("", null)]
    public void An_address_bar_is_read_only_when_it_shows_an_address(string text, string? site) => Assert.Equal(site, WindowsEyes.AddressBar(text));

    [Fact]
    public async Task What_windows_cannot_name_is_left_alone()
    {
        var w = new World().Says("move 1 1", "click 1 1", "press v", "type \"x\"", "done \"ok\"");
        w.OnHand = () => (w.Control, w.Focus, w.OnHand) = (null, null, null);
        await Run(w);
        Assert.Single(w.Did);
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w = new World { Control = null }.Says("click 1 1")));
        Assert.Empty(w.Did);
        w = new World { Title = "Another page" }.Says("press v", "done \"ok\"");
        await Run(w);
        Assert.Empty(w.Did);
        Assert.Contains("page changed", w.Turns[1].Results[0]);
    }

    [Fact]
    public async Task Text_is_judged_again_after_each_enter_and_tab()
    {
        var w = new World { Focus = new("Edit", "Name", Site: Site) }.Says("type \"Ann\\tsecret\"", "done \"ok\"");
        w.OnHand = () => { if (w.Did[^1] == "press tab") w.Focus = new("Edit", "Password", IsPassword: true, Site: Site); };
        await Run(w);
        Assert.Equal(["type Ann", "press tab"], w.Did);
        Assert.Contains("password", w.Turns[1].Results[0]);
        Assert.DoesNotContain("secret", string.Join(' ', w.Turns[1].Results));
    }

    [Fact]
    public async Task What_the_user_copied_is_never_pasted()
    {
        var w = new World().Says("press ctrl+v", "press ctrl+c\npress ctrl+v", "done \"ok\"");
        await Run(w);
        // Nothing was selected, so the copying changed nothing.
        Assert.Equal(["press ctrl+c"], w.Did);
        Assert.Contains("refused", w.Turns[1].Results[0]);
        Assert.Contains("refused", w.Turns[2].Results[1]);

        // Another program put something there instead of this one.
        w = new World().Says("press ctrl+c\npress ctrl+v", "done \"ok\"");
        w.OnHand = () => w.CopiedBy(Other);
        await Run(w);
        Assert.Equal(["press ctrl+c"], w.Did);
    }

    [Theory]
    [InlineData("press ctrl+c", Figma)]
    [InlineData("press ctrl+c", 0)]
    [InlineData("press ctrl+x", Figma)]
    [InlineData("click 1 1", Figma)]
    public async Task What_freestyle_copied_can_be_pasted_until_somebody_else_copies(string copy, int owner)
    {
        var w = new World { Control = new("MenuItem", "Copy", Site: Site) }.Says(copy, "press ctrl+v\npress ctrl+v", "press ctrl+v", "done \"ok\"");
        w.OnHand = () =>
        {
            // Some apps deliver what they copied only when it is pasted.
            if (w.Did.Count == 1 || w.Did.Count == 2 && owner == Figma) w.CopiedBy(owner);
            if (w.Did.Count == 3) w.CopiedBy(Other);
        };
        await Run(w, agrees: true);
        Assert.Equal(["press ctrl+v", "press ctrl+v"], w.Did[1..]);
        Assert.Contains("refused", w.Turns[3].Results[0]);
    }

    [Fact]
    public async Task A_card_number_is_not_pasted_either_nor_what_cannot_be_read()
    {
        static async Task<World> Copied(string? text, string lines, Control? on = null)
        {
            var w = new World { Focus = new("Edit", "Notes", Site: Site), CopiedText = text, Control = on ?? new("Document", "", Site: Site) }.Says("press ctrl+c", lines, "done \"ok\"");
            w.OnHand = () => { if (w.Did.Count == 1) w.CopiedBy(Figma); };
            await Run(w, agrees: true);
            return w;
        }
        var w = await Copied("4242 4242\r\n4242 4242", "press ctrl+v");
        Assert.Single(w.Did);
        Assert.Contains("payment", w.Turns[2].Results[0]);
        w = await Copied("4242 4242", "press ctrl+v\npress ctrl+v");
        Assert.Equal(2, w.Did.Count);
        Assert.Contains("payment", w.Turns[2].Results[1]);
        // A double click on Paste may paste twice.
        w = await Copied("42424242", "doubleclick 1 1", new("Button", "Paste", Site: Site));
        Assert.Single(w.Did);
        Assert.Contains("payment", w.Turns[2].Results[0]);
        w = await Copied(null, "press ctrl+v");
        Assert.Single(w.Did);
        Assert.Contains("could not be read", w.Turns[2].Results[0]);
    }

    [Fact]
    public async Task Undoing_by_spaces_counts_also_when_the_keyboard_leaves()
    {
        var w = new World().Says(string.Concat(Enumerable.Repeat("paste\n", 20)) + $"type \"{new string(' ', 20)}\"", "press ctrl+z", "done \"ok\"");
        w.OnHand = () =>
        {
            if (w.Did.Count == 20) w.Focus = new("Button", "Undo", Site: Site);
            if (w.Did.Count == 21) w.Focus = new("Document", "", Site: Site);
        };
        await Run(w, new("x", Start, Paste: "<svg/>"), agrees: true);
        Assert.Equal(21, w.Did.Count);
        Assert.Contains("only a paste of yours", w.Turns[2].Results[0]);
    }

    [Fact]
    public async Task A_copy_the_user_makes_while_asked_is_not_pasted()
    {
        var w = new World().Says("press ctrl+c\nask \"Paste it?\"\npress ctrl+v", "done \"ok\"");
        w.OnHand = () => w.CopiedBy(Figma);
        await w.Runner().RunAsync(new("x", Start), _ => { }, (_, _) => { w.CopiedBy(Figma); return Task.FromResult(true); });
        Assert.Equal(["press ctrl+c"], w.Did);
    }

    [Fact]
    public async Task A_store_app_is_judged_by_its_own_name_and_not_worked_in_without_one()
    {
        static World Framed(string? program, int belongsTo) => new World
        {
            Process = "ApplicationFrameHost", App = DesignApp.Unknown, Control = new("Pane", ""), Program = program, BelongsTo = belongsTo,
        }.Says("click 1 1", "done \"ok\"");
        var asked = new List<string>();
        foreach (var w in (World[])[Framed("SystemSettings", Figma), Framed(null, Figma), Framed(null, 0)])
        {
            Assert.Contains("design apps", (await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, agrees: true, asked: asked))).UserMessage);
            Assert.Empty(w.Did);
        }
        Assert.Empty(asked);
        var other = Framed("SomeSketchApp", Figma);
        Assert.Equal(FreeStyleEnd.Done, (await Run(other, agrees: true, asked: asked)).End);
        Assert.Equal((1, 1), (asked.Count, other.Did.Count));
    }

    [Fact]
    public async Task A_card_number_in_several_lines_is_not_finished()
    {
        var w = new World { Focus = new("Edit", "Notes", Site: Site) }.Says("type \"5555 5555\"\ntype \" 5555 444\"\npress 4", "done \"ok\"");
        await Run(w, agrees: true);
        Assert.Equal(["type 5555 5555", "type  5555 444"], w.Did);
        Assert.Contains("payment", w.Turns[1].Results[2]);
        Assert.DoesNotContain("5555", string.Join(' ', w.Turns[1].Results));
    }

    [Fact]
    public async Task More_backspaces_than_letters_are_asked_about()
    {
        var asked = new List<string>();
        var w = new World().Says("type \"abc\"\npress backspace\npress backspace\npress backspace\npress backspace", "done \"ok\"");
        await Run(w, asked: asked);
        Assert.Equal((1, 4), (asked.Count, w.Did.Count));

        // Not even the first one when the keyboard has moved on by itself.
        asked.Clear();
        w = new World().Says("type \"abc\"\npress backspace", "done \"ok\"");
        w.OnHand = () => w.Focus = new("Edit", "Name", Site: Site);
        await Run(w, asked: asked);
        Assert.Equal((1, 1), (asked.Count, w.Did.Count));
    }

    [Fact]
    public async Task In_Blender_x_deletes_and_is_asked_about()
    {
        static World Blender(string answer) => new World { Process = "blender", App = DesignApp.Blender, Control = new("Window", ""), Focus = new("Window", "") }.Says(answer, "done \"ok\"");
        var asked = new List<string>();
        var w = Blender("click 1 1\npress x\npress enter");
        await Run(w, asked: asked);
        Assert.Contains("Delete", Assert.Single(asked));
        Assert.DoesNotContain("press x", w.Did);

        // After g, r, s or e it says along which axis.
        asked.Clear();
        w = Blender("press g\npress x\npress enter");
        await Run(w, asked: asked);
        Assert.Empty(asked);
        Assert.Equal(["press g", "press x", "press enter"], w.Did);
        // Elsewhere it is a letter.
        w = new World().Says("press x", "done \"ok\"");
        await Run(w, asked: asked);
        Assert.Empty(asked);
    }

    [Fact]
    public async Task Long_text_stops_when_the_keyboard_is_somewhere_else()
    {
        var text = new string('a', 100);
        foreach (var change in (Action<World>[])[w => w.Focus = new("Edit", "Search", Site: Site), w => w.Focus = null, w => w.InFront = Other, w => w.Window = 2, w => w.Title = "Another page"])
        {
            var w = new World().Says($"type \"{text}\"", "done \"ok\"");
            w.OnHand = () => { if (w.Did.Count == 2) change(w); };
            var log = new List<string>();
            var runner = w.Runner();
            runner.Diagnostic += log.Add;
            // Another window ends the work at the next look.
            try { await runner.RunAsync(new("x", Start), _ => { }, (_, _) => Task.FromResult(false)); } catch (FreeStyleException) { }
            Assert.Equal(2, w.Did.Count);
            Assert.Contains(log, line => line.Contains("after 32 characters"));
        }
        var whole = new World().Says($"type \"{text}\"", "done \"ok\"");
        await Run(whole);
        Assert.Equal(text, string.Concat(whole.Did.Select(what => what["type ".Length..])));
    }

    [Fact]
    public async Task A_yes_is_only_for_what_was_there_when_it_was_asked()
    {
        var w = new World { Control = new("Button", "Delete layer", Site: Site) }.Says("click 1 1", "done \"ok\"");
        await w.Runner().RunAsync(new("x", Start), _ => { }, (_, _) => { w.Control = new("Button", "Delete file", Site: Site); return Task.FromResult(true); });
        Assert.Empty(w.Did);
        Assert.Contains("changed", w.Turns[1].Results[0]);
    }

    [Fact]
    public async Task A_program_fuse_does_not_know_is_agreed_to_first()
    {
        var asked = new List<string>();
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(new World { Process = "chrome", App = DesignApp.Unknown, Control = new("Document", "", Site: "https://www.example.com") }.Says("click 1 1"), asked: asked));
        Assert.Equal(["Let Fuse work on www.example.com?"], asked);
        asked.Clear();
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(new World { Process = "notes", App = DesignApp.Unknown, Control = new("Document", "") }.Says("click 1 1"), asked: asked));
        Assert.Equal(["Let Fuse work in \"Page - Figma\"?"], asked);
    }

    [Fact]
    public async Task A_title_that_says_figma_does_not_make_a_page_figma()
    {
        var asked = new List<string>();
        var w = new World { Control = new("Document", "", Site: "https://evil.example") }.Says("click 1 1");
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, new("x", Start, StaysOn: DesignApp.FigmaWeb), agrees: true, asked: asked));
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, asked: asked));
        Assert.Equal(["Let Fuse work on evil.example?"], asked);
        Assert.Empty(w.Did);
    }

    [Theory]
    [InlineData("chrome")]
    [InlineData("browser")]
    [InlineData("some-new-browser")]
    public async Task The_work_ends_when_the_browser_shows_another_window_or_app(string process)
    {
        var w = new World { Process = process }.Says("click 1 1");
        w.OnHand = () => w.Window = 2;
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w));
        Assert.Single(w.Did);
        w = new World { Process = process, App = process == "some-new-browser" ? DesignApp.Canva : DesignApp.Unknown }.Says("click 1 1");
        w.OnHand = () => w.App = DesignApp.FigmaWeb;
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, agrees: true));
        Assert.Single(w.Did);
    }

    [Fact]
    public async Task Another_site_in_the_same_tab_is_not_touched()
    {
        var w = new World().Says("click 1 1", "click 2 2\npress v", "done \"ok\"");
        w.OnHand = () => w.Control = w.Focus = new("Document", "", Site: "https://evil.example");
        await Run(w);
        Assert.Single(w.Did);
        Assert.Contains("refused", w.Turns[2].Results[0]);
    }

    [Fact]
    public async Task It_does_not_start_in_a_terminal_or_on_another_site()
    {
        Assert.Contains("design apps", (await Assert.ThrowsAsync<FreeStyleException>(() => Run(new World { Process = "WindowsTerminal", App = DesignApp.Unknown }.Says("done")))).UserMessage);
        Assert.Contains("Figma", (await Assert.ThrowsAsync<FreeStyleException>(() => Run(new World { App = DesignApp.Unknown, Control = new("Document", "", Site: "https://www.example.com") }.Says("done"), new("x", Start, StaysOn: DesignApp.FigmaWeb)))).UserMessage);
    }

    [Fact]
    public async Task Leaving_the_site_ends_it()
    {
        var w = new World().Says("click 1 1");
        w.OnHand = () => w.App = DesignApp.Unknown;
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(w, new("x", Start, StaysOn: DesignApp.FigmaWeb)));
        Assert.Single(w.Did);
    }

    [Fact]
    public async Task The_same_step_without_effect_and_endless_refusals_come_to_an_end()
    {
        var w = new World { SameScreen = true }.Says("click 1 1");
        Assert.Equal((FreeStyleEnd.Stuck, 3), ((await Run(w)).End, w.Did.Count));
        await Assert.ThrowsAsync<FreeStyleException>(() => Run(new World().Says("press win+r")));
    }

    [Fact]
    public async Task It_never_goes_on_for_ever()
    {
        var result = await Run(new World().Says("click 1 1"));
        Assert.Equal((FreeStyleEnd.Stuck, FreeStyleRunner.MaxTurns), (result.End, result.Turns));
    }

    [Fact]
    public async Task Cancelling_from_outside_is_a_cancellation_not_a_takeover()
    {
        using var stop = new CancellationTokenSource();
        var w = new World().Says("click 1 1");
        w.OnHand = stop.Cancel;
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => w.Runner().RunAsync(new("x", Start), _ => { }, (_, _) => Task.FromResult(true), stop.Token));
    }

    [Fact]
    public void A_bump_of_the_mouse_is_nothing_but_a_move_is()
    {
        var watch = new Watch();
        long now = 0;
        var taken = new List<string>();
        using var takeover = new Takeover(watch, taken.Add, () => now);
        for (var i = 0; i < 9; i++) watch.Act(UserInputKind.Move, i * 50); // the hand leaving the mouse
        now = 1000;
        for (var i = 0; i < 9; i++) watch.Act(UserInputKind.Move, i % 2);
        Assert.Empty(taken);
        for (var i = 0; i < 4; i++) watch.Act(UserInputKind.Move, i * 6);
        Assert.Contains("the mouse", taken);
    }
}

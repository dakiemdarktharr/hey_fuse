using System.Runtime.CompilerServices;
using Fuse.Contracts;
using Fuse.FreeStyle;

namespace Fuse.App.Tests;

/// <summary>From "I need a landing page" to the page with Fuse on it, with Claude, the ideas window and FreeStyle played by stand-ins.</summary>
public partial class ConductorTests
{
    private static readonly LayoutIdea Idea = new("Big claim", "It is short", "<svg/>");
    private readonly FakeDesigner _designer = new();
    private readonly FakeIdeas _ideas = new();
    private readonly List<FreeStyleJob> _jobs = [];
    private FreeStyleResult _workEnds = new(FreeStyleEnd.Done, "ok", 3, 5);

    private int _aside, _asideWhileWorking;

    private StudioParts Studio() => new(_designer, _ideas, (job, say, _, _) => { say("Placing"); _jobs.Add(job); _asideWhileWorking = _aside; return Task.FromResult(_workEnds); },
        svg => System.Text.Encoding.UTF8.GetBytes(svg), svg => svg.Replace("PLACE", "TIA")) { FaceStays = TimeSpan.Zero, StepAside = () => _aside++, LookAgain = TimeSpan.FromMilliseconds(5), CanvasPatience = TimeSpan.FromMilliseconds(400) };

    private async Task Settled()
    {
        await _conductor.Job;
        await _conductor.StudioWork;
    }

    private async Task<PageDesign> Built(string wish = "tôi cần một landing page cho một tool là cánh tay phải cho designer")
    {
        _screen.App = DesignApp.FigmaWeb;
        await Type(wish);
        await Settled();
        _ideas.Choose(new(Idea, null, false));
        await Settled();
        return _designer.Last!;
    }

    [Fact]
    public async Task Fuse_puts_its_own_windows_away_before_it_works_on_the_page()
    {
        await Built();
        Assert.Equal(1, _asideWhileWorking);
    }

    [Theory]
    [InlineData("tôi cần một landing page cho một tool có vai trò là trợ thủ đắc lực, là cánh tay phải cho designer")]
    [InlineData("I need a landing page for a bakery")]
    [InlineData("give me design ideas for this")]
    [InlineData("lên ý tưởng thiết kế giúp tôi")]
    public async Task Asking_for_a_page_opens_ideas_and_the_design_sites(string wish)
    {
        await Type(wish);
        await Settled();
        Assert.Equal("open;search design tool;idea Big claim;end ", string.Join(';', _ideas.Did));
        Assert.Equal(wish, _designer.Briefs[0].Request);
        Assert.Empty(_brain.Requests);
    }

    [Theory]
    [InlineData("make the landing page title bigger")]
    [InlineData("Why do I need a landing page?")]
    [InlineData("Tại sao tôi cần trang web")]
    [InlineData("What are design ideas?")]
    [InlineData("what is a landing page?")]
    [InlineData("đổi chữ trên nút này")]
    [InlineData("don't make it slop")]
    [InlineData("add yourself")]
    public async Task Other_words_are_answered_as_before(string words)
    {
        await Type(words);
        await Settled();
        Assert.Empty(_ideas.Did);
        Assert.Single(_brain.Requests);
    }

    [Fact]
    public async Task Colours_and_font_the_user_picked_hold_for_the_page_and_its_changes()
    {
        _screen.App = DesignApp.FigmaWeb;
        await Type("tôi cần một landing page cho một tool là cánh tay phải cho designer");
        await Settled();
        _ideas.Choose(new(Idea, null, false) { Wishes = ["The font I picked: Karla."] });
        await Settled();
        Assert.Equal(["The font I picked: Karla."], _designer.Briefs[^1].Guidelines);
        await Type("bigger title");
        await Settled();
        Assert.Contains("The font I picked: Karla.", _designer.Changes[^1].Brief.Guidelines);
    }

    [Theory]
    [InlineData("don't add fuse")]
    [InlineData("đừng thêm fuse")]
    public async Task A_refusal_does_not_request_the_mascot(string words)
    {
        await Built();
        await Type(words);
        await Settled();
        var change = Assert.Single(_designer.Changes);
        Assert.False(change.AddFuse);
        Assert.Equal([words], change.Notes);
    }

    [Fact]
    public async Task A_refusal_cancels_a_pending_mascot_while_ideas_are_open()
    {
        _screen.App = DesignApp.FigmaWeb;
        await Type("I need a landing page");
        await Settled();
        await Type("add fuse");
        await Settled();
        await Type("don't add fuse");
        await Settled();
        _ideas.Choose(new(Idea, null, false));
        await Settled();
        Assert.Contains("don't add fuse", _designer.Briefs[^1].Guidelines);
        Assert.Empty(_designer.Changes);
    }

    [Fact]
    public async Task The_whole_demo()
    {
        _screen.App = DesignApp.FigmaWeb;
        await Type("tôi cần một landing page cho một tool là cánh tay phải cho designer");
        await Type("dont make it slop ok?");
        Assert.Contains(MascotMood.Wink, _overlay.Moods);
        await Settled();
        _ideas.Choose(new(Idea, null, false));
        await Settled();
        Assert.Equal(["dont make it slop ok?"], _designer.Briefs[^1].Guidelines);
        var first = Assert.Single(_jobs);
        Assert.Equal((DesignApp.FigmaWeb, "<svg 1/>"), (first.StaysOn, first.Paste));
        Assert.Contains("X 0 and Y 0", first.Goal);
        Assert.Contains("Circle anything", _overlay.Reply);

        // A silent loop on the page asks what to change.
        _overlay.Typed = new("bigger headline", []);
        Circle();
        await Settled();
        var circled = _designer.Changes[^1];
        Assert.Equal(["bigger headline"], circled.Notes);
        Assert.Equal(Circled, circled.Circled!.ScreenBounds);
        Assert.Contains("version 2", _jobs[^1].Goal);

        await Type("I want it quieter, more like a printed manual");
        await Settled();
        Assert.Equal(["I want it quieter, more like a printed manual"], _designer.Changes[^1].Notes);
        Assert.Null(_designer.Changes[^1].Circled);

        await Type("hãy thêm bạn vào vì đây là web của bạn mà");
        await Settled();
        Assert.Contains(MascotMood.Surprised, _overlay.Moods);
        Assert.True(_designer.Changes[^1].AddFuse);
        Assert.Contains("TIA", _jobs[^1].Paste);
        Assert.EndsWith("isn't slop?", _overlay.Reply);
        Assert.Equal(4, _jobs.Count);

        // The places stay open, so the next change can still move Fuse.
        await Type("move the mascot left");
        await Settled();
        Assert.Contains("PLACE", _designer.Changes[^1].Current.Svg);
        Assert.Empty(_brain.Requests);
    }

    [Fact]
    public async Task A_picture_is_compared_with_the_page_before_it_is_built()
    {
        _screen.App = DesignApp.FigmaWeb;
        var file = System.IO.Path.GetTempFileName() + ".png";
        await System.IO.File.WriteAllBytesAsync(file, [1, 2, 3]);
        await Type("tôi muốn làm theo design này", file);
        await Settled();
        Assert.Empty(_ideas.Did);
        Assert.True(_designer.Directions[0] is { IsTheirs: true, Picture: [1, 2, 3] });
        Assert.Same(_designer.Directions[0], Assert.Single(_designer.Changes).Reference);
        Assert.Equal("<svg 2/>", Assert.Single(_jobs).Paste);
        System.IO.File.Delete(file);
    }

    [Fact]
    public async Task A_loop_in_the_ideas_window_picks_there()
    {
        await Type("I need a landing page for a bakery");
        await Settled();
        Circle();
        await Settled();
        Assert.Equal(Circled, _ideas.Picked);
        Assert.Empty(_brain.Requests);
    }

    [Fact]
    public async Task Taking_over_stops_and_go_on_finishes()
    {
        _workEnds = new(FreeStyleEnd.TookOver, "the mouse", 1, 0);
        await Built();
        Assert.Contains("go on", _overlay.Reply);
        _workEnds = new(FreeStyleEnd.Done, "ok", 1, 1);
        await Type("tiếp tục đi");
        await Settled();
        Assert.Equal(2, _jobs.Count);
        Assert.DoesNotContain("do not paste again", _jobs[0].Goal);
        Assert.Contains("do not paste again", _jobs[1].Goal);
        Assert.Single(_designer.Directions);
    }

    [Fact]
    public async Task Without_figma_in_front_a_new_file_is_opened_and_waited_for()
    {
        _screen.App = DesignApp.Unknown;
        await Type("I need a landing page for a bakery");
        await Settled();
        _ideas.Choose(new(Idea, null, false));
        await Settled();
        Assert.Equal(["https://figma.new/"], _opened.Select(o => o.AbsoluteUri));
        Assert.Contains("go on", _overlay.Error);
        Assert.Empty(_jobs);
    }

    [Fact]
    public async Task Questions_and_other_apps_keep_their_own_answers_while_a_page_is_open()
    {
        await Built();
        await Type("which font goes with this?");
        _screen.App = DesignApp.PowerPoint;
        await Type("make the title bigger");
        await Settled();
        Assert.Equal(2, _brain.Requests.Count);
        Assert.Single(_jobs);
    }

    [Fact]
    public async Task A_failed_change_is_said_and_its_note_is_kept()
    {
        await Built();
        _designer.Fails = new PageDesignException("The page can't be used. Try again.", "x");
        await Type("bigger headline");
        await Settled();
        Assert.Equal("The page can't be used. Try again.", _overlay.Error);
        _designer.Fails = null;
        await Type("and a darker button");
        await Settled();
        Assert.Equal(["bigger headline", "and a darker button"], _designer.Changes[^1].Notes);
    }

    [Fact]
    public async Task Closing_the_ideas_or_a_new_conversation_ends_it()
    {
        await Type("I need a landing page for a bakery");
        await Settled();
        _ideas.Dismiss();
        await Type("make it blue");
        Assert.Single(_brain.Requests);
        await Built();
        _overlay.NewConversation();
        await Settled();
        await Type("make it blue");
        Assert.Equal(2, _brain.Requests.Count);
    }

    private sealed class FakeDesigner : IPageDesigner
    {
        private int _pages;
        public List<PageBrief> Briefs { get; } = [];
        public List<PageDirection> Directions { get; } = [];
        public List<PageChange> Changes { get; } = [];
        public PageDesign? Last;
        public Exception? Fails;
        private PageDesign Next(string inside = "") => Last = new($"<svg {++_pages}{inside}/>", 1440, 3000, "A calm page");

        public async IAsyncEnumerable<PageIdea> IdeasAsync(PageBrief brief, [EnumeratorCancellation] CancellationToken ct = default)
        {
            Briefs.Add(brief);
            await Task.Yield();
            yield return new PageIdea.Search("design tool");
            yield return new PageIdea.Layout(Idea);
        }

        public Task<PageDesign> DrawAsync(PageBrief brief, PageDirection direction, CancellationToken ct = default)
        {
            Briefs.Add(brief);
            Directions.Add(direction);
            return Task.FromResult(Next());
        }

        public Task<PageDesign> ReviseAsync(PageChange change, CancellationToken ct = default)
        {
            Changes.Add(change);
            return Fails is not null ? Task.FromException<PageDesign>(Fails) : Task.FromResult(Next(change.AddFuse ? " PLACE" : ""));
        }
    }

    private sealed class FakeIdeas : IIdeasWindow
    {
        public List<string> Did { get; } = [];
        public PixelRect? Picked;
        public PixelRect? Bounds { get; private set; }
        public void Open(PixelPoint near) { Did.Add("open"); Bounds = new(0, 0, 400, 300); }
        public void AddLayout(LayoutIdea idea) => Did.Add("idea " + idea.Title);
        public void Search(string query) => Did.Add("search " + query);
        public void EndLayouts(string? problem) => Did.Add("end " + problem);
        public void Close() => Bounds = null;
        public void Pick(PixelRect region) => Picked = region;
        public void Choose(PageDirection direction) { Bounds = null; Chosen?.Invoke(direction); }
        public void Dismiss() { Bounds = null; Dismissed?.Invoke(); }
        public event Action<PageDirection>? Chosen;
        public event Action? Dismissed;
    }
}

using Fuse.Contracts;
using Fuse.Design;

namespace Fuse.Brain.Tests;

public class ReplyTests
{
    private static readonly UiElement Save = new(12, "Button", "Save", new PixelRect(-700, 200, 40, 20));

    private static List<BrainEvent> Read(string answer, int chunk = int.MaxValue, RequestKind kind = RequestKind.Question, PixelRect? region = null, List<string>? problems = null)
    {
        var request = TestData.Ask("", kind, TestData.Screen(elements: Save), region);
        var image = region is { } r ? RegionImage.Crop(request.Screen!.Screenshot, r) : request.Screen!.Screenshot;
        var reader = new ReplyReader(request, image, request.Screen.Elements, new FakeAdvisor(), d => problems?.Add(d));
        var events = new List<BrainEvent>();
        foreach (var piece in answer.Chunk(Math.Min(chunk, answer.Length))) events.AddRange(reader.Push(new string(piece)));
        events.AddRange(reader.Finish());
        return events;
    }

    [Fact]
    public void An_answer_reads_the_same_wherever_it_is_cut()
    {
        const string answer = "Bấm [POINT:#12:Lưu]Lưu. Giá [cũ] là a[0], [POI không phải tag. [BOX:10,20,30,40:Nút|blue]Đây [[CIRCLE:1,2,3,4]"
            + "[PLAN]{\"summary\":\"Đổi ] [x]\",\"steps\":[{\"description\":\"d\",\"action\":\"a\",\"arguments\":{\"t\":\"[1]\",\"n\":5}}]}[/PLAN] xong [";
        var whole = Read(answer);
        Assert.Equal("Bấm Lưu. Giá [cũ] là a[0], [POI không phải tag. Đây [ xong [", whole.TextOf());
        Assert.Equal(new BrainEvent.Point(new PointTarget(12, new PixelPoint(60, 55), "Lưu")), whole.OfType<BrainEvent.Point>().Single());
        Assert.Equal([new ScreenMark(MarkKind.Box, new PixelRect(10, 20, 30, 40), "Nút", "#0090FF"), new ScreenMark(MarkKind.Circle, new PixelRect(1, 2, 3, 4), null, null)],
            whole.OfType<BrainEvent.Mark>().Select(m => m.Value));
        var step = whole.OfType<BrainEvent.Plan>().Single().Value.Steps.Single();
        Assert.Equal("[1]", step.Arguments["t"]);
        Assert.Equal("5", step.Arguments["n"]);

        for (var chunk = 1; chunk < 40; chunk++)
        {
            var cut = Read(answer, chunk);
            Assert.Equal(whole.TextOf(), cut.TextOf());
            Assert.Equal(whole.Where(e => e is BrainEvent.Point or BrainEvent.Mark), cut.Where(e => e is BrainEvent.Point or BrainEvent.Mark));
            Assert.Single(cut.OfType<BrainEvent.Plan>());
        }
    }

    [Fact]
    public void Text_is_not_held_back_longer_than_needed()
    {
        var parser = new ReplyParser();
        Assert.Equal([new ReplyPart.Text("Xin chào ")], parser.Push("Xin chào [PO"));
        Assert.Equal([new ReplyPart.Text("[PO tốt")], parser.Push(" tốt"));
    }

    [Theory]
    [InlineData("[POINT:400,10:x]")]      // one past the right edge
    [InlineData("[POINT:#99:x]")]         // not a listed control
    [InlineData("[POINT:abc:x]")]
    [InlineData("[POINT:-5,10:x]")]
    [InlineData("[BOX:10,10,0,5:x]")]
    [InlineData("[BOX:10,300,5,5:x]")]
    [InlineData("[BOX:10,10,5:x]")]
    [InlineData("[ARROW:10,10")]          // the answer stopped inside it
    public void A_pointer_that_cannot_be_right_is_reported_and_not_drawn(string tag)
    {
        var problems = new List<string>();
        var events = Read("Ở đây" + tag, problems: problems);
        Assert.Equal("Ở đây", events.TextOf());
        Assert.Single(events);
        Assert.Single(problems);
    }

    [Fact]
    public void A_box_past_the_edge_is_cut_to_the_image() =>
        Assert.Equal(new PixelRect(390, 290, 10, 10), ((BrainEvent.Mark)Read("[BOX:390,290,50,50]").Single()).Value.Bounds);

    [Fact]
    public void Marks_in_a_review_are_moved_back_to_the_full_screenshot()
    {
        // The region starts at image pixel 100,50, so the crop's own 10,10 is 110,60 in the screenshot.
        var events = Read("[BOX:10,10,20,20][POINT:10,10:x]", kind: RequestKind.RegionSuggestions, region: new PixelRect(-600, 200, 200, 100));
        Assert.Equal(new PixelRect(110, 60, 20, 20), events.OfType<BrainEvent.Mark>().Single().Value.Bounds);
        Assert.Equal(new PixelPoint(110, 60), events.OfType<BrainEvent.Point>().Single().Target.ImagePoint);
    }

    [Theory]
    [InlineData("[PLAN]{\"summary\":\"s\",\"steps\":[]}[/PLAN]")]
    [InlineData("[PLAN]{\"summary\":\"s\"}[/PLAN]")]
    [InlineData("[PLAN]{\"summary\":\"s\",\"steps\":[{\"description\":\"d\",\"action\":\"\"}]}[/PLAN]")]
    [InlineData("[PLAN]{\"summary\":\"s\",\"steps\":[")]
    [InlineData("[REVIEW]nope[/REVIEW]")]
    [InlineData("[IMAGE]{\"prompt\":\"p\",\"portrait\":\"yes\",\"usesScreen\":false}[/IMAGE]")]
    [InlineData("[IMAGE][][/IMAGE]")]
    public void A_damaged_block_fails_instead_of_half_working(string answer) =>
        Assert.Contains("sk again", Assert.Throws<BrainException>(() => Read(answer)).UserMessage);

    [Fact]
    public void Half_an_emoji_in_a_plan_does_not_cost_the_answer()
    {
        var plan = Read("""[PLAN]{"summary":"s \ud83d","steps":[{"description":"d","action":"a","arguments":{"text":"x \ud83d"}}]}[/PLAN]""").OfType<BrainEvent.Plan>().Single().Value;
        Assert.Equal(("s \uFFFD", "x \uFFFD"), (plan.Summary, plan.Steps[0].Arguments["text"]));
    }

    [Fact]
    public void Image_requests_are_read() =>
        Assert.Equal(new BrainEvent.ImageNeeded("A cat", true, false), Read("[IMAGE]{\"prompt\":\"A cat\",\"portrait\":true,\"usesScreen\":false}[/IMAGE]").Single());

    private const string Flaws = """[{"title":"Chữ \"nhỏ\" ] }","fix":"24 px","severity":"major","bounds":[90,40,50,50]},{"title":"Lệch","fix":"Căn trái","severity":"minor","bounds":[500,0,5,5]}]""";
    private const string Rest = ""","palettes":[{"name":"Ấm","why":"","colors":[{"hex":"#FFFFFF","role":"nền"},{"hex":"#000000","role":"chữ"}]}],"ideas":[]}[/REVIEW]""";

    private static (ReplyReader Reader, List<BrainEvent> Events) Review()
    {
        var request = TestData.Ask("", RequestKind.RegionSuggestions, TestData.Screen(), new PixelRect(-600, 200, 200, 100)); // a 100x50 crop
        return (new ReplyReader(request, RegionImage.Crop(request.Screen!.Screenshot, request.Region!.Value), [], new DesignAdvisor(), _ => { }), []);
    }

    [Theory]
    [InlineData("{\"flaws\":", 1)]
    [InlineData("```json\n{ \"flaws\" : ", 7)]
    public void Flaws_are_shown_once_when_their_list_ends_and_again_with_the_rest(string start, int chunk)
    {
        var (reader, events) = Review();
        void Push(string text) { foreach (var c in text.Chunk(chunk)) events.AddRange(reader.Push(new string(c))); }

        Push("Một câu. [REVIEW]" + start + Flaws[..^1]);
        Assert.Empty(events.OfType<BrainEvent.Suggestions>());
        events.AddRange(reader.Push("]"));
        var early = events.OfType<BrainEvent.Suggestions>().Single().Review;
        // The same rules as for the whole review: cut to the crop, and dropped when outside it.
        Assert.Equal(new DesignFlaw("Chữ \"nhỏ\" ] }", "24 px", FlawSeverity.Major, new PixelRect(90, 40, 10, 10)), early.Flaws.Single());
        Assert.Empty(early.Palettes);
        Assert.Empty(early.Ideas);

        Push(start[0] == '`' ? Rest.Replace("[/REVIEW]", "\n```[/REVIEW]") : Rest);
        events.AddRange(reader.Finish());
        var all = events.OfType<BrainEvent.Suggestions>().Select(s => s.Review).ToList();
        Assert.Equal([(1, 0), (1, 1), (1, 1)], all.Select(r => (r.Flaws.Count, r.Palettes.Count)));
        Assert.All(all, r => Assert.Equal(early.Flaws, r.Flaws));
        Assert.Equal("Một câu. ", events.TextOf());
    }

    private const string Because = ""","reasons":[{"principle":"readability","why":"w1"},{"principle":"alignment","why":"w2"}]""";

    [Theory]
    [InlineData(1)]
    [InlineData(10_000)] // the reasons and the end of the block in one piece
    public void Reasons_reach_flaws_already_shown(int chunk)
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws));
        foreach (var piece in (Because + Rest).Chunk(chunk)) events.AddRange(reader.Push(new string(piece)));
        events.AddRange(reader.Finish());

        var all = events.OfType<BrainEvent.Suggestions>().Select(s => s.Review).ToList();
        Assert.Equal(("", ""), (all[0].Flaws.Single().Why, all[0].Flaws.Single().Principle));
        Assert.Equal(("w1", "readability"), (all[^1].Flaws.Single().Why, all[^1].Flaws.Single().Principle));
        Assert.Equal(all[0].Flaws.Single(), all[^1].Flaws.Single() with { Why = "", Principle = "" });
        if (chunk == 1) Assert.Equal((0, 0), (all[1].Palettes.Count, all[1].Ideas.Count)); // shown before the palettes are written
    }

    [Fact]
    public void A_review_that_breaks_after_its_flaws_still_fails()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws + ",\"palettes\":["));
        Assert.Single(events);
        Assert.Throws<BrainException>(() => reader.Finish().ToList());
        (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws + ","));
        Assert.Single(events);
        Assert.Throws<BrainException>(() => reader.Push("nope}[/REVIEW]").ToList());
    }

    [Theory]
    [InlineData("{\"flaws\":[]")]                 // a clean design: nothing to show yet
    [InlineData("{\"flaws\":[{\"title\":\"x\"}]")] // nothing usable
    [InlineData("{\"ideas\":[{\"flaws\":[1]}]")]    // not the review's own list
    [InlineData("{\"flaws\":[nope]")]
    public void Nothing_is_shown_early_without_usable_flaws(string body)
    {
        var (reader, events) = Review();
        foreach (var c in "[REVIEW]" + body + ",") events.AddRange(reader.Push(c.ToString()));
        Assert.Empty(events);
    }

    [Fact]
    public void A_review_that_arrives_whole_is_shown_once()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws + Rest));
        Assert.Single(events);
    }

    private const string Palettes = """[{"name":"Ấm","why":"","colors":[{"hex":"#FFFFFF","role":"nền"},{"hex":"#000000","role":"chữ"}]}]""";
    private static string Idea(string title) => $$"""{"title":"{{title}}","why":"a, b] }","previewSvg":"<svg viewBox='0 0 320 180'><text x='1' y='9'>[\"{]</text></svg>"}""";
    private static string Whole(string flaws) => $$"""{"flaws":{{flaws}},"palettes":{{Palettes}},"ideas":[{{Idea("Một")}}, {{Idea("Hai")}},{{Idea("Ba")}}]}""";

    private static (int, int, int) Size(DesignReview r) => (r.Flaws.Count, r.Palettes.Count, r.Ideas.Count);

    [Fact]
    public void Each_part_is_shown_at_its_last_character()
    {
        var (reader, _) = Review();
        var shown = new List<(string Until, DesignReview Review)>();
        var said = "[REVIEW]";
        Assert.Empty(reader.Push(said));
        foreach (var c in Whole(Flaws) + "[/REVIEW]")
        {
            said += c;
            foreach (var e in reader.Push(c.ToString()).Cast<BrainEvent.Suggestions>()) shown.Add((said, e.Review));
        }
        Assert.Empty(reader.Finish());
        Assert.Equal([(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 1, 2), (1, 1, 3), (1, 1, 3)], shown.Select(s => Size(s.Review)));
        Assert.EndsWith(Flaws, shown[0].Until);
        Assert.EndsWith(Palettes, shown[1].Until);
        Assert.EndsWith(Idea("Một"), shown[2].Until);
        Assert.EndsWith(Idea("Hai"), shown[3].Until);
        Assert.EndsWith(Idea("Ba"), shown[4].Until);
        Assert.EndsWith("[/REVIEW]", shown[5].Until);
        // Nothing shown early differs from the finished review.
        var last = shown[^1].Review;
        Assert.All(shown, s =>
        {
            Assert.Equal(last.Flaws, s.Review.Flaws);
            Assert.Equal(last.Ideas.Take(s.Review.Ideas.Count), s.Review.Ideas);
            Assert.All(s.Review.Palettes, p => Assert.Equal(last.Palettes[0].Colors, p.Colors));
        });
    }

    [Fact]
    public void A_review_ends_the_same_wherever_it_is_cut()
    {
        for (var chunk = 1; chunk < 60; chunk++)
        {
            var (reader, events) = Review();
            foreach (var piece in ("Một câu. [REVIEW]" + Whole(Flaws) + "[/REVIEW] Xong.").Chunk(chunk)) events.AddRange(reader.Push(new string(piece)));
            events.AddRange(reader.Finish());
            Assert.Equal("Một câu.  Xong.", events.TextOf());
            var sizes = events.OfType<BrainEvent.Suggestions>().Select(s => Size(s.Review)).ToList();
            Assert.Equal((1, 1, 3), sizes[^1]);
            Assert.Equal(sizes.Order(), sizes);
        }
    }

    [Fact]
    public void Without_flaws_the_palettes_come_first()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":[]"));
        Assert.Empty(events);
        events.AddRange(reader.Push(",\"palettes\":" + Palettes));
        Assert.Equal((0, 1, 0), Size(((BrainEvent.Suggestions)events.Single()).Review));
    }

    [Fact]
    public void Parts_written_before_the_flaws_wait_for_them()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"palettes\":" + Palettes + ","));
        Assert.Empty(events);
        events.AddRange(reader.Push("\"flaws\":" + Flaws));
        Assert.Equal((1, 1, 0), Size(((BrainEvent.Suggestions)events.Single()).Review));
    }

    [Fact]
    public void An_idea_that_cannot_be_used_is_not_announced()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws + ",\"ideas\":["));
        events.AddRange(reader.Push("{\"title\":\"\"}"));
        Assert.Single(events);
        events.AddRange(reader.Push("," + Idea("Hai")));
        Assert.Equal("Hai", ((BrainEvent.Suggestions)events[^1]).Review.Ideas.Single().Title);

        (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]{\"flaws\":" + Flaws));
        events.AddRange(reader.Push(",\"ideas\":{\"a\":" + Idea("Một") + "}")); // not a list, so the finished review has no ideas
        Assert.Single(events);
    }

    private const string Other = """[{"title":"Khác","fix":"Xóa hết","severity":"critical","bounds":[0,0,9,9]}]""";

    [Theory]
    [InlineData("\"flaws\":" + Flaws + ",\"flaws\":" + Other)]
    [InlineData("\"flaws\":" + Flaws + ",\"fl\\u0061ws\":" + Other)]
    [InlineData("\"flaws\":" + Flaws + ",\"palettes\":[],\"palettes\":" + Palettes)]
    [InlineData("\"note\":1,\"flaws\":" + Flaws + ",\"note\":2")]
    [InlineData("/* \"flaws\":" + Flaws + ", */ \"flaws\":" + Other)] // shown early from a comment, so the end differs
    public void A_review_that_could_change_its_flaws_is_refused(string inside)
    {
        foreach (var chunk in (int[])[1, 10_000])
        {
            var (reader, events) = Review();
            var refused = Assert.Throws<BrainException>(() =>
            {
                foreach (var piece in ("[REVIEW]{" + inside + "}").Chunk(chunk)) events.AddRange(reader.Push(new string(piece)));
                events.AddRange(reader.Push("[/REVIEW]"));
            });
            Assert.Contains("sk again", refused.UserMessage);
            Assert.DoesNotContain(events.OfType<BrainEvent.Suggestions>(), s => s.Review.Flaws.Any(f => f.Title == "Khác"));
        }
    }

    [Fact]
    public void A_second_review_cannot_replace_the_first()
    {
        var (reader, events) = Review();
        events.AddRange(reader.Push("[REVIEW]" + Whole(Flaws) + "[/REVIEW]"));
        Assert.Single(events);
        Assert.Throws<BrainException>(() => reader.Push("[REVIEW]{\"flaws\":" + Other).ToList());
        (reader, _) = Review();
        Assert.Throws<BrainException>(() => reader.Push("[REVIEW]" + Whole(Flaws) + "[/REVIEW][REVIEW]" + Whole(Other) + "[/REVIEW]").ToList());
    }

    [Fact]
    public void Reading_time_grows_with_the_length_and_not_its_square()
    {
        // One long drawing, one character at a time. Rereading it all each time would look at 80 billion characters.
        var (reader, events) = Review();
        foreach (var e in reader.Push("[REVIEW]{\"flaws\":" + Flaws + ",\"ideas\":[{\"previewSvg\":\"")) events.Add(e);
        var clock = System.Diagnostics.Stopwatch.StartNew();
        for (var i = 0; i < 400_000; i++) foreach (var e in reader.Push("x")) events.Add(e);
        Assert.True(clock.Elapsed < TimeSpan.FromSeconds(5), clock.Elapsed.ToString());
        Assert.Single(events);
    }

    [Theory]
    [InlineData(120, 400, 2)]
    [InlineData(121, 10, 1)]
    [InlineData(10, 401, 1)]
    public void A_flaw_as_long_as_a_page_is_dropped_and_the_others_stay(int title, int fix, int kept)
    {
        string Flaw(string t, string f) => $$"""{"title":"{{t}}","fix":"{{f}}","severity":"major","bounds":[0,0,10,10]}""";
        var json = $$"""{"flaws":[{{Flaw(new('a', title), new('b', fix))}},{{Flaw("Chữ mờ", "Đổi màu")}}]}""";
        Assert.Equal(kept, new DesignAdvisor().ParseReview(json, TestData.Screen().Screenshot).Flaws.Count);
    }
}

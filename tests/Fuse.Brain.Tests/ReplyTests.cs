using Fuse.Contracts;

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
        Assert.Contains("Hãy hỏi lại", Assert.Throws<BrainException>(() => Read(answer)).UserMessage);

    [Fact]
    public void Image_requests_are_read() =>
        Assert.Equal(new BrainEvent.ImageNeeded("A cat", true, false), Read("[IMAGE]{\"prompt\":\"A cat\",\"portrait\":true,\"usesScreen\":false}[/IMAGE]").Single());
}

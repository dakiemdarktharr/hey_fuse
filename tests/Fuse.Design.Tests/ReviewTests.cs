using System.Text.Json;
using System.Xml.Linq;
using Fuse.Contracts;

namespace Fuse.Design.Tests;

public class ReviewTests
{
    private static readonly Screenshot Region = new([], 400, 300, new PixelRect(1000, 500, 800, 600));
    private const string Svg = "<svg viewBox='0 0 320 240'><rect x='10' y='10' width='300' height='40' fill='#112233'/><text x='20' y='90' font-size='18'>Tiêu đề</text></svg>";

    private readonly DesignAdvisor _advisor = new();
    private readonly List<string> _notes = [];

    public ReviewTests() => _advisor.Diagnostic += _notes.Add;

    private DesignReview Parse(string json) => _advisor.ParseReview(json, Region);

    private static string Flaw(string bounds, string severity = "major", string title = "t") =>
        $$"""{"title":"{{title}}","fix":"f","severity":"{{severity}}","bounds":{{bounds}}}""";

    private static string Flaws(params string[] flaws) => $$"""{"flaws":[{{string.Join(',', flaws)}}]}""";

    private static string Idea(string svg) => JsonSerializer.Serialize(new { ideas = new[] { new { title = "A", why = "b", previewSvg = svg } } });

    [Fact]
    public void ReadsACorrectReview()
    {
        var review = Parse($$"""
            {"flaws":[{"title":"Chữ mờ","fix":"Đổi sang #222222","severity":"critical","bounds":[10,20,100,30]}],
             "palettes":[{"name":"Ấm","why":"gần gũi","colors":[{"hex":"#ff8800","role":"accent"},{"hex":"#FFFFFF","role":"background"}]}],
             "ideas":[{"title":"Lưới","why":"rõ","previewSvg":"{{Svg}}"}]}
            """);

        var flaw = Assert.Single(review.Flaws);
        Assert.Equal(("Chữ mờ", FlawSeverity.Critical, new PixelRect(10, 20, 100, 30)), (flaw.Title, flaw.Severity, flaw.Bounds));
        Assert.Equal(["#FF8800", "#FFFFFF"], Assert.Single(review.Palettes).Colors.Select(c => c.Hex));
        Assert.Contains("Tiêu đề", Assert.Single(review.Ideas).PreviewSvg);
        Assert.Empty(_notes);
    }

    [Theory]
    [InlineData("")]
    [InlineData("Here is my review")]
    [InlineData("[1,2]")]
    [InlineData("{}")]
    [InlineData("""{"flaws":[],"palettes":[],"ideas":[]}""")]
    [InlineData("""{"flaws":"none"}""")]
    [InlineData("""{"flaws":[{"title":"t","fix":"f","bounds":[900,900,5,5]}]}""")]
    [InlineData("""{"ideas":[{"title":"t","why":"w","previewSvg":"not svg"}]}""")]
    [InlineData("""{"flaws":[{"title":"t",""")]
    public void RejectsOutputThatCannotBeUsed(string json) => Assert.Throws<FormatException>(() => Parse(json));

    [Fact]
    public void HalfAnEmojiDoesNotCostTheReview()
    {
        var review = Parse(Flaws(Flaw("[1,1,5,5]", title: @"Bad \ud83d"), Flaw("[2,2,5,5]", title: @"Good \ud83d\ude00 \\ud83d")));
        Assert.Equal(["Bad \uFFFD", "Good \U0001F600 \\ud83d"], review.Flaws.Select(f => f.Title));
    }

    [Fact]
    public void AcceptsACodeFenceAndTrailingCommas()
    {
        var review = Parse("```json\n{\"flaws\":[" + Flaw("[1,1,5,5]") + ",],}\n```");

        Assert.Single(review.Flaws);
    }

    [Theory]
    [InlineData("[400,0,10,10]")]
    [InlineData("[0,300,10,10]")]
    [InlineData("[-20,0,10,10]")]
    [InlineData("[10,10,0,10]")]
    [InlineData("[10,10,-5,10]")]
    [InlineData("[10,10,10]")]
    [InlineData("""["1","2","3","4"]""")]
    [InlineData("null")]
    [InlineData("[1e999,0,10,10]")]
    public void DropsFlawsThatAreNotInTheImage(string bounds)
    {
        var review = Parse(Flaws(Flaw(bounds, title: "bad"), Flaw("[1,1,5,5]", title: "good")));

        Assert.Equal("good", Assert.Single(review.Flaws).Title);
        Assert.Contains(_notes, n => n.Contains("Dropped a flaw: its bounds"));
        Assert.DoesNotContain(_notes, n => n.Contains("bad")); // what the review says stays out of the log
    }

    [Fact]
    public void CutsBoundsToTheImageAndRoundsFractions()
    {
        var review = Parse(Flaws(Flaw("[-10,290.4,50,40]")));

        Assert.Equal(new PixelRect(0, 290, 40, 10), review.Flaws[0].Bounds);
    }

    [Fact]
    public void PutsTheWorstFirstAndKeepsFive()
    {
        var review = Parse(Flaws(
            Flaw("[1,1,5,5]", "minor", "a"), Flaw("[1,1,5,5]", "huge", "b"), Flaw("[1,1,5,5]", "Major", "c"),
            Flaw("[1,1,5,5]", "minor", "d"), Flaw("[1,1,5,5]", "minor", "e"), Flaw("[1,1,5,5]", "critical", "f")));

        Assert.Equal(["f", "c", "a", "b", "d"], review.Flaws.Select(f => f.Title));
        Assert.Contains(_notes, n => n.Contains("Kept 5 of 6"));
        Assert.Contains("A flaw has no usable severity; shown as minor.", _notes);
    }

    [Fact]
    public void KeepsOnlyRealHexColors()
    {
        var review = Parse("""
            {"palettes":[
              {"name":"ok","colors":[{"hex":"abc","role":"a"},{"hex":"#12345G"},{"hex":"red"},{"hex":"#FFFF"},{"hex":"#010203","role":"b"}]},
              {"name":"thin","colors":[{"hex":"#000000"},{"hex":"rgb(0,0,0)"}]}]}
            """);

        var palette = Assert.Single(review.Palettes);
        Assert.Equal(["#AABBCC", "#010203"], palette.Colors.Select(c => c.Hex));
        Assert.Contains(_notes, n => n.Contains("Dropped a palette"));
        Assert.DoesNotContain(_notes, n => n.Contains("thin")); // what the review says stays out of the log
    }

    [Theory]
    [InlineData("<script>alert(1)</script>")]
    [InlineData("<image href='https://evil.example/a.png' width='10' height='10'/>")]
    [InlineData("<use href='#x'/>")]
    [InlineData("<foreignObject><body xmlns='http://www.w3.org/1999/xhtml'>x</body></foreignObject>")]
    [InlineData("<style>@import url(https://evil.example/a.css);</style>")]
    [InlineData("<a href='javascript:alert(1)'><rect width='5' height='5'/></a>")]
    [InlineData("<animate attributeName='href' to='https://evil.example'/>")]
    [InlineData("<rect width='5' height='5' onload='alert(1)' onclick='evil()'/>")]
    [InlineData("<rect width='5' height='5' fill='url(https://evil.example/a.svg#p)'/>")]
    [InlineData("<rect width='5' height='5' style='fill:url(https://evil.example/a)'/>")]
    [InlineData("<rect width='5' height='5' xmlns:x='http://www.w3.org/1999/xlink' x:href='https://evil.example'/>")]
    [InlineData("<rect width='5' height='5' class='evil' id='evil' filter='url(#evil)'/>")]
    [InlineData("<text x='1' y='9' font-family='url(evil)'>ok<script>evil()</script></text>")]
    [InlineData("<g xmlns='http://www.w3.org/1999/xhtml'><script>evil()</script></g>")]
    public void StripsEverythingActiveOrExternal(string hostile)
    {
        var review = Parse(Idea($"<svg viewBox='0 0 10 10' onload='evil()'><line x1='0' y1='0' x2='5' y2='5' stroke='red'/>{hostile}</svg>"));

        var svg = review.Ideas[0].PreviewSvg;
        foreach (var banned in (string[])["evil", "script", "href", "url(", "onload", "onclick", "style", "foreignObject", "alert"])
            Assert.DoesNotContain(banned, svg, StringComparison.OrdinalIgnoreCase);
        Assert.Equal("svg", XElement.Parse(svg).Name.LocalName);
        Assert.NotEmpty(_notes);
    }

    [Theory]
    [InlineData("<!DOCTYPE svg [<!ENTITY x SYSTEM 'file:///c:/windows/win.ini'>]><svg viewBox='0 0 1 1'><text>&x;</text></svg>")]
    [InlineData("<!DOCTYPE svg [<!ENTITY a 'aaaa'><!ENTITY b '&a;&a;&a;'>]><svg viewBox='0 0 1 1'><text>&b;</text></svg>")]
    [InlineData("<html><body/></html>")]
    [InlineData("<svg viewBox='0 0 10 10'></svg>")]
    [InlineData("<svg viewBox='0 0 0 10'><rect width='1' height='1'/></svg>")]
    [InlineData("<svg><rect width='1' height='1'/></svg>")]
    [InlineData("<svg viewBox='0 0 10 10'><rect width='1' height='1'></svg>")]
    public void RejectsUnusableSvg(string svg) => Assert.Throws<FormatException>(() => Parse(Idea(svg)));

    [Fact]
    public void RejectsOversizedAndDeeplyNestedSvg()
    {
        var deep = "<svg viewBox='0 0 1 1'>" + string.Concat(Enumerable.Repeat("<g>", 500)) + string.Concat(Enumerable.Repeat("</g>", 500)) + "</svg>";
        var many = "<svg viewBox='0 0 1 1'>" + string.Concat(Enumerable.Repeat("<rect/>", 200)) + "</svg>";
        var long_ = "<svg viewBox='0 0 1 1'><text>" + new string('a', 30_000) + "</text></svg>";

        foreach (var svg in (string[])[deep, many, long_]) Assert.Throws<FormatException>(() => Parse(Idea(svg)));
    }

    [Fact]
    public void AHostileAttributeCannotStallTheCheck()
    {
        var transform = string.Concat(Enumerable.Repeat("scale(1)      ", 250)) + "x";

        var review = Parse(Idea($"<svg viewBox='0 0 1 1'><rect width='1' height='1' transform='{transform}'/></svg>"));

        Assert.DoesNotContain("transform", review.Ideas[0].PreviewSvg);
    }

    [Fact]
    public void RepairsCommonSvgMistakes()
    {
        var review = Parse(Idea("<svg xmlns='http://www.w3.org/2000/svg' width='320' height='200'><text x='4' y='20' style='fill: #123456; font-weight:bold'>Q&A &amp; more</text></svg>"));

        var svg = XElement.Parse(review.Ideas[0].PreviewSvg);
        Assert.Equal("0 0 320 200", svg.Attribute("viewBox")!.Value);
        var text = Assert.Single(svg.Elements());
        Assert.Equal(("Q&A & more", "#123456", "bold"), (text.Value, text.Attribute("fill")!.Value, text.Attribute("font-weight")!.Value));
    }

    [Fact]
    public void OneBadIdeaDoesNotLoseTheOthers()
    {
        var review = Parse(JsonSerializer.Serialize(new
        {
            ideas = new[] { new { title = "broken", previewSvg = "<svg" }, new { title = "fine", previewSvg = Svg } },
        }));

        Assert.Equal("fine", Assert.Single(review.Ideas).Title);
        Assert.Contains(_notes, n => n.Contains("Dropped a layout idea"));
        Assert.DoesNotContain(_notes, n => n.Contains("broken")); // what the review says stays out of the log
    }

    [Fact]
    public void GuideLetsAFinishedDesignHaveNoFlaws()
    {
        var guide = DesignAdvisor.Guide;

        Assert.Contains("Many finished designs have no flaws", guide);
        Assert.Contains("what a still picture cannot show", guide);
        // Asking for these made reviews criticise every clean screen.
        Assert.DoesNotContain("touch targets", guide);
        Assert.DoesNotContain("visible states for hover", guide);
        // An empty flaw list next to other content is a usable review.
        Assert.Empty(Parse("""{"flaws":[],"palettes":[{"name":"a","colors":[{"hex":"#000000"},{"hex":"#FFFFFF"}]}],"ideas":[]}""").Flaws);
    }

    [Fact]
    public void GuideAndSchemaDescribeWhatTheParserReads()
    {
        using var schema = JsonDocument.Parse(DesignAdvisor.ReviewSchema);
        var properties = schema.RootElement.GetProperty("properties");

        Assert.Equal(["flaws", "reasons", "palettes", "ideas"], properties.EnumerateObject().Select(p => p.Name));
        foreach (var list in properties.EnumerateObject())
            foreach (var field in list.Value.GetProperty("items").GetProperty("properties").EnumerateObject())
                Assert.Contains($"\"{field.Name}\"", DesignAdvisor.Guide);
        var principles = properties.GetProperty("reasons").GetProperty("items").GetProperty("properties").GetProperty("principle").GetProperty("enum");
        Assert.Equal(DesignAdvisor.Principles, principles.EnumerateArray().Select(p => p.GetString()));
        Assert.Contains(string.Join(", ", DesignAdvisor.Principles), DesignAdvisor.Guide);
    }

    [Fact]
    public void EachReasonStaysWithItsOwnFlaw()
    {
        // The second flaw is dropped and the third sorts first; neither may shift a reason onto another flaw.
        var review = Parse($$"""
            {"flaws":[{{Flaw("[1,1,5,5]", "minor", "a")}},{{Flaw("[900,900,5,5]", "major", "gone")}},{{Flaw("[1,1,5,5]", "critical", "c")}}],
             "reasons":[{"principle":"Color","why":"a  why\nhere"},{"principle":"spacing","why":"gone"},{"principle":"vibes","why":"c why"}]}
            """);

        Assert.Equal([("c", "", "c why"), ("a", "colour", "a why here")], review.Flaws.Select(f => (f.Title, f.Principle, f.Why)));
        Assert.Contains(_notes, n => n.Contains("Unknown principle of 5 characters"));
        Assert.DoesNotContain(_notes, n => n.Contains("vibes")); // what the review says stays out of the log
    }

    [Theory]
    [InlineData("")]
    [InlineData(""","reasons":[{"principle":"contrast","why":"only one"}]""")]
    [InlineData(""","reasons":"none" """)]
    public void FlawsWithoutMatchingReasonsAreKeptBare(string reasons)
    {
        var review = Parse($$"""{"flaws":[{{Flaw("[1,1,5,5]")}},{{Flaw("[1,1,5,5]")}}]{{reasons}}}""");

        Assert.Equal(2, review.Flaws.Count);
        Assert.All(review.Flaws, f => Assert.Equal(("", ""), (f.Why, f.Principle)));
    }
}

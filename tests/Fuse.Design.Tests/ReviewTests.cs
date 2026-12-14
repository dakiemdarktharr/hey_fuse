using System.Text.Json;
using System.Xml.Linq;
using Fuse.Contracts;

namespace Fuse.Design.Tests;

public class ReviewTests
{
    private static readonly Screenshot Region = new([], 400, 300, new PixelRect(1000, 500, 800, 600));
    private static readonly string[] Lines = ["R 10,10,300,40 #112233", "T 20,90,18,n #000000 Tiêu đề"];

    private readonly DesignAdvisor _advisor = new();
    private readonly List<string> _notes = [];

    public ReviewTests() => _advisor.Diagnostic += _notes.Add;

    private DesignReview Parse(string json) => _advisor.ParseReview(json, Region);

    private static string Flaw(string bounds, string severity = "major", string title = "t") =>
        $$"""{"title":"{{title}}","fix":"f","severity":"{{severity}}","bounds":{{bounds}}}""";

    private static string Flaws(params string[] flaws) => $$"""{"flaws":[{{string.Join(',', flaws)}}]}""";

    private static string Idea(params string[] sketch) =>
        JsonSerializer.Serialize(new { ideas = new[] { new { title = "A", why = "b", size = new[] { 320, 240 }, sketch } } });

    private string Clean(string svg) => SvgSanitizer.Clean(svg, _notes.Add);

    private XElement[] Drawn(params string[] sketch) => [.. XElement.Parse(Parse(Idea(sketch)).Ideas[0].PreviewSvg).Elements()];

    [Fact]
    public void ReadsACorrectReview()
    {
        var review = Parse($$"""
            {"flaws":[{"title":"Chữ mờ","fix":"Đổi sang #222222","severity":"critical","bounds":[10,20,100,30]}],
             "palettes":[{"name":"Ấm","why":"gần gũi","colors":[{"hex":"#ff8800","role":"accent"},{"hex":"#FFFFFF","role":"background"}]}],
             "ideas":[{"title":"Lưới","why":"rõ","size":[320,240],"sketch":{{JsonSerializer.Serialize(Lines)}}}]}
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
    [InlineData("""{"ideas":[{"title":"t","why":"w","previewSvg":"<svg viewBox='0 0 1 1'><rect width='1' height='1'/></svg>"}]}""")]
    [InlineData("""{"flaws":[{"title":"t",""")]
    public void RejectsOutputThatCannotBeUsed(string json) => Assert.Throws<FormatException>(() => Parse(json));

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
        Assert.Contains(_notes, n => n.Contains("bad"));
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
        Assert.Contains(_notes, n => n.Contains("\"b\" has no usable severity"));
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
        Assert.Contains(_notes, n => n.Contains("thin"));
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
        var svg = Clean($"<svg viewBox='0 0 10 10' onload='evil()'><line x1='0' y1='0' x2='5' y2='5' stroke='red'/>{hostile}</svg>");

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
    public void RejectsUnusableSvg(string svg) => Assert.Throws<FormatException>(() => Clean(svg));

    [Fact]
    public void RejectsOversizedAndDeeplyNestedSvg()
    {
        var deep = "<svg viewBox='0 0 1 1'>" + string.Concat(Enumerable.Repeat("<g>", 500)) + string.Concat(Enumerable.Repeat("</g>", 500)) + "</svg>";
        var many = "<svg viewBox='0 0 1 1'>" + string.Concat(Enumerable.Repeat("<rect/>", 200)) + "</svg>";
        var long_ = "<svg viewBox='0 0 1 1'><text>" + new string('a', 30_000) + "</text></svg>";

        foreach (var svg in (string[])[deep, many, long_]) Assert.Throws<FormatException>(() => Clean(svg));
    }

    [Fact]
    public void AHostileAttributeCannotStallTheCheck()
    {
        var transform = string.Concat(Enumerable.Repeat("scale(1)      ", 250)) + "x";

        var cleaned = Clean($"<svg viewBox='0 0 1 1'><rect width='1' height='1' transform='{transform}'/></svg>");

        Assert.DoesNotContain("transform", cleaned);
    }

    [Fact]
    public void RepairsCommonSvgMistakes()
    {
        var svg = XElement.Parse(Clean("<svg xmlns='http://www.w3.org/2000/svg' width='320' height='200'><text x='4' y='20' style='fill: #123456; font-weight:bold'>Q&A &amp; more</text></svg>"));

        Assert.Equal("0 0 320 200", svg.Attribute("viewBox")!.Value);
        var text = Assert.Single(svg.Elements());
        Assert.Equal(("Q&A & more", "#123456", "bold"), (text.Value, text.Attribute("fill")!.Value, text.Attribute("font-weight")!.Value));
    }

    [Fact]
    public void OneBadIdeaDoesNotLoseTheOthers()
    {
        var review = Parse(JsonSerializer.Serialize(new
        {
            ideas = new[]
            {
                new { title = "broken", size = new[] { 320, 240 }, sketch = new[] { "Z 1,2" } },
                new { title = "fine", size = new[] { 320, 240 }, sketch = Lines },
            },
        }));

        Assert.Equal("fine", Assert.Single(review.Ideas).Title);
        Assert.Contains(_notes, n => n.Contains("broken"));
    }

    [Fact]
    public void DrawsEveryKindOfShape()
    {
        var shapes = Drawn(
            "R 1,2,30,40 #112233 r8 s#445566", "C 5,6,7 none s#abc", "E 1,2,3,4 #FFFFFF",
            "L 0,0,10,10 #FF0000", "P #00FF00 M0 0 L10-5 q1,2 3,4 A5 5 0 0 1 20 20 Z", "T 9,8,12,be #000000 s#FFFFFF Hết");

        Assert.Equal(["rect", "circle", "ellipse", "line", "path", "text"], shapes.Select(s => s.Name.LocalName));
        string At(int i, string name) => shapes[i].Attribute(name)?.Value ?? "";
        Assert.Equal(("1", "2", "30", "40", "8", "#112233", "#445566"), (At(0, "x"), At(0, "y"), At(0, "width"), At(0, "height"), At(0, "rx"), At(0, "fill"), At(0, "stroke")));
        Assert.Equal(("none", "#ABC"), (At(1, "fill"), At(1, "stroke")));
        Assert.Equal(("3", "4"), (At(2, "rx"), At(2, "ry")));
        Assert.Equal(("10", "#FF0000", ""), (At(3, "x2"), At(3, "stroke"), At(3, "fill")));
        Assert.Equal("M0 0 L10 -5 q1 2 3 4 A5 5 0 0 1 20 20 Z", At(4, "d"));
        Assert.Equal(("bold", "end", "12", "#FFFFFF", "Hết"), (At(5, "font-weight"), At(5, "text-anchor"), At(5, "font-size"), At(5, "stroke"), shapes[5].Value));
        Assert.Empty(_notes);
    }

    [Theory]
    [InlineData("Giảm 30% cho bánh sinh nhật")]
    [InlineData("\"Nói\" 'vậy' <script>alert(1)</script> & &amp; thế")]
    [InlineData("</text><image href='https://evil.example'/>")]
    [InlineData("r8 s#000 M0 0")]
    public void KeepsTextAsText(string words)
    {
        var text = Assert.Single(Drawn($"T 1,20,12,nm #000000 {words}"));

        Assert.Equal(("text", words, "middle"), (text.Name.LocalName, text.Value, text.Attribute("text-anchor")!.Value));
        Assert.Empty(text.Elements());
    }

    [Theory]
    [InlineData("X 1,2,3,4 #000000")]
    [InlineData("r 1,2,3,4 #000000")]
    [InlineData("R 1,2,3 #000000")]
    [InlineData("R 1,2,-3,4 #000000")]
    [InlineData("R 1,2,3,0 #000000")]
    [InlineData("C 1,2,-3 #000000")]
    [InlineData("R 1,2,99999,4 #000000")]
    [InlineData("R 1,2,1e3,4 #000000")]
    [InlineData("R NaN,2,3,4 #000000")]
    [InlineData("R 1,2,3,4 red")]
    [InlineData("R 1,2,3,4 url(#a)")]
    [InlineData("R 1,2,3,4")]
    [InlineData("R 1,2,3,4 #000000 onload=alert(1)")]
    [InlineData("C 1,2,3 #000000 r8")]
    [InlineData("T 1,2,12,x #000000 chữ")]
    [InlineData("T 1,2,12,n #000000")]
    [InlineData("T 1,2,-12,n #000000 chữ")]
    [InlineData("T 1,2,12,n #000000 a\u0001b")]
    [InlineData("P #000000 L0 0 L1 1")]
    [InlineData("P #000000 M0 0 L1")]
    [InlineData("P #000000 M0 0 X1 1")]
    [InlineData("P #000000 M0 0 L99999 1")]
    [InlineData("P #000000 M0 0 A5 5 0 2 1 9 9")]
    [InlineData("<rect width='9' height='9'/>")]
    [InlineData("")]
    public void DropsAndReportsALineItCannotRead(string line)
    {
        var shape = Assert.Single(Drawn(line, "R 1,1,5,5 #000000"));

        Assert.Equal("rect", shape.Name.LocalName);
        Assert.Contains("unreadable sketch line", Assert.Single(_notes));
    }

    [Fact]
    public void AllowsShapesThatStartOffTheView() => Assert.Equal("-20", Drawn("R -20,-5,50,50 #000000")[0].Attribute("x")!.Value);

    [Theory]
    [InlineData("""{"title":"t","size":[320,240],"sketch":[]}""")]
    [InlineData("""{"title":"t","size":[320,240],"sketch":["?",7]}""")]
    [InlineData("""{"title":"t","size":[320,240]}""")]
    [InlineData("""{"title":"t","sketch":["R 1,1,5,5 #000000"]}""")]
    [InlineData("""{"title":"t","size":[0,240],"sketch":["R 1,1,5,5 #000000"]}""")]
    [InlineData("""{"title":"t","size":[320,1e9],"sketch":["R 1,1,5,5 #000000"]}""")]
    public void DropsAnIdeaWithNothingToDraw(string idea)
    {
        var review = Parse($$"""{"flaws":[{{Flaw("[1,1,5,5]")}}],"ideas":[{{idea}}]}""");

        Assert.Empty(review.Ideas);
        Assert.Contains(_notes, n => n.Contains("Dropped layout idea"));
    }

    [Fact]
    public void KeepsTheCheckersLimitsOnASketch()
    {
        foreach (var sketch in (string[][])[[.. Enumerable.Repeat("R 1,1,5,5 #000000", 81)], ["T 1,9,9,n #000000 " + new string('a', 30_000)]])
            Assert.Throws<FormatException>(() => Parse(Idea(sketch)));
    }

    [Fact]
    public void TheExampleInTheGuideDraws()
    {
        var example = DesignAdvisor.Guide.Split('\n').Single(l => l.TrimStart().StartsWith("Example:", StringComparison.Ordinal));
        var sketch = JsonSerializer.Deserialize<string[]>(example[example.IndexOf('[')..].Trim())!;

        Assert.Equal(sketch.Length, Drawn(sketch).Length);
        Assert.Empty(_notes);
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

        Assert.Equal(["flaws", "palettes", "ideas"], properties.EnumerateObject().Select(p => p.Name));
        foreach (var list in properties.EnumerateObject())
            foreach (var field in list.Value.GetProperty("items").GetProperty("properties").EnumerateObject())
                Assert.Contains($"\"{field.Name}\"", DesignAdvisor.Guide);
    }
}

namespace Fuse.Design.Tests;

public class PageSvgTests
{
    private const string Art = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\"><circle r=\"5\" fill=\"#FF5C00\"/></svg>";

    [Fact]
    public void Artwork_in_pixels_matches_unitless_places()
    {
        const string svg = """<svg viewBox="0 0 1440 900"><rect id="fuse-logo" x="80px" y="20px" width="132px" height="44px"/><rect id="fuse-mascot" x="80px" y="20px" width="132px" height="44px"/></svg>""";
        var expected = PageSvg.Fill(PageSvg.Clean(svg.Replace("px", ""), _ => { }), Art, Art);
        Assert.Equal(2, expected.Filled);
        Assert.Equal(expected, PageSvg.Fill(PageSvg.Clean(svg, _ => { }), Art, Art));
    }

    [Theory]
    [InlineData("fuse-mascot", "translate(400 100)")]
    [InlineData("fuse-logo", "rotate(45)")]
    public void A_transformed_place_is_like_a_transformed_parent(string id, string transform)
    {
        var place = $"""<rect id="{id}" x="30" y="40" width="220" height="220" """;
        string Render(string body) => PageSvg.Fill(PageSvg.Clean($"""<svg viewBox="0 0 1440 900">{body}</svg>""", _ => { }), Art, Art).Svg;
        var attribute = $"""transform="{transform}" """;
        Assert.Equal(Render($"<g {attribute}>{place}/></g>"), Render($"{place}{attribute}/>"));
    }

    [Fact]
    public void Fuse_artwork_fills_the_places_left_for_it()
    {
        var page = PageSvg.Clean("""<svg viewBox="0 0 1440 900"><rect id="hero" width="10" height="10"/><g><rect id="fuse-mascot" x="100" y="100" width="200" height="200"/></g><rect id="fuse-logo" x="80" y="20" width="400" height="50"/></svg>""", _ => { });
        Assert.DoesNotContain("hero", page);
        var (svg, filled) = PageSvg.Fill(page, Art, Art);
        Assert.Equal(2, filled);
        Assert.Contains("translate(100 150) scale(2)", svg);
        Assert.Contains("translate(80 20) scale(1)", svg);
        Assert.DoesNotContain("fuse-", svg);
    }

    [Fact]
    public void Words_in_two_styles_keep_the_space_between_them()
    {
        var page = PageSvg.Clean("""<svg viewBox="0 0 1440 900"><text x="80" y="200"><tspan>Bring the</tspan> <tspan fill="#FF5C00">toaster</tspan></text></svg>""", _ => { });
        Assert.Contains("the</tspan> <tspan", PageSvg.Fill(page, Art, Art).Svg);
    }

    [Fact]
    public void A_page_may_be_larger_than_a_thumbnail_but_not_endless()
    {
        string With(int n) => $"<svg viewBox=\"0 0 1440 900\">{string.Concat(Enumerable.Repeat("<rect width=\"1\" height=\"1\"/>", n))}</svg>";
        PageSvg.Clean(With(300), _ => { });
        Assert.Throws<FormatException>(() => PageSvg.Clean(With(500), _ => { }));
    }
}

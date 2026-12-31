namespace Fuse.Design.Tests;

public class SlopCheckTests
{
    private static string Page(string body, string ground = "#EAF1EE") => PageSvg.Clean($"<svg viewBox=\"0 0 1440 2000\"><rect width=\"1440\" height=\"2000\" fill=\"{ground}\"/>{body}</svg>", _ => { });
    private static string Text(string words, int x, int y, int size, string more = "fill=\"#101814\"", string font = "Archivo") => $"<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" font-family=\"{font}\" {more}>{words}</text>";
    private static readonly string Clean = Text("Bring the toaster. Leave with it working", 80, 300, 88) + Text("Volunteers mend it with you at the bench on the first Saturday.", 80, 370, 20)
        + "<rect x=\"80\" y=\"410\" width=\"220\" height=\"52\" rx=\"4\" fill=\"#0B4A3A\"/>" + Text("Book a bench", 108, 443, 18, "fill=\"#FFFFFF\"") + Text("What to bring", 80, 900, 40);

    [Fact]
    public void A_page_that_made_its_own_choices_is_left_alone() => Assert.Empty(SlopCheck.Find(Page(Clean)));

    public static TheoryData<string, string> Signs => new()
    {
        { Text("HOW IT WORKS", 80, 850, 13), "labels above" },
        { Text("01", 80, 1100, 14) + Text("02", 400, 1100, 14), "Numbered" },
        { "<rect x=\"80\" y=\"160\" width=\"180\" height=\"32\" rx=\"16\" fill=\"#FFFFFF\"/>" + Text("Now in beta", 100, 181, 14), "badge above" },
        { Text("Tools", 80, 1200, 40) + Text("Open hours", 80, 1300, 40) + Text("We have everything you need.", 80, 1330, 18) + Text("Find us here", 80, 1500, 40) + Text("We are easy to find.", 80, 1530, 18) + Text("Every item gets a second life.", 80, 935, 18), "one more small line" },
        { Text("Volunteers mend it with you at the bench on the first Saturday.", 80, 1900, 16), "Said 2 times" },
        { Text("Free · Local · Open", 80, 1900, 16), "dots" },
        { Text("Elevate your repairs", 80, 1900, 20), "Worn words" },
        { Text("Not a shop. A bench.", 80, 1900, 20), "Forced contrast" },
        { Text("Fix it. Keep it. Love it.", 80, 1900, 20), "Forced contrast" },
        { Text("Trusted by 10,000 teams", 80, 1900, 20), "Proof" },
        { Text("Book now →", 80, 1900, 18), "Arrows" },
        { Text("Fix ✨ it", 80, 1900, 18), "Emoji" },
        { Text("Mend <tspan fill=\"#FF5C00\">everything</tspan>", 80, 1900, 40), "One word" },
        { Text("tiny", 80, 1900, 9), "under 11" },
        { Text("Hard to read", 80, 1900, 16, "fill=\"#B9C4BF\""), "Too faint" },
        { Text("98%", 80, 1900, 48) + Text("12k", 480, 1900, 48) + Text("4.9", 880, 1900, 48), "big figures" },
        { string.Concat(new[] { 80, 520, 960 }.Select(x => $"<rect x=\"{x}\" y=\"1200\" width=\"400\" height=\"260\" rx=\"12\" fill=\"#FFFFFF\"/>" + Text("Title here", x + 24, 1300, 22) + Text("Some words", x + 24, 1340, 16))), "3 equal cards" },
        { "<rect x=\"80\" y=\"1200\" width=\"400\" height=\"260\" fill=\"#FFFFFF\"/><rect x=\"80\" y=\"1200\" width=\"4\" height=\"260\" fill=\"#0F9D58\"/>", "stripe" },
        { "<rect x=\"80\" y=\"1200\" width=\"400\" height=\"60\" fill=\"#6366F1\"/>", "Purple" },
    };

    [Theory, MemberData(nameof(Signs))]
    public void Each_sign_is_found_alone(string added, string sign) => Assert.Contains(sign, Assert.Single(SlopCheck.Find(Page(Clean + added))));

    [Fact]
    public void The_two_defaults_of_type_and_ground_are_found()
    {
        Assert.Contains("Space Grotesk", Assert.Single(SlopCheck.Find(Page(Text("A bench for everyone", 80, 300, 88, font: "Space Grotesk")))));
        Assert.Contains("Cream", Assert.Single(SlopCheck.Find(Page(Text("A bench for everyone", 80, 300, 88, font: "Lora"), "#F4F0E6"))));
    }

    [Fact]
    public void What_the_user_asked_for_is_theirs()
    {
        var page = Page(Clean + "<rect x=\"80\" y=\"1200\" width=\"400\" height=\"60\" fill=\"#6366F1\"/>" + Text("HOW IT WORKS", 80, 850, 13));
        Assert.Equal(2, SlopCheck.Find(page).Count);
        Assert.Empty(SlopCheck.Find(page, "Màu TÍM nhé, with an eyebrow"));
    }

    [Fact]
    public void Words_in_two_styles_are_read_with_the_space_between_them() =>
        Assert.Contains("Proof", Assert.Single(SlopCheck.Find(Page(Clean + Text("<tspan>Trusted</tspan> <tspan>by our neighbours</tspan>", 80, 1900, 20)))));

    [Fact]
    public void Sizes_in_percent_are_parts_of_the_page()
    {
        const string white = "fill=\"#FFFFFF\"", grey = "fill=\"#B9C4BF\"";
        Assert.Empty(SlopCheck.Find(Page(Clean + "<rect y=\"50%\" width=\"100%\" height=\"300\" fill=\"#111111\"/>" + Text("Open every day until nine", 80, 1100, 20, white))));
        // The page's only ground.
        var page = PageSvg.Clean($"<svg viewBox=\"0 0 1440 2000\"><rect width=\"100%\" height=\"100%\" fill=\"#FFFFFF\"/>{Text("Open every day until nine", 80, 1100, 20, grey)}</svg>", _ => { });
        Assert.Contains("Too faint", Assert.Single(SlopCheck.Find(page)));
    }

    [Fact]
    public void A_line_made_to_stall_the_check_does_not()
    {
        var clock = System.Diagnostics.Stopwatch.StartNew();
        SlopCheck.Find(Page(Text("1" + string.Concat(Enumerable.Repeat("ms", 1500)) + "!!!x", 80, 300, 88)));
        Assert.True(clock.Elapsed < TimeSpan.FromSeconds(2), $"{clock.Elapsed}");
    }

    [Fact]
    public void Places_inside_moved_groups_are_where_they_show()
    {
        var page = Page(Clean + $"<g transform=\"translate(80 1000)\">{Text("Opening hours here", 0, 100, 40)}</g>" + Text("WHEN", 80, 1050, 13));
        Assert.Contains("\"WHEN\"", Assert.Single(SlopCheck.Find(page)));
    }
}

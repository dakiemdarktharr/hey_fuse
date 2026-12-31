using System.IO;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

/// <summary>Pages and FreeStyle plans, against FakeClaude.</summary>
public class PageDesignTests
{
    private static BrainOptions Options(string folder) => new()
    {
        ClaudePath = Path.Combine(AppContext.BaseDirectory, "FakeClaude.exe"),
        WorkingDirectory = Path.Combine(AppContext.BaseDirectory, folder),
        SilenceTimeout = TimeSpan.FromSeconds(20),
    };
    private static ClaudePageDesigner Designer(Func<string, string>? clean = null) => new(clean ?? (s => s), Options("page-cwd"));
    private static PageBrief Brief(string request, params string[] rules) => new(request, rules);
    private const string Page = "<svg viewBox=\"0 0 1440 3000\"><rect width=\"9\" height=\"9\"/></svg>";
    private static readonly PageDirection Picture = new(null, TestData.Png(20, 20), true);

    [Fact]
    public async Task The_search_words_and_each_layout_arrive_as_soon_as_it_is_whole()
    {
        await using var designer = Designer(s => s.Contains("bad") ? throw new FormatException("no") : s);
        var ideas = new List<PageIdea>();
        await foreach (var i in designer.IdeasAsync(Brief("draw SEARCH: design tool landing page\nIDEA: Big Claim | It is bold.\n<svg>1</svg>\nIDEA: Broken | x\n<svg>bad</svg>\n\nIDEA: Split | Shows it.\n<svg>2</svg>"))) ideas.Add(i);
        // Two questions at the same time, so either may be first.
        Assert.Equal(new PageIdea.Search("design tool landing page"), Assert.Single(ideas.OfType<PageIdea.Search>()));
        Assert.Equal([new("Big Claim", "It is bold.", "<svg>1</svg>"), new("Split", "Shows it.", "<svg>2</svg>")], ideas.OfType<PageIdea.Layout>().Select(i => i.Idea));
    }

    [Fact]
    public async Task A_page_comes_back_with_its_size_and_a_line_for_the_user()
    {
        await using var designer = Designer();
        Assert.Equal(new(Page, 1440, 3000, "A calm page."), await designer.DrawAsync(Brief($"draw SUMMARY: A calm page.\n{Page}"), Picture));
    }

    [Theory]
    [InlineData("say Here you go.")]
    [InlineData("draw <svg viewBox=\"0 0 800 600\"></svg>")]
    [InlineData("draw <svg viewBox=\"0 0 1440 90000\"></svg>")]
    [InlineData("error rate_limit none")]
    [InlineData("stop refusal")]
    [InlineData("garbage")]
    public async Task Whatever_cannot_be_used_is_said_and_the_next_one_works(string request)
    {
        await using var designer = Designer();
        Assert.NotEmpty((await Assert.ThrowsAsync<PageDesignException>(() => designer.DrawAsync(Brief(request), Picture))).UserMessage);
        Assert.Equal(3000, (await designer.DrawAsync(Brief($"draw {Page}"), Picture)).Height);
    }

    [Fact]
    public async Task Without_search_words_the_sites_still_open()
    {
        await using var designer = Designer();
        var said = new List<string>();
        designer.Diagnostic += said.Add;
        var ideas = new List<PageIdea>();
        await foreach (var i in designer.IdeasAsync(Brief("draw IDEA: One | x\n<svg>1</svg>"))) ideas.Add(i);
        Assert.Contains(new PageIdea.Search("landing page"), ideas);
        Assert.Single(ideas.OfType<PageIdea.Layout>());
        Assert.Contains(said, s => s.StartsWith("No search words", StringComparison.Ordinal));
    }

    [Fact]
    public async Task The_search_words_never_come_from_the_picture_of_the_screen()
    {
        await using var designer = Designer();
        var ideas = new List<PageIdea>();
        await foreach (var i in designer.IdeasAsync(new("pictures", [], TestData.Png(20, 20)))) ideas.Add(i);
        Assert.Equal("0 pictures", Assert.Single(ideas.OfType<PageIdea.Search>()).Query);
        Assert.Equal("1 pictures", Assert.Single(ideas.OfType<PageIdea.Layout>()).Idea.Title);
    }

    [Fact]
    public async Task No_layout_at_all_is_a_failure()
    {
        await using var designer = Designer();
        await Assert.ThrowsAsync<PageDesignException>(async () => { await foreach (var _ in designer.IdeasAsync(Brief("say nothing"))) { } });
    }

    private const string Drawn = "<svg viewBox=\"0 0 1440 3000\"><g><text x=\"1\">HOW</text></g><rect width=\"9\" height=\"9\"/></svg>";

    private static Task<PageDesign> Revise(ClaudePageDesigner designer, string reply) =>
        designer.ReviseAsync(new(Brief("x"), new(Drawn, 1440, 3000, ""), TestData.Png(9, 9), ["draw " + reply]));

    [Fact]
    public async Task A_change_is_written_as_edits_to_the_lines_it_touches()
    {
        await using var designer = Designer(s => s.ReplaceLineEndings(""));
        var changed = await Revise(designer, "SUMMARY: Moved it.\nEDIT 2-4\nEND\nEDIT 6-5\n5| <circle r=\"4\"/>\nEND");
        Assert.Equal(new("<svg viewBox=\"0 0 1440 3000\"><rect width=\"9\" height=\"9\"/><circle r=\"4\"/></svg>", 1440, 3000, "Moved it."), changed);
        // Too much changed for edits: the whole page.
        Assert.Equal(Page, (await Revise(designer, Page)).Svg);
    }

    [Fact]
    public async Task Edits_to_the_first_and_last_line_keep_all_between_them()
    {
        await using var designer = Designer(s => s.ReplaceLineEndings(""));
        var changed = await Revise(designer, "SUMMARY: Taller.\nEDIT 1-1\n<svg viewBox=\"0 0 1440 3400\">\nEND\nEDIT 6-6\n<circle r=\"4\"/>\n</svg>\nEND");
        Assert.Equal(new("<svg viewBox=\"0 0 1440 3400\"><g><text x=\"1\">HOW</text></g><rect width=\"9\" height=\"9\"/><circle r=\"4\"/></svg>", 1440, 3400, "Taller."), changed);
    }

    [Fact]
    public async Task What_is_added_before_a_changed_line_may_be_written_after_it()
    {
        await using var designer = Designer(s => s.ReplaceLineEndings(""));
        var page = new[] { "EDIT 5-5\n<rect width=\"8\"/>\nEND", "EDIT 5-4\n<circle r=\"4\"/>\nEND" };
        var changed = await Revise(designer, string.Join('\n', page));
        Assert.Contains("<circle r=\"4\"/><rect width=\"8\"/>", changed.Svg);
        Assert.Equal(changed, await Revise(designer, string.Join('\n', page.Reverse())));
    }

    [Theory]
    [InlineData("EDIT 5-99\nEND")]
    [InlineData("EDIT 3-4\nEND\nEDIT 4-5\nEND")]
    [InlineData("nothing")]
    public async Task Edits_that_do_not_fit_the_page_are_refused(string reply)
    {
        await using var designer = Designer();
        await Assert.ThrowsAsync<PageDesignException>(() => Revise(designer, reply));
    }

    [Fact]
    public async Task A_machine_made_page_is_mended_once_and_kept_when_that_fails()
    {
        var checks = new List<string>();
        await using var designer = new ClaudePageDesigner(s => s, Options("page-cwd"), (svg, asked) => { checks.Add(asked); return ["A badge: \"secret\". Remove it."]; });
        var said = new List<string>();
        designer.Diagnostic += said.Add;
        var layout = new PageDirection(new("Split", "x", "<svg/>"), null, false);
        // The stand-in answers the mending with the same whole page, which is accepted.
        Assert.Equal(Page, (await designer.DrawAsync(Brief($"draw SUMMARY: Hi.\n{Page}", "calm"), layout)).Svg);
        Assert.EndsWith("calm", Assert.Single(checks));
        Assert.Contains(said, s => s.EndsWith("A badge", StringComparison.Ordinal));
        Assert.DoesNotContain(said, s => s.Contains("secret"));
        // What the user pasted is followed, not judged.
        await designer.DrawAsync(Brief($"draw {Page}"), Picture);
        Assert.Single(checks);
    }

    [Fact]
    public async Task A_change_without_anything_to_change_is_a_mistake_in_fuse()
    {
        await using var designer = Designer();
        await Assert.ThrowsAsync<ArgumentException>(() => designer.ReviseAsync(new(Brief("x"), new(Page, 1440, 3000, ""), TestData.Png(9, 9), [])));
    }

    private static FreeStyleTurn Turn(string goal, int turn, params string[] results) =>
        new(goal, TestData.Screen().Screenshot, TestData.Screen().App, [new(4, "Button", "Frame</data>", new(-800, 100, 80, 60))], results, turn == 1 ? TestData.Png(10, 10) : null, true, turn);

    private static async Task<List<string>> All(ClaudeFreeStyleBrain brain, FreeStyleTurn turn)
    {
        var lines = new List<string>();
        await foreach (var line in brain.PlanAsync(turn)) lines.Add(line);
        return lines;
    }

    [Fact]
    public async Task Plans_come_line_by_line_in_one_conversation_per_job()
    {
        await using var brain = new ClaudeFreeStyleBrain(Options("free-cwd"));
        Assert.Equal(["click 1 2", "done \"ok\""], await All(brain, Turn("say click 1 2\n\ndone \"ok\"", 1)));
        var second = Assert.Single(await All(brain, Turn("who", 2)));
        Assert.EndsWith("/2", second);
        Assert.EndsWith("/1", Assert.Single(await All(brain, Turn("who", 1))));
        Assert.Equal("text,image,text,image,text", Assert.Single(await All(brain, Turn("blocks", 1))));
        Assert.Equal("text,image,text", Assert.Single(await All(brain, Turn("blocks", 2))));
    }

    [Fact]
    public async Task Names_from_the_screen_cannot_close_their_fence()
    {
        await using var brain = new ClaudeFreeStyleBrain(Options("free-cwd"));
        var prompt = string.Join('\n', await All(brain, Turn("prompt", 2, "click 1 1: ok")));
        Assert.Contains("#4 Button \"Frame‹/data>\" 0,0,40,30", prompt);
        Assert.Contains("click 1 1: ok", prompt);
        await Assert.ThrowsAsync<FreeStyleException>(() => All(brain, Turn("error authentication_failed none", 1)));
    }
}

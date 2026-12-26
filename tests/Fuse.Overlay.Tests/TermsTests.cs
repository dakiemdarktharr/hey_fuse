using System.IO;
using System.Text.RegularExpressions;
using Fuse.Overlay.Terms;

namespace Fuse.Overlay.Tests;

public sealed class TermsTests
{
    [Fact]
    public void Every_one_of_the_hundred_terms_has_a_name_a_meaning_and_a_clip()
    {
        var terms = Regex.Matches(TermsWindow.Read("terms.js"), """^\s*\[(\d+), ['"](.+?)['"], ['"](.+?)['"], ['"](.+)['"]\]""", RegexOptions.Multiline);
        Assert.Equal(Enumerable.Range(1, 100), terms.Select(t => int.Parse(t.Groups[1].Value)));
        Assert.Equal(100, terms.Select(t => t.Groups[3].Value).Distinct().Count());
        Assert.All(terms, t => Assert.InRange(t.Groups[4].Value.Length, 10, 140));
        var clips = new[] { "clips-a.js", "clips-b.js", "clips-c.js" }.SelectMany(f => Regex.Matches(TermsWindow.Read(f), @"\b(?:clip|curve|hung|overThing)\((\d+),")).Select(m => int.Parse(m.Groups[1].Value));
        Assert.Equal(Enumerable.Range(1, 100), clips.Order());
    }

    /// <summary>Opens the real window for a moment, so it runs only when asked: FUSE_LIVE_WINDOWS names a folder for its picture.</summary>
    [Fact]
    public Task In_the_real_window_the_clips_play_the_search_finds_and_Esc_closes() => Ui.RunAsync(async () =>
    {
        if (Environment.GetEnvironmentVariable("FUSE_LIVE_WINDOWS") is not { Length: > 0 } folder) return;
        var profile = Path.Combine(folder, "browser");
        using var terms = new TermsWindow(profile, _ => Assert.Fail("The browser did not start."));
        terms.Open(new(200, 200));
        async Task<string> Ask(string script)
        {
            for (var tries = 0; tries < 100; tries++, await Task.Delay(100))
                if (terms.Web?.CoreWebView2 is { } core && await core.ExecuteScriptAsync("document.querySelectorAll('article').length") == "100") return await core.ExecuteScriptAsync(script);
            throw new TimeoutException("The page did not load.");
        }
        await Ask("1");
        await Task.Delay(700);
        const string drawn = "document.querySelector('.stage').innerHTML";
        var first = await Ask(drawn);
        await Task.Delay(400);
        Assert.NotEqual(first, await Ask(drawn));
        using (var file = File.Create(Path.Combine(folder, "terms.png")))
            await terms.Web!.CoreWebView2.CapturePreviewAsync(Microsoft.Web.WebView2.Core.CoreWebView2CapturePreviewImageFormat.Png, file);
        Assert.Equal("\"Parallax\"", await Ask("lookUp('parallax'); [...document.querySelectorAll('article')].filter(a => !a.hidden).map(a => a.querySelector('h2').textContent)[0].split(' ')[0]"));
        await Ask("find.value = ''; dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))");
        for (var tries = 0; tries < 50 && terms.Web is not null; tries++) await Task.Delay(100);
        Assert.Null(terms.Web);
    });

    [Fact]
    public void The_page_is_whole_and_asks_the_internet_for_nothing()
    {
        var page = TermsWindow.Page();
        Assert.DoesNotContain("/*SCRIPTS*/", page);
        Assert.EndsWith("</html>", page.TrimEnd());
        Assert.DoesNotMatch("""(?:src|href)\s*=|https?://|@import|fetch\(""", page);
        // Nothing in a script may end it early, and WebView2 refuses a page over 2 MB.
        Assert.Single(Regex.Matches(page, "</script"));
        Assert.InRange(page.Length, 50_000, 900_000);
    }
}

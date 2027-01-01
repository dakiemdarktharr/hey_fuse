using System.Diagnostics;
using System.Reflection;
using Fuse.Contracts;

namespace Fuse.Pointing.Tests;

/// <summary>Walks made-up browser windows, because how a page is built decides what is found. No real app is read.</summary>
public class TreeWalkTests
{
    private const int Button = 50000, Group = 50026, Document = 50030;
    private static readonly PixelRect Screen = new(0, 0, 1000, 800);

    /// <summary>One element of the made-up tree. Bounds are not cut by its parent's, as in Chromium.</summary>
    private sealed record Part(int Type, string Name, PixelRect Bounds, params Part[] Children)
    {
        public bool IsOffscreen { get; init; }
        public string? Url { get; init; }
    }

    private static Part Page(string? url, PixelRect bounds, params Part[] children) => new(Document, "", bounds, children) { Url = url };

    /// <summary>Stands in for the interfaces of Windows, of which the walk calls a few members only.</summary>
    public class Stand : DispatchProxy
    {
        private Func<string, object?[], object?> _answer = null!;
        public static T For<T>(Func<string, object?[], object?> answer) where T : class
        {
            var made = Create<T, Stand>();
            ((Stand)(object)made)._answer = answer;
            return made;
        }
        protected override object? Invoke(MethodInfo? method, object?[]? args) => _answer(method!.Name, args ?? []);
    }

    private static IUiaElement Element(Part part) => Stand.For<IUiaElement>((name, args) => name switch
    {
        "FindAllBuildCache" => Stand.For<IUiaElementArray>((asked, at) => asked == "GetElement" ? Element(part.Children[(int)at[0]!]) : part.Children.Length),
        "GetCurrentPropertyValue" => part.Url,
        "get_CachedControlType" => part.Type,
        "get_CachedName" => part.Name,
        "get_CachedIsOffscreen" => part.IsOffscreen ? 1 : 0,
        "get_CachedBoundingRectangle" => new UiaRect { Left = part.Bounds.X, Top = part.Bounds.Y, Right = part.Bounds.X + part.Bounds.Width, Bottom = part.Bounds.Y + part.Bounds.Height },
        _ => null,
    });

    private static (string[] Names, string? Url, PixelRect? Page, long Ms, WebPage? Web) Walk(params Part[] inWindow)
    {
        var window = new TopWindow(-1, -1, 1, "", "", Screen, false);
        var walk = new TreeWalk(new WindowStack([window], _ => 0), [window], Screen, hostsPage: true);
        var root = Element(new(Group, "", Screen, inWindow));
        var clock = Stopwatch.StartNew();
        walk.Run(TimeSpan.FromSeconds(3), default, Stand.For<IUiAutomation>((name, _) => name switch
        {
            "ElementFromHandleBuildCache" => root,
            "CreateCacheRequest" => Stand.For<IUiaCacheRequest>((_, _) => null),
            _ => null,
        }));
        var found = walk.Snapshot();
        return ([.. found.Controls.Select(c => c.Name)], found.Url, found.Page?.Bounds, clock.ElapsedMilliseconds, found.Page);
    }

    [Fact]
    public void A_cleared_label_leaves_only_the_visible_role_and_bounds_for_page_checks()
    {
        var save = new Part(Button, "", new(100, 100, 80, 30));
        var found = Walk(new Part(Button, "", new(20, 10, 50, 20)), Page(null, Screen,
            new Part(Button, "Home", new(100, 30, 80, 30)), save, save,
            new Part(Button, "", new(300, 100, 80, 30)) { IsOffscreen = true },
            new Part(Button, "", new(400, 100, 2, 2)), new Part(50020, "", new(500, 100, 80, 30))));
        Assert.Equal(["Home"], found.Names);
        Assert.Equal(("Button", save.Bounds), Assert.Single(found.Web!.UnnamedControls));
    }

    [Fact]
    public void What_hangs_out_of_its_container_is_found()
    {
        var menu = new Part(Group, "", new(0, 60, 200, 240), new Part(Button, "In the menu", new(0, 80, 200, 40)));
        var card = new Part(Button, "Above the footer", new(300, 580, 200, 100));
        Assert.Equal(["Above the footer", "In the menu"], Walk(Page("https://a.example/", Screen,
            new Part(Group, "", new(0, 0, 1000, 60), menu), new Part(Group, "", new(0, 700, 1000, 100), card))).Names.Order());
    }

    [Fact]
    public void The_content_of_a_box_as_tall_as_the_page_is_found_after_the_box_scrolled_away()
    {
        var main = new Part(Group, "", new(0, -1000, 1000, 800), new Part(Button, "In view", new(100, 100, 100, 40)), new Part(Button, "Above", new(100, -900, 100, 40)) { IsOffscreen = true }) { IsOffscreen = true };
        Assert.Equal(["In view"], Walk(Page("https://a.example/", Screen, main)).Names);
    }

    [Fact]
    public void What_a_scrolling_part_hides_stays_out()
    {
        var list = new Part(Group, "", new(0, 0, 200, 100), new Part(Button, "Shown", new(0, 10, 200, 40)), new Part(Button, "Scrolled out", new(0, 300, 200, 40)) { IsOffscreen = true });
        Assert.Equal(["Shown"], Walk(Page("https://a.example/", Screen, list)).Names);
        // Outside a page, an app's own container still cuts what is in it.
        Assert.Equal(["Shown"], Walk(list with { Children = [list.Children[0], list.Children[1] with { IsOffscreen = false }] }, Page("https://a.example/", Screen, new Part(Group, "", Screen))).Names);
    }

    [Fact]
    public void An_empty_frame_in_the_page_is_not_waited_for()
    {
        var found = Walk(Page("https://a.example/", Screen, new Part(Button, "Save", new(10, 10, 80, 30)), Page("https://ads.example/", new(600, 100, 300, 250))));
        Assert.Equal(["Save"], found.Names);
        Assert.True(found.Ms < 1500, $"{found.Ms} ms");
    }

    [Fact]
    public void A_page_that_is_not_built_yet_is_waited_for() =>
        Assert.True(Walk(Page("https://a.example/", Screen)).Ms >= 2900);

    [Fact]
    public void The_address_is_that_of_the_page_and_not_of_a_side_panel()
    {
        var found = Walk(Page("https://panel.example/", new(0, 0, 300, 800), new Part(Group, "", new(0, 0, 10, 10))), Page("https://www.figma.com/design/a", new(300, 0, 700, 800), new Part(Group, "", new(300, 0, 10, 10))));
        Assert.Equal(("https://www.figma.com/design/a", new PixelRect(300, 0, 700, 800)), (found.Url, found.Page));
    }

    [Fact]
    public void Docked_developer_tools_are_not_the_page()
    {
        var tools = Page("devtools://devtools/bundled/devtools_app.html", Screen, new Part(Group, "", new(700, 0, 10, 10)));
        var page = Page("https://a.example/", new(0, 0, 600, 800), new Part(Group, "", new(0, 0, 10, 10)));
        foreach (var order in (Part[][])[[tools, page], [page, tools]])
        {
            var found = Walk(order);
            Assert.Equal(("https://a.example/", page.Bounds), (found.Url, found.Page));
        }
        // In a window of their own they are what the user looks at.
        Assert.Equal(Screen, Walk(tools).Page);
    }
}

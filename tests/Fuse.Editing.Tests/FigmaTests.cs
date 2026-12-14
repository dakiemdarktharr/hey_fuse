using System.Diagnostics;
using System.Net;
using System.Net.Http.Headers;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Fuse.Contracts;
using Fuse.Editing.Figma;
using static Fuse.Editing.Tests.ActionSetTests;

namespace Fuse.Editing.Tests;

/// <summary>
/// The real plugin files and the real Fuse side, joined over localhost in a hidden Edge. Only Figma itself is a stand-in (fake_figma.html),
/// so these prove the connection, the checks and the undo rules, not how the real Figma reacts.
/// </summary>
public sealed class FigmaTests : IAsyncLifetime
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-figma-").FullName;
    private readonly PictureShelf _pictures = new();
    private readonly FigmaEditor _editor;
    private readonly ClientWebSocket _page = new();
    private Process? _edge;
    private int _call;

    public FigmaTests() => _editor = new FigmaEditor(() => UiLanguage.English, _pictures, TimeSpan.FromMilliseconds(10), Path.Combine(_folder, "code.txt"));

    private static string Root([CallerFilePath] string file = "") => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(file)!, @"..\.."));

    public async Task InitializeAsync()
    {
        try { await StartAsync(); }
        catch { await DisposeAsync(); throw; } // xUnit does not clean up after a failed start
    }

    private async Task StartAsync()
    {
        _editor.Start();
        var start = new ProcessStartInfo(@"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe") { UseShellExecute = false };
        var profile = Path.Combine(_folder, "profile");
        foreach (var a in (string[])["--headless=new", "--no-first-run", "--remote-debugging-port=0", $"--user-data-dir={profile}",
            new Uri(Path.Combine(Root(), @"tests\Fuse.Editing.Tests\fake_figma.html")).AbsoluteUri]) start.ArgumentList.Add(a);
        _edge = Process.Start(start)!;
        var portFile = Path.Combine(profile, "DevToolsActivePort");
        await Until(() => Task.FromResult(File.Exists(portFile) && File.ReadAllLines(portFile).Length > 1), "Edge did not start.");
        using var http = new HttpClient();
        JsonNode? tab = null;
        await Until(async () => (tab = JsonNode.Parse(await http.GetStringAsync($"http://127.0.0.1:{File.ReadAllLines(portFile)[0]}/json"))!.AsArray()
            .FirstOrDefault(t => ((string)t!["url"]!).EndsWith("fake_figma.html"))) is not null, "The page did not open.");
        await _page.ConnectAsync(new Uri((string)tab!["webSocketDebuggerUrl"]!), default);
        await Until(async () => await Page("typeof start") == "function", "The fake Figma did not load.");
        string File_(string name) => JsonSerializer.Serialize(File.ReadAllText(Path.Combine(Root(), "plugins", "figma", name)));
        await Page($"figma.clientStorage.setAsync('code', {JsonSerializer.Serialize(_editor.ConnectionCode.Replace("-", ""))}); ''");
        await Page($"start({File_("code.js")}, {File_("ui.html")}); ''");
        await Until(() => _editor.IsAvailableAsync(), "The plugin did not connect.", () => Page("'Plugin error: ' + window.broken + ', windows: ' + frames.length"));
    }

    public async Task DisposeAsync()
    {
        _editor.Dispose();
        _page.Dispose();
        if (_edge is not null)
        {
            _edge.Kill(entireProcessTree: true);
            await _edge.WaitForExitAsync();
            _edge.Dispose();
        }
        for (var i = 0; Directory.Exists(_folder); i++)
        {
            try { Directory.Delete(_folder, true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException && i < 20) { await Task.Delay(200); } // Edge lets go of its files late
        }
    }

    private static async Task Until(Func<Task<bool>> ready, string otherwise, Func<Task<string>>? more = null)
    {
        for (var i = 0; !await ready(); i++)
        {
            if (i >= 200) Assert.Fail(more is null ? otherwise : $"{otherwise} {await more()}");
            await Task.Delay(100);
        }
    }

    /// <summary>Evaluates JavaScript in the fake Figma, which is how a test plays the user.</summary>
    private async Task<string> Page(string code)
    {
        var id = ++_call;
        var request = new JsonObject { ["id"] = id, ["method"] = "Runtime.evaluate", ["params"] = new JsonObject { ["expression"] = code, ["awaitPromise"] = true, ["returnByValue"] = true } };
        await _page.SendAsync(Encoding.UTF8.GetBytes(request.ToJsonString()), WebSocketMessageType.Text, true, default);
        while (true)
        {
            var text = new MemoryStream();
            var buffer = new byte[16384];
            ValueWebSocketReceiveResult part;
            do { part = await _page.ReceiveAsync(buffer.AsMemory(), default); text.Write(buffer, 0, part.Count); } while (!part.EndOfMessage);
            var reply = JsonNode.Parse(text.ToArray())!;
            if ((int?)reply["id"] != id) continue;
            Assert.Null(reply["result"]!["exceptionDetails"]?.ToJsonString());
            return reply["result"]!["result"]!["value"]?.ToString() ?? "";
        }
    }

    private async Task<List<EditStep>> Apply(params EditStep[] steps)
    {
        var done = new List<EditStep>();
        await foreach (var step in _editor.ApplyAsync(new EditPlan("s", DesignApp.FigmaWeb, steps))) done.Add(step);
        return done;
    }

    private async Task Refused(string says, params EditStep[] steps) =>
        Assert.Contains(says, (await Assert.ThrowsAsync<EditException>(() => Apply(steps))).UserMessage);

    private Task<string> Id(string layer) => Page($"'#' + {layer}.id");

    [LiveFact("edge")]
    public async Task Every_action_runs_and_one_undo_restores_the_page()
    {
        var picture = Path.Combine(_folder, "dot.png");
        File.WriteAllBytes(picture, PictureShelfTests.Png);
        _pictures.Add(picture);
        var before = await Page("save()");
        var text = await _editor.DescribeAsync();
        Assert.Contains("rectangle \"Box\" 50,300,100,100 fill #FF0000 selected", text);
        Assert.Contains("text \"Xin chào\\nFuse\" font mixed fonts mixed sizes #000000", text);
        Assert.Contains("auto layout horizontal gap 8", text);
        Assert.Contains("Pictures: \"dot.png\"", text);

        var (hero, title, box, row, chip) = (await Id("hero"), await Id("title"), await Id("box"), await Id("row"), await Id("chip"));
        EditStep[] steps =
        [
            Step("set_text", ("node", title), ("text", "Chào bạn nhé\nFigma")),
            Step("set_fill", ("node", box), ("color", "#0A3D62")),
            Step("set_stroke", ("node", box), ("color", "#FFFFFF"), ("width", "3")),
            Step("place", ("node", box), ("x", "60"), ("width", "240")),
            Step("set_radius", ("node", box), ("radius", "12")),
            Step("set_opacity", ("node", box), ("percent", "80")),
            Step("set_spacing", ("node", row), ("gap", "16"), ("padding", "4")),
            Step("set_order", ("node", box), ("to", "back")),
            Step("add_shape", ("kind", "frame"), ("x", "400"), ("y", "40"), ("width", "300"), ("height", "200"), ("parent", hero), ("name", "Card"), ("color", "#F6E58D"), ("radius", "8")),
            Step("add_text", ("text", "Ghi chú"), ("x", "16"), ("y", "16"), ("parent", "Card"), ("name", "Note"), ("font", "Roboto"), ("size", "18"), ("color", "#333333"), ("align", "center")),
            Step("set_font", ("node", "Note"), ("font", "Inter"), ("style", "Bold")),
            Step("add_image", ("picture", "dot.png"), ("x", "16"), ("y", "60"), ("width", "100"), ("parent", "Card"), ("name", "Photo")),
            Step("delete", ("node", chip)),
        ];
        Assert.Equal(steps, await Apply(steps));

        Assert.Equal("Chào bạn nhé\nFigma", await Page("title.characters"));
        Assert.Equal("Bold 40 | Regular 20", await Page("[0, 13].map(i => title.data.letters[i].fontName.style + ' ' + title.data.letters[i].fontSize).join(' | ')"));
        Assert.Equal("true", await Page("String(hero.children[0].id === box.id && box.x === 60 && box.width === 240 && box.opacity === 0.8 && box.cornerRadius === 12)"));
        Assert.Equal("Note,Photo", await Page("hero.children.find(n => n.name === 'Card').children.map(n => n.name).join()"));
        Assert.Equal("100x50", await Page("(p => p.width + 'x' + p.height)(hero.children.find(n => n.name === 'Card').children[1])"));
        Assert.Equal("0", await Page("String(row.children.length)"));

        await _editor.UndoLastPlanAsync();
        // Layers the plan made stay in the fake's table as removed, so compare the ones that were there.
        Assert.Equal(before, await Page($"JSON.stringify(JSON.parse(save()).slice(0, {JsonNode.Parse(before)!.AsArray().Count}))"));
        Assert.Contains("nothing to undo", (await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync())).UserMessage);
    }

    [LiveFact("edge")]
    public async Task Undo_skips_selection_but_keeps_the_users_later_work()
    {
        var box = await Id("box");
        await Apply(Step("place", ("node", box), ("x", "99")));
        await Page("page.data.selection = [title]; commit(); ''");
        await _editor.UndoLastPlanAsync();
        Assert.Equal("50", await Page("String(box.x)"));

        await Apply(Step("place", ("node", box), ("x", "99")));
        await Page("window.remoteEdit = true; chip.opacity = 0.5; ''");
        await Task.Delay(100);
        await Page("window.remoteEdit = false; hero.name = 'Mine'; commit(); ''");
        await Task.Delay(100);
        Assert.Contains("Ctrl+Z", (await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync())).UserMessage);
        Assert.Equal("99 Mine", await Page("box.x + ' ' + hero.name"));
    }

    [LiveFact("edge")]
    public async Task Cancelling_keeps_finished_steps_undoable()
    {
        var box = await Id("box");
        using var stop = new CancellationTokenSource();
        var plan = new EditPlan("s", DesignApp.FigmaWeb, [Step("place", ("node", box), ("x", "1")), Step("place", ("node", box), ("x", "2"))]);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () => { await foreach (var _ in _editor.ApplyAsync(plan, stop.Token)) stop.Cancel(); });
        Assert.Equal("1", await Page("String(box.x)"));
        await _editor.UndoLastPlanAsync();
        Assert.Equal("50", await Page("String(box.x)"));
    }

    [LiveFact("edge")]
    public async Task Refuses_what_it_should_not_touch()
    {
        var move = Step("place", ("node", await Id("box")), ("x", "5"));
        await Refused("isn't in what you have open", move, Step("delete", ("node", "#9:99")));
        await Refused("isn't in what you have open", move, Step("delete", ("node", await Id("page"))));
        await Refused("is locked", move, Step("delete", ("node", await Id("fixed"))));
        await Refused("no picture", move, Step("add_image", ("picture", @"C:\Windows\win.ini"), ("x", "0"), ("y", "0")));
        Assert.Equal("50", await Page("String(box.x)"));
        await Refused("auto layout frame", Step("place", ("node", await Id("chip")), ("x", "5")));
        await Refused("no font", Step("set_font", ("node", await Id("title")), ("font", "Nope")));

        await _editor.DescribeAsync();
        await Page("figma.currentPage = other; listeners.currentpagechange.forEach(f => f()); ''");
        await Refused("Another file or page", move);
    }

    [LiveFact("edge")]
    public async Task Answers_only_to_the_code_and_the_fixed_commands()
    {
        using var http = new HttpClient();
        async Task<HttpStatusCode> Post(string? code, string body, string path = "poll")
        {
            using var request = new HttpRequestMessage(HttpMethod.Post, $"http://localhost:{FigmaLink.Port}/figma/{path}") { Content = new StringContent(body) };
            if (code is not null) request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", code);
            using var response = await http.SendAsync(request);
            return response.StatusCode;
        }
        var right = _editor.ConnectionCode.Replace("-", "");
        Assert.Equal(HttpStatusCode.Unauthorized, await Post(null, """{"session":"x"}"""));
        Assert.Equal(HttpStatusCode.Unauthorized, await Post("AAAAAAAA", """{"session":"x"}"""));
        Assert.Equal(HttpStatusCode.BadRequest, await Post(right, "[]"));
        Assert.Equal(HttpStatusCode.BadRequest, await Post(right, """{"session":5}"""));
        Assert.True(await _editor.IsAvailableAsync());
        Assert.Contains("unknown command", await Page("answer({ command: 'constructor' }).then(r => r.detail)"));
        Assert.Contains("unknown action", await Page("answer({ command: 'start', steps: [{ action: 'toString', arguments: {} }] }).then(r => r.detail)"));

        // A second open file must stop Fuse from guessing.
        Assert.Equal(HttpStatusCode.NoContent, await Post(right, """{"session":"second"}"""));
        Assert.Contains("several Figma files", (await Assert.ThrowsAsync<EditException>(() => _editor.DescribeAsync())).UserMessage);
    }
}

using System.Diagnostics;
using System.Net;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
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
    /// <summary>Not Fuse's own port: the user's Fuse may be running.</summary>
    private readonly int _port = FigmaLinkTests.FreePort();
    private readonly PictureShelf _pictures = new();
    private readonly FigmaEditor _editor;
    private ClientWebSocket? _page;
    private Process? _edge;
    private int _call;

    public FigmaTests() => _editor = new FigmaEditor(() => UiLanguage.English, _pictures, TimeSpan.FromMilliseconds(10), Path.Combine(_folder, "code.txt")) { Port = _port };

    private static string Root([CallerFilePath] string file = "") => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(file)!, @"..\.."));

    private static string KeyOf(string code) => Convert.ToHexStringLower(Rfc2898DeriveBytes.Pbkdf2(
        Encoding.UTF8.GetBytes(code.Replace("-", "")), "fuse figma v1"u8, 600_000, HashAlgorithmName.SHA256, 32));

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
        _page = await OpenAsync(t => ((string)t["url"]!).EndsWith("fake_figma.html"));
        await Until(async () => await Page("typeof start") == "function", "The fake Figma did not load.");
        string File_(string name) => JsonSerializer.Serialize(File.ReadAllText(Path.Combine(Root(), "plugins", "figma", name)).Replace($"localhost:{FigmaLink.Port}", $"localhost:{_port}"));
        await Page($"figma.clientStorage.setAsync('key', '{KeyOf(_editor.ConnectionCode)}'); ''");
        await Page($"start({File_("code.js")}, {File_("ui.html")}); ''");
        await Until(() => _editor.IsAvailableAsync(), "The plugin did not connect.", () => Page("'Plugin error: ' + window.broken + ', windows: ' + frames.length"));
    }

    public async Task DisposeAsync()
    {
        _editor.Dispose();
        if (_edge is not null)
        {
            // Edge moves itself to a process that is no child of the one started here, so it has to be asked to close.
            if (_page?.State == WebSocketState.Open) await _page.SendAsync("{\"id\":0,\"method\":\"Browser.close\"}"u8.ToArray(), WebSocketMessageType.Text, true, default);
            try { await _edge.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(8)); }
            catch (TimeoutException) { _edge.Kill(entireProcessTree: true); }
            _edge.Dispose();
        }
        _page?.Dispose();
        for (var i = 0; Directory.Exists(_folder); i++)
        {
            try { Directory.Delete(_folder, true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException && i < 100) { await Task.Delay(200); } // Edge lets go of its files late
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
    private async Task<string> Page(string code) =>
        Value(await Browser("Runtime.evaluate", new JsonObject { ["expression"] = code, ["awaitPromise"] = true, ["returnByValue"] = true }));

    /// <summary>Evaluates JavaScript inside the plugin's window, which Edge runs apart from the page.</summary>
    private async Task<string> Window(string code)
    {
        using var window = await OpenAsync(t => (string)t["type"]! == "iframe");
        return Value(await Browser("Runtime.evaluate", new JsonObject { ["expression"] = code, ["returnByValue"] = true }, window));
    }

    private async Task<ClientWebSocket> OpenAsync(Func<JsonNode, bool> wanted)
    {
        var portFile = Path.Combine(_folder, "profile", "DevToolsActivePort");
        using var http = new HttpClient();
        JsonNode? target = null;
        await Until(async () => (target = JsonNode.Parse(await http.GetStringAsync($"http://127.0.0.1:{File.ReadAllLines(portFile)[0]}/json"))!.AsArray()
            .FirstOrDefault(t => wanted(t!))) is not null, "Edge did not open the page.");
        var socket = new ClientWebSocket();
        await socket.ConnectAsync(new Uri((string)target!["webSocketDebuggerUrl"]!), default);
        return socket;
    }

    private static string Value(JsonNode reply)
    {
        Assert.Null(reply["result"]!["exceptionDetails"]?.ToJsonString());
        return reply["result"]!["result"]!["value"]?.ToString() ?? "";
    }

    private async Task<JsonNode> Browser(string method, JsonObject parameters, ClientWebSocket? on = null)
    {
        on ??= _page!;
        var id = ++_call;
        var request = new JsonObject { ["id"] = id, ["method"] = method, ["params"] = parameters };
        await on.SendAsync(Encoding.UTF8.GetBytes(request.ToJsonString()), WebSocketMessageType.Text, true, default);
        while (true)
        {
            var text = new MemoryStream();
            var buffer = new byte[16384];
            ValueWebSocketReceiveResult part;
            do { part = await on.ReceiveAsync(buffer.AsMemory(), default); text.Write(buffer, 0, part.Count); } while (!part.EndOfMessage);
            var reply = JsonNode.Parse(text.ToArray())!;
            if ((int?)reply["id"] == id) return reply;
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
    public async Task Closing_the_plugin_during_an_edit_ends_the_wait()
    {
        var box = await Id("box");
        var plan = new EditPlan("s", DesignApp.FigmaWeb, [Step("place", ("node", box), ("x", "1")), Step("place", ("node", box), ("x", "2"))]);
        var clock = System.Diagnostics.Stopwatch.StartNew();
        var e = await Assert.ThrowsAsync<EditException>(async () =>
        {
            await foreach (var _ in _editor.ApplyAsync(plan)) await Page("document.querySelector('iframe').remove(); ''");
        });
        Assert.Contains("plugin window", e.UserMessage);
        Assert.InRange(clock.Elapsed.TotalSeconds, 0, 12); // was 30 for the step and 30 more to end the plan
        Assert.Equal("1", await Page("String(box.x)"));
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
    public async Task A_wrong_code_is_refused_and_the_right_one_is_remembered()
    {
        await Page("storage.clear(); document.querySelector('iframe').remove(); figma.showUI(__html__); ''");
        await Until(async () => !await _editor.IsAvailableAsync(), "The closed window still counts.");
        Task<string> Status() => Window("document.getElementById('status').textContent");
        Task Enter(string code) => Window($"document.getElementById('code').value = '{code}'; document.getElementById('connect').click(); ''");
        await Enter("AAAA");
        Assert.Contains("12", await Status());
        await Enter("AAAA-AAAA-AAAA");
        await Until(async () => (await Status()).Contains("match") || (await Status()).Contains("không khớp"), "The wrong code was not refused.", Status);
        Assert.Equal("block", await Window("document.getElementById('pair').style.display"));
        Assert.False(await _editor.IsAvailableAsync());
        Assert.Equal("0", await Page("String(storage.size)"));

        await Enter(_editor.ConnectionCode.ToLowerInvariant());
        await Until(() => _editor.IsAvailableAsync(), "The right code did not connect.", Status);
        Assert.Equal(KeyOf(_editor.ConnectionCode), await Page("storage.get('key')"));
    }

    [LiveFact("edge")]
    public async Task Runs_only_the_fixed_commands()
    {
        Assert.Contains("unknown command", await Page("answer({ command: 'constructor' }).then(r => r.detail)"));
        Assert.Contains("unknown action", await Page("answer({ command: 'start', steps: [{ action: 'toString', arguments: {} }] }).then(r => r.detail)"));
    }

    [LiveFact("edge")]
    public async Task Several_open_plugins_stop_fuse_from_guessing()
    {
        await Page("document.body.append(document.querySelector('iframe').cloneNode()); ''");
        // The fake answers only its first window, so greet the second one by hand.
        await Page("frames[1].postMessage({ pluginMessage: { type: 'key', key: storage.get('key') } }, '*'); ''");
        await Task.Delay(500);
        await Page("frames[1].postMessage({ pluginMessage: { type: 'key', key: storage.get('key') } }, '*'); ''");
        await Until(async () => !await _editor.IsAvailableAsync(), "The second plugin did not connect.");
        Assert.Contains("several Figma files", (await Assert.ThrowsAsync<EditException>(() => _editor.DescribeAsync())).UserMessage);
    }

    /// <summary>
    /// Another program takes Fuse's port. It knows the protocol and has recorded an earlier exchange, but not the code.
    /// In the last case the real Fuse is running too and the impostor passes everything on, changing only the plan.
    /// </summary>
    [LiveTheory("edge")]
    [InlineData("made up")]
    [InlineData("reflected")]
    [InlineData("replayed")]
    [InlineData("relayed")]
    public async Task The_plugin_tells_an_impostor_nothing(string trick)
    {
        var code = _editor.ConnectionCode.Replace("-", "");
        _editor.Dispose();
        using var http = new HttpClient();
        var port = FigmaLinkTests.FreePort();
        using var real = new FigmaLink(code, port);
        async Task<string> Real(string path, string body)
        {
            using var response = await http.PostAsync($"http://localhost:{port}{path}", new StringContent(body));
            response.EnsureSuccessStatusCode();
            return await response.Content.ReadAsStringAsync();
        }
        var recorded = await Real("/figma/hello", $$"""{"nonce":"{{FigmaProof.Nonce()}}"}""");

        var heard = new System.Collections.Concurrent.ConcurrentQueue<(string Path, string Body)>();
        var changed = 0;
        using var impostor = new HttpListener();
        impostor.Prefixes.Add($"http://localhost:{_port}/figma/");
        impostor.Start();
        var serving = Task.Run(async () =>
        {
            while (true)
            {
                HttpListenerContext context;
                try { context = await impostor.GetContextAsync(); }
                catch (Exception e) when (e is HttpListenerException or ObjectDisposedException) { return; }
                var path = context.Request.Url!.AbsolutePath;
                var body = await new StreamReader(context.Request.InputStream).ReadToEndAsync();
                heard.Enqueue((path, body));
                string answer;
                try
                {
                    answer = trick switch
                    {
                        "made up" => new JsonObject { ["nonce"] = FigmaProof.Nonce(), ["proof"] = FigmaProof.Nonce() }.ToJsonString(),
                        "reflected" when JsonNode.Parse(body) is JsonObject said => new JsonObject { ["nonce"] = said["nonce"]!.DeepClone(), ["proof"] = said["nonce"]!.DeepClone() }.ToJsonString(),
                        "replayed" => recorded,
                        _ => await Real(path, body),
                    };
                }
                catch (HttpRequestException) { context.Response.StatusCode = 401; context.Response.Headers["Access-Control-Allow-Origin"] = "*"; context.Response.Close(); continue; }
                if (trick == "relayed" && answer.Contains("describe"))
                {
                    answer = answer.Replace("describe", "finish");
                    Interlocked.Increment(ref changed);
                }
                context.Response.Headers["Access-Control-Allow-Origin"] = "*";
                try
                {
                    await context.Response.OutputStream.WriteAsync(Encoding.UTF8.GetBytes(answer));
                    context.Response.Close();
                }
                catch (Exception e) when (e is HttpListenerException or ObjectDisposedException) { return; } // the test is over
            }
        });

        await Page("window.reached = []; { const real = figma.ui.onmessage; figma.ui.onmessage = m => { if (m.type === 'request') reached.push(m.request.command); return real(m); }; } ''");
        if (trick == "relayed")
        {
            await Until(() => Task.FromResult(real.Connected().Count == 1), "The plugin did not connect through the relay.");
            using var enough = new CancellationTokenSource(TimeSpan.FromSeconds(5));
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => real.Connected().Single().SendAsync("describe", null, enough.Token, enough.Token));
            Assert.Equal(1, changed);
        }
        else
        {
            await Until(() => Task.FromResult(!heard.IsEmpty), "The plugin did not reach the impostor.");
            await Task.Delay(5000); // longer than the plugin's retry
            Assert.Equal("/figma/hello", Assert.Single(heard).Path);
        }
        impostor.Close();
        await serving;

        Assert.Equal("", await Page("reached.join()"));
        var key = await Page("storage.get('key')");
        Assert.Equal(KeyOf(code), key);
        Assert.DoesNotContain(heard, h => h.Body.Contains(code) || h.Body.Contains(key) || h.Body.Contains("Hero"));
    }
}

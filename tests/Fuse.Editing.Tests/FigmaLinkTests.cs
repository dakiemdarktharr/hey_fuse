using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json.Nodes;
using Fuse.Editing.Figma;

namespace Fuse.Editing.Tests;

/// <summary>Attacks on the Fuse side, by something that speaks the protocol but is not the user's plugin.</summary>
public sealed class FigmaLinkTests : IDisposable
{
    private const string Code = "ABCDEFGH2345";
    private static readonly FigmaProof Right = FigmaProof.FromCode(Code);
    private static readonly FigmaProof Wrong = FigmaProof.FromCode("ABCDEFGH2346");
    private readonly int _port = FreePort();
    private readonly FigmaLink _link;
    private readonly HttpClient _http = new();

    public FigmaLinkTests() => _link = new FigmaLink(Code, _port);

    public void Dispose()
    {
        _link.Dispose();
        _http.Dispose();
    }

    internal static int FreePort()
    {
        using var probe = new TcpListener(IPAddress.Loopback, 0);
        probe.Start();
        return ((IPEndPoint)probe.LocalEndpoint).Port;
    }

    private async Task<(HttpStatusCode Status, string Body)> Post(string path, string body)
    {
        using var response = await _http.PostAsync($"http://localhost:{_port}/figma/{path}", new StringContent(body));
        return (response.StatusCode, await response.Content.ReadAsStringAsync());
    }

    private async Task<(string Nonce, string Proof)> Hello(string mine)
    {
        var (status, body) = await Post("hello", $$"""{"nonce":"{{mine}}"}""");
        Assert.Equal(HttpStatusCode.OK, status);
        var answer = JsonNode.Parse(body)!;
        return ((string)answer["nonce"]!, (string)answer["proof"]!);
    }

    private async Task<HttpStatusCode> Prove(string fuseNonce, string proof, string window = "w", bool takes = false) =>
        (await Post("prove", new JsonObject { ["nonce"] = fuseNonce, ["window"] = window, ["proof"] = proof, ["takes"] = takes }.ToJsonString())).Status;

    private static string Message(byte[] key, string kind, long number, string body) =>
        $"w {number} {FigmaProof.Seal(key, kind, number, Encoding.UTF8.GetBytes(body))}\n{body}";

    private async Task<(byte[] Mine, byte[] Theirs)> Connect(bool takes = false)
    {
        var mine = FigmaProof.Nonce();
        var (theirs, proof) = await Hello(mine);
        Assert.Equal(Right.OfFuse(mine, theirs), proof);
        Assert.Equal(HttpStatusCode.OK, await Prove(theirs, Right.OfPlugin(mine, theirs, "w"), takes: takes));
        return (Right.PluginKey(mine, theirs), Right.FuseKey(mine, theirs));
    }

    [Fact]
    public async Task The_right_code_connects_and_jobs_are_sealed()
    {
        var keys = await Connect();
        var asked = Assert.Single(_link.Connected()).SendAsync("describe", null, default, default);
        var (status, body) = await Post("poll", Message(keys.Mine, "poll", 1, "{}"));
        Assert.Equal(HttpStatusCode.OK, status);
        Assert.Equal(body[..64], FigmaProof.Seal(keys.Theirs, "answer", 1, Encoding.UTF8.GetBytes(body[65..])));
        var job = JsonNode.Parse(body[65..])!;
        Assert.Equal("describe", (string)job["request"]!["command"]!);
        Assert.Equal(HttpStatusCode.OK, (await Post("reply", Message(keys.Mine, "reply", 2, "{\"id\":" + job["id"] + ",\"reply\":{\"ok\":true}}"))).Status);
        Assert.True((bool)(await asked)["ok"]!);
    }

    [Fact]
    public async Task An_impostor_plugin_gets_nowhere()
    {
        var mine = FigmaProof.Nonce();
        var (theirs, proof) = await Hello(mine);
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(theirs, Wrong.OfPlugin(mine, theirs, "w")));
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(theirs, Right.OfPlugin(mine, theirs, "w"))); // one try per greeting

        (theirs, proof) = await Hello(mine);
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(theirs, proof)); // Fuse's own proof sent back
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("poll", Message(new byte[32], "poll", 1, "{}"))).Status);
        Assert.Empty(_link.Connected());
    }

    [Fact]
    public async Task A_recorded_proof_works_only_once_and_only_for_its_window()
    {
        var mine = FigmaProof.Nonce();
        var (theirs, _) = await Hello(mine);
        var recorded = Right.OfPlugin(mine, theirs, "w");
        Assert.Equal(HttpStatusCode.OK, await Prove(theirs, recorded));
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(theirs, recorded));
        var (next, _) = await Hello(mine);
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(next, recorded));
        (next, _) = await Hello(mine);
        Assert.Equal(HttpStatusCode.Unauthorized, await Prove(next, Right.OfPlugin(mine, next, "w"), "other"));
    }

    [Fact]
    public async Task Recorded_changed_and_reflected_messages_are_refused()
    {
        var keys = await Connect();
        var reply = Message(keys.Mine, "reply", 5, """{"id":1,"reply":{}}""");
        Assert.Equal(HttpStatusCode.OK, (await Post("reply", reply)).Status);
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", reply)).Status);
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", Message(keys.Mine, "reply", 4, "{}"))).Status); // older
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", Message(keys.Mine, "poll", 6, "{}"))).Status); // meant for something else
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", Message(keys.Mine, "reply", 6, "{}") + " ")).Status);
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", Message(keys.Theirs, "reply", 6, "{}"))).Status); // Fuse's own key

        // After a new connection, messages from the old one are worthless.
        var old = Message(keys.Mine, "reply", 7, """{"id":1,"reply":{}}""");
        await Connect();
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("reply", old)).Status);
    }

    [Fact]
    public async Task Nonsense_is_refused()
    {
        foreach (var body in (string[])["", "[]", "{", """{"nonce":5}""", """{"nonce":"abc"}""", $$"""{"nonce":"{{new string('Z', 64)}}"}"""])
            Assert.Equal(HttpStatusCode.BadRequest, (await Post("hello", body)).Status);
        foreach (var body in (string[])["", "{}", "w 1\n{}", "w -1 x\n{}", new string('a', 500) + "\n{}"])
            Assert.Equal(HttpStatusCode.BadRequest, (await Post("poll", body)).Status);
        Assert.Equal(HttpStatusCode.Unauthorized, (await Post("poll", "w 1 x\n{}")).Status);
        Assert.Equal(HttpStatusCode.NotFound, (await Post("other", "{}")).Status);
        Assert.Equal(HttpStatusCode.RequestEntityTooLarge, (await Post("hello", new string('a', 3 * 1024 * 1024))).Status);
    }

    private async Task<JsonNode> Talk(byte[] key, string kind, long number, string body)
    {
        var (status, answer) = await Post(kind, Message(key, kind, number, body));
        Assert.Equal(HttpStatusCode.OK, status);
        return JsonNode.Parse(answer[65..])!;
    }

    [Fact]
    public async Task A_request_fuse_took_back_never_runs()
    {
        var keys = await Connect(takes: true);
        var bridge = _link.Connected().Single();
        using var esc = new CancellationTokenSource();
        var first = bridge.SendAsync("step", null, esc.Token, default);
        var id = (int)(await Talk(keys.Mine, "poll", 1, "{}"))["id"]!;
        esc.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => first).WaitAsync(TimeSpan.FromSeconds(1));
        Assert.False((bool)(await Talk(keys.Mine, "take", 2, $"{{\"id\":{id}}}"))["go"]!);

        // One taken back before the plugin even fetched it is skipped, and the next one still arrives.
        using var again = new CancellationTokenSource();
        var second = bridge.SendAsync("step", null, again.Token, default);
        again.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => second);
        var third = bridge.SendAsync("finish", null, default, default);
        var job = await Talk(keys.Mine, "poll", 3, "{}");
        Assert.Equal("finish", (string)job["request"]!["command"]!);
        Assert.True((bool)(await Talk(keys.Mine, "take", 4, $"{{\"id\":{job["id"]}}}"))["go"]!);
        Assert.False((bool)(await Talk(keys.Mine, "take", 5, $"{{\"id\":{job["id"]}}}"))["go"]!); // runs once
        await Talk(keys.Mine, "reply", 6, $"{{\"id\":{job["id"]},\"reply\":{{\"ok\":true}}}}");
        Assert.True((bool)(await third)["ok"]!);
    }

    [Fact]
    public async Task Esc_leaves_a_started_request_until_fuse_gives_up()
    {
        var keys = await Connect(takes: true);
        using var esc = new CancellationTokenSource();
        using var giveUp = new CancellationTokenSource();
        var step = _link.Connected().Single().SendAsync("step", null, esc.Token, giveUp.Token);
        var id = (int)(await Talk(keys.Mine, "poll", 1, "{}"))["id"]!;
        Assert.True((bool)(await Talk(keys.Mine, "take", 2, $"{{\"id\":{id}}}"))["go"]!);
        esc.Cancel();
        await Task.Delay(300);
        Assert.False(step.IsCompleted);
        giveUp.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => step).WaitAsync(TimeSpan.FromSeconds(1));
    }

    [Fact]
    public async Task A_plugin_that_vanished_is_noticed_soon()
    {
        var keys = await Connect(takes: true);
        var step = _link.Connected().Single().SendAsync("step", null, default, default);
        await Talk(keys.Mine, "poll", 1, "{}"); // fetched, then the window closed
        Assert.Contains("closed", (await Assert.ThrowsAsync<IOException>(() => step).WaitAsync(TimeSpan.FromSeconds(10))).Message);
    }

    [Fact]
    public async Task A_window_that_comes_back_is_the_one_whose_plan_can_be_undone()
    {
        await Connect(takes: true);
        var bridge = _link.Connected().Single();
        for (var i = 0; i < 200 && _link.Connected().Count > 0; i++) await Task.Delay(50);
        Assert.Empty(_link.Connected());
        var keys = await Connect(takes: true);
        Assert.Single(_link.Connected());
        var undo = bridge.SendAsync("undo", null, default, default);
        var job = await Talk(keys.Mine, "poll", 1, "{}");
        Assert.Equal("undo", (string)job["request"]!["command"]!);
        Assert.True((bool)(await Talk(keys.Mine, "take", 2, $"{{\"id\":{job["id"]}}}"))["go"]!);
        await Talk(keys.Mine, "reply", 3, $"{{\"id\":{job["id"]},\"reply\":{{\"ok\":true}}}}");
        Assert.True((bool)(await undo)["ok"]!);
    }

    [Fact]
    public async Task A_flood_of_greetings_does_not_keep_the_plugin_out()
    {
        foreach (var some in Enumerable.Range(0, 1500).Chunk(50)) await Task.WhenAll(some.Select(_ => Hello(FigmaProof.Nonce())));
        await Connect();
        Assert.Single(_link.Connected());
    }

    [Fact]
    public async Task Repeated_keys_get_an_answer()
    {
        var nonce = FigmaProof.Nonce();
        var (status, _) = await Post("hello", $$"""{"nonce":"{{nonce}}","nonce":"{{nonce}}"}""").WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(HttpStatusCode.BadRequest, status);
        var keys = await Connect();
        Assert.Equal(HttpStatusCode.BadRequest, (await Post("reply", Message(keys.Mine, "reply", 1, """{"id":1,"reply":{"a":1,"a":2}}""")).WaitAsync(TimeSpan.FromSeconds(5))).Status);
    }
}

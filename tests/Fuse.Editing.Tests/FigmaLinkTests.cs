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

    private async Task<HttpStatusCode> Prove(string fuseNonce, string proof, string window = "w") =>
        (await Post("prove", new JsonObject { ["nonce"] = fuseNonce, ["window"] = window, ["proof"] = proof }.ToJsonString())).Status;

    private static string Message(byte[] key, string kind, long number, string body) =>
        $"w {number} {FigmaProof.Seal(key, kind, number, Encoding.UTF8.GetBytes(body))}\n{body}";

    private async Task<(byte[] Mine, byte[] Theirs)> Connect()
    {
        var mine = FigmaProof.Nonce();
        var (theirs, proof) = await Hello(mine);
        Assert.Equal(Right.OfFuse(mine, theirs), proof);
        Assert.Equal(HttpStatusCode.OK, await Prove(theirs, Right.OfPlugin(mine, theirs, "w")));
        return (Right.PluginKey(mine, theirs), Right.FuseKey(mine, theirs));
    }

    [Fact]
    public async Task The_right_code_connects_and_jobs_are_sealed()
    {
        var keys = await Connect();
        var asked = Assert.Single(_link.Connected()).SendAsync("describe", null, default);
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
}

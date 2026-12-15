using System.Diagnostics;
using System.Net;
using System.Text.Json.Nodes;
using Fuse.Contracts;
using Fuse.Editing.Blender;
using Fuse.Editing.Figma;
using Fuse.Editing.PowerPoint;

namespace Fuse.Editing.Tests;

/// <summary>The cheap state checks the diagnostics panel reads. None of them opens or starts a real app.</summary>
public sealed class StatusTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-status-").FullName;

    public void Dispose() => Directory.Delete(_folder, true);

    private static string Self
    {
        get
        {
            using var me = Process.GetCurrentProcess();
            return me.ProcessName;
        }
    }

    [Fact]
    public void PowerPoint_is_running_only_when_its_process_is()
    {
        Assert.True(PowerPointEditor.Runs(Self));
        Assert.False(PowerPointEditor.Runs("no-such-app-" + Guid.NewGuid().ToString("N")));
        Assert.Equal("POWERPNT", PowerPointSession.ProcessName);
    }

    private void BridgeFile(string name, int pid) =>
        File.WriteAllText(Path.Combine(_folder, name), new JsonObject { ["port"] = 1, ["token"] = "t", ["pid"] = pid }.ToJsonString());

    [Fact]
    public void Blender_counts_bridges_of_live_processes_only()
    {
        var editor = new BlenderEditor(() => UiLanguage.English, TimeSpan.Zero, _folder) { ProcessName = Self };
        Assert.Equal(0, editor.Connections);
        Assert.False(editor.IsConnected);

        // Left behind by a Blender that crashed.
        BridgeFile("gone.json", int.MaxValue);
        Assert.Equal(0, editor.Connections);

        BridgeFile("live.json", Environment.ProcessId);
        Assert.Equal(1, editor.Connections);
        Assert.True(editor.IsConnected);

        File.WriteAllText(Path.Combine(_folder, "half.json"), "{\"po");
        Assert.Equal(1, editor.Connections);
    }

    [Fact]
    public void Blender_without_its_folder_is_not_connected()
    {
        var editor = new BlenderEditor(() => UiLanguage.English, TimeSpan.Zero, Path.Combine(_folder, "missing"));
        Assert.False(editor.IsConnected);
    }

    [Fact]
    public async Task Figma_counts_plugins_that_proved_the_code()
    {
        const string code = "ABCDEFGH2345";
        var codeFile = Path.Combine(_folder, "code.txt");
        File.WriteAllText(codeFile, code);
        var port = FigmaLinkTests.FreePort();
        using var editor = new FigmaEditor(() => UiLanguage.English, new PictureShelf(), TimeSpan.Zero, codeFile) { Port = port };
        Assert.Equal(0, editor.Connections);

        editor.Start();
        Assert.Equal(0, editor.Connections);
        Assert.False(editor.IsConnected);

        using var http = new HttpClient();
        async Task<JsonNode> Post(string path, JsonObject body)
        {
            using var response = await http.PostAsync($"http://localhost:{port}/figma/{path}", new StringContent(body.ToJsonString()));
            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            var text = await response.Content.ReadAsStringAsync();
            return text.Length == 0 ? new JsonObject() : JsonNode.Parse(text)!;
        }
        var proof = FigmaProof.FromCode(code);
        var mine = FigmaProof.Nonce();
        var hello = await Post("hello", new() { ["nonce"] = mine });
        var theirs = (string)hello["nonce"]!;
        await Post("prove", new() { ["nonce"] = theirs, ["window"] = "w", ["proof"] = proof.OfPlugin(mine, theirs, "w") });

        Assert.Equal(1, editor.Connections);
        Assert.True(editor.IsConnected);
    }
}

using System.Diagnostics;
using System.IO;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

/// <summary>Runs against FakeCodex, a real child process that prints what Codex prints.</summary>
public sealed class CodexImageGeneratorTests : IDisposable
{
    private readonly string _home = Directory.CreateTempSubdirectory("fuse-codex-").FullName;
    public CodexImageGeneratorTests() => SignIn("Logged in using ChatGPT");
    public void Dispose() => Directory.Delete(_home, recursive: true);

    private void SignIn(string status) => File.WriteAllText(Path.Combine(_home, "login.txt"), status);
    private CodexImageGenerator Generator(TimeSpan? timeout = null) => new(() => UiLanguage.English, new CodexOptions
    {
        CodexPath = Path.Combine(AppContext.BaseDirectory, "FakeCodex.exe"), CodexHome = _home, Timeout = timeout ?? TimeSpan.FromSeconds(30),
    });
    private static ImageRequest Request(string scenario, bool portrait = false, byte[]? mask = null, params byte[][] references) =>
        new($"Một con mèo. scenario:{scenario}", ImageTier.Draft, references, mask, portrait);
    private JsonElement Seen() => JsonDocument.Parse(File.ReadAllText(Path.Combine(_home, "seen.json"))).RootElement;
    private async Task<string> FailsAsync(ImageRequest request) =>
        (await Assert.ThrowsAsync<BrainException>(() => Generator().GenerateAsync(request))).UserMessage;

    [Fact]
    public async Task The_picture_is_returned_without_a_price_and_no_files_are_left()
    {
        var other = Directory.CreateDirectory(Path.Combine(_home, "generated_images", "the-users-own"));
        var image = await Generator().GenerateAsync(Request("picture"));
        Assert.Equal([1, 2, 3], image.Png);
        Assert.Null(image.CostUsd);
        Assert.Equal([other.FullName], Directory.GetDirectories(Path.Combine(_home, "generated_images")));
        Assert.False(Directory.Exists(Argument("-C")));
        Assert.Contains("Một con mèo", Seen().GetProperty("request").GetString());
    }

    private string Argument(string name)
    {
        var args = Seen().GetProperty("args").EnumerateArray().Select(a => a.GetString()!).ToList();
        return args[args.IndexOf(name) + 1];
    }

    [Fact]
    public async Task Codex_gets_no_shell_no_user_settings_and_no_api_key()
    {
        Environment.SetEnvironmentVariable("OPENAI_API_KEY", "test-key");
        Environment.SetEnvironmentVariable("CODEX_API_KEY", "test-key");
        Environment.SetEnvironmentVariable("NODE_OPTIONS", "--no-warnings");
        try { await Generator().GenerateAsync(Request("picture")); }
        finally
        {
            Environment.SetEnvironmentVariable("OPENAI_API_KEY", null);
            Environment.SetEnvironmentVariable("CODEX_API_KEY", null);
            Environment.SetEnvironmentVariable("NODE_OPTIONS", null);
        }
        var args = Seen().GetProperty("args").EnumerateArray().Select(a => a.GetString()).ToList();
        Assert.Empty(Seen().GetProperty("leaked").EnumerateArray());
        Assert.Contains("--ignore-user-config", args);
        Assert.Contains("shell_tool", args);
        Assert.Equal("read-only", Argument("-s"));
        Assert.Equal("gpt-6-astra", Argument("-m"));
    }

    [Fact]
    public async Task References_are_attached_and_named_in_order()
    {
        await Generator().GenerateAsync(Request("picture", portrait: true, references: [[0xFF, 0xD8, 9], [0x89, 0x50, 9, 9]]));
        var files = Seen().GetProperty("references").EnumerateArray().Select(r => (r.GetProperty("name").GetString()!, r.GetProperty("size").GetInt32())).ToList();
        Assert.Equal([("reference1.jpeg", 3), ("reference2.png", 4)], files.Select(f => (Path.GetFileName(f.Item1), f.Item2)));
        var request = Seen().GetProperty("request").GetString()!;
        Assert.True(request.IndexOf("reference1.jpeg") < request.IndexOf("reference2.png"));
        Assert.Contains("portrait", request);
        Assert.EndsWith("reference1.jpeg", Argument("-i"));
    }

    [Theory]
    [InlineData("limit", "no Codex usage left")]
    [InlineData("expired", "isn't signed in")]
    [InlineData("offline", "Check your connection")]
    [InlineData("old", "Update the Codex app")]
    [InlineData("declined", "It answered: The request is not allowed.")]
    [InlineData("garbage", "can't read")]
    public async Task Failures_say_what_to_do(string scenario, string expected) => Assert.Contains(expected, await FailsAsync(Request(scenario)));

    [Fact]
    public async Task Nothing_is_asked_when_signed_out_or_billed_by_key()
    {
        SignIn("Logged in using an API key - sk-***");
        Assert.Contains("would cost money", await FailsAsync(Request("picture")));
        File.Delete(Path.Combine(_home, "login.txt"));
        Assert.Contains("isn't signed in", await FailsAsync(Request("picture")));
        Assert.Contains("only part", await FailsAsync(Request("picture", mask: [1])));
        Assert.False(File.Exists(Path.Combine(_home, "seen.json")));
    }

    [Fact]
    public async Task A_missing_program_is_reported()
    {
        var missing = new CodexImageGenerator(() => UiLanguage.English, new CodexOptions { CodexPath = Path.Combine(_home, "codex.exe") });
        Assert.False(missing.IsConfigured);
        Assert.Contains("isn't installed", (await Assert.ThrowsAsync<BrainException>(() => missing.GenerateAsync(Request("picture")))).UserMessage);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task Cancelling_or_waiting_too_long_ends_codex_and_its_children(bool cancelled)
    {
        using var cancel = new CancellationTokenSource();
        var picture = Generator(cancelled ? null : TimeSpan.FromSeconds(5)).GenerateAsync(Request("hang"), cancel.Token);
        var pids = Path.Combine(_home, "pids.txt");
        for (var i = 0; i < 200 && !File.Exists(pids); i++) await Task.Delay(50);
        var running = File.ReadAllText(pids).Split(' ').Select(id => Process.GetProcessById(int.Parse(id))).ToList();
        if (cancelled)
        {
            cancel.Cancel();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => picture);
        }
        else Assert.Contains("took too long", (await Assert.ThrowsAsync<BrainException>(() => picture)).UserMessage);
        Assert.All(running, p => Assert.True(p.WaitForExit(3000)));
        Assert.False(Directory.Exists(Argument("-C")));
    }
}

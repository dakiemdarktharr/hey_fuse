using System.IO;
using System.Net;
using System.Net.Http;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.App.Tests;

public sealed class UsageTests : IDisposable
{
    private readonly string _folder = Path.Combine(Path.GetTempPath(), $"fuse-usage-{Guid.NewGuid():N}");
    private readonly Recorder _http = new();
    private bool _on = true;
    private static readonly Dictionary<string, object> Common = new() { ["app_version"] = "0.5.1" };

    private Usage Make(string? key = "phc_test") => new(_folder, () => _on, key, Common, _ => { }, _http, timer: false);

    /// <summary>Its events would be counted with those of the release of that name.</summary>
    [Fact]
    public void A_build_that_is_no_release_does_not_call_itself_the_published_one() => Assert.Equal("0.0.0", App.Version);

    [Fact]
    public void Only_plain_values_pass()
    {
        var kept = Usage.Clean(new Dictionary<string, object?>
        {
            ["kind"] = RequestKind.RegionSuggestions, ["ms"] = 1234L, ["ok"] = true, ["ratio"] = 0.12345, ["id"] = "rebuild",
            ["text"] = "Make the title bigger", ["path"] = @"C:\Users\me\deck.pptx", ["title"] = "Deck - PowerPoint", ["Bad Key"] = 1, ["nan"] = double.NaN,
        }).ToDictionary();
        Assert.Equal(new Dictionary<string, object>
        {
            ["kind"] = "region_suggestions", ["ms"] = 1234L, ["ok"] = true, ["ratio"] = 0.12, ["id"] = "rebuild",
        }, kept);
    }

    [Fact]
    public async Task Events_go_to_PostHog_in_a_batch_with_an_anonymous_id_and_no_person_profile()
    {
        using var usage = Make();
        usage.Track("summoned");
        usage.Track("request", new Dictionary<string, object?> { ["kind"] = RequestKind.EditPlan, ["question"] = "fix my logo please" });
        await usage.SendAsync();

        var sent = Assert.Single(_http.Bodies);
        Assert.Equal(Usage.BatchAddress, _http.Addresses[0]);
        using var json = JsonDocument.Parse(sent);
        Assert.Equal("phc_test", json.RootElement.GetProperty("api_key").GetString());
        var batch = json.RootElement.GetProperty("batch").EnumerateArray().ToList();
        Assert.Equal(["summoned", "request"], batch.Select(e => e.GetProperty("event").GetString()));
        var properties = batch[1].GetProperty("properties");
        Assert.Equal("edit_plan", properties.GetProperty("kind").GetString());
        Assert.False(properties.TryGetProperty("question", out _));
        Assert.False(properties.GetProperty("$process_person_profile").GetBoolean());
        Assert.Equal(usage.InstallId, properties.GetProperty("distinct_id").GetString());
        Assert.DoesNotContain("fix my logo", sent);
    }

    [Fact]
    public async Task Nothing_is_kept_or_sent_while_sharing_is_off_or_without_a_key()
    {
        _on = false;
        using (var usage = Make())
        {
            usage.Track("summoned");
            await usage.SendAsync();
        }
        _on = true;
        using (var keyless = Make(key: ""))
        {
            keyless.Track("summoned");
            await keyless.SendAsync();
        }
        Assert.Empty(_http.Bodies);
        Assert.False(File.Exists(Path.Combine(_folder, "usage-pending.json")));
    }

    [Fact]
    public async Task Offline_events_wait_on_disk_for_the_next_start()
    {
        _http.Status = HttpStatusCode.ServiceUnavailable;
        using (var usage = Make())
        {
            usage.Track("summoned");
            await usage.SendAsync();
        }
        Assert.True(File.Exists(Path.Combine(_folder, "usage-pending.json")));

        _http.Status = HttpStatusCode.OK;
        _http.Bodies.Clear();
        using var next = Make();
        await next.SendAsync();
        var batch = JsonDocument.Parse(Assert.Single(_http.Bodies)).RootElement.GetProperty("batch").EnumerateArray().Select(e => e.GetProperty("event").GetString());
        Assert.Equal(["summoned", "app_exit"], batch);
        Assert.False(File.Exists(Path.Combine(_folder, "usage-pending.json")));
    }

    [Fact]
    public void The_install_id_is_random_and_kept()
    {
        using var usage = Make();
        var id = usage.InstallId;
        Assert.Matches("^[0-9a-f]{32}$", id);
        using var again = Make();
        Assert.Equal(id, again.InstallId);
    }

    [Fact]
    public void Quitting_while_a_batch_hangs_is_quick_and_keeps_the_batch()
    {
        _http.Hangs = true;
        var clock = System.Diagnostics.Stopwatch.StartNew();
        using (var usage = new Usage(_folder, () => _on, "phc_test", Common, _ => { }, _http, timer: false) { QuitWait = TimeSpan.FromMilliseconds(100) })
            usage.Track("summoned");
        Assert.True(clock.Elapsed < TimeSpan.FromSeconds(2));
        Assert.Contains("summoned", File.ReadAllText(Path.Combine(_folder, "usage-pending.json")));
    }

    public void Dispose()
    {
        if (Directory.Exists(_folder)) Directory.Delete(_folder, recursive: true);
    }

    private sealed class Recorder : HttpMessageHandler
    {
        public HttpStatusCode Status = HttpStatusCode.OK;
        public bool Hangs;
        public readonly List<string> Bodies = [];
        public readonly List<Uri> Addresses = [];

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            Addresses.Add(request.RequestUri!);
            if (Hangs) await Task.Delay(Timeout.Infinite, ct);
            var body = await request.Content!.ReadAsStringAsync(ct);
            if (Status == HttpStatusCode.OK) Bodies.Add(body);
            return new HttpResponseMessage(Status);
        }
    }
}

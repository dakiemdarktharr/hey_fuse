using System.IO;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Fuse.App;

/// <summary>
/// Anonymous usage events for improving the Beta, sent to PostHog while the user keeps "share usage" on. An event is a name and a few
/// numbers, yes/no values and short identifiers such as "review" or "cancelled"; any other value is dropped before it is queued, so
/// pictures, screen text, questions, file and window names can never leave the PC through here.
/// </summary>
internal sealed partial class Usage : IDisposable
{
    /// <summary>PostHog's public project key (write-only, meant to ship inside apps; US region).</summary>
    public const string ProjectKey = "phc_tuhn6PrQdMRGJXPviXcN4VeNuYQzJfyXiarwERDvNFmo";
    public const string KeyVariable = "FUSE_POSTHOG_KEY";
    public static readonly Uri BatchAddress = new("https://us.i.posthog.com/batch/");
    public const int MaxQueued = 500, SendAt = 20;
    public static readonly TimeSpan SendEvery = TimeSpan.FromSeconds(60);

    private readonly string _folder;
    private readonly Func<bool> _enabled;
    private readonly string? _key;
    private readonly HttpClient _http;
    private readonly Action<string> _log;
    private readonly Func<DateTimeOffset> _now;
    private readonly IReadOnlyDictionary<string, object> _common;
    private readonly Lock _lock = new();
    private readonly List<Dictionary<string, object>> _queue = [];
    private readonly Timer? _timer;
    private readonly SemaphoreSlim _sending = new(1, 1);
    private readonly DateTimeOffset _started;

    public Usage(string folder, Func<bool> enabled, string? key, IReadOnlyDictionary<string, object> common, Action<string> log,
        HttpMessageHandler? handler = null, Func<DateTimeOffset>? now = null, bool timer = true)
    {
        (_folder, _enabled, _log) = (folder, enabled, log);
        _key = string.IsNullOrWhiteSpace(key) ? null : key.Trim();
        _now = now ?? (() => DateTimeOffset.UtcNow);
        _started = _now();
        _http = handler is null ? new HttpClient { Timeout = TimeSpan.FromSeconds(15) } : new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(15) };
        var shared = new Dictionary<string, object>(Clean(common)) { ["session"] = Guid.NewGuid().ToString("N"), ["$process_person_profile"] = false };
        _common = shared;
        if (_key is null) _log("Usage stats: no PostHog key in this build, so nothing is sent.");
        else
        {
            LoadPending();
            if (timer) _timer = new Timer(_ => _ = SendAsync(), null, SendEvery, SendEvery);
        }
    }

    public static string DefaultFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse");

    /// <summary>The key built in, or the one in <see cref="KeyVariable"/> for trying a project before it ships.</summary>
    public static string? KeyFromBuild() => Environment.GetEnvironmentVariable(KeyVariable) is { Length: > 0 } chosen ? chosen : ProjectKey;

    /// <summary>A random id for this PC, made once; it names no person and joins nothing else.</summary>
    public string InstallId
    {
        get
        {
            var path = Path.Combine(_folder, "usage-id.txt");
            try
            {
                if (File.Exists(path) && File.ReadAllText(path).Trim() is { Length: 32 } kept && kept.All(char.IsAsciiHexDigit)) return kept;
                Directory.CreateDirectory(_folder);
                var made = Guid.NewGuid().ToString("N");
                File.WriteAllText(path, made);
                return made;
            }
            catch (Exception x) when (x is IOException or UnauthorizedAccessException)
            {
                _log($"Usage stats: could not keep the install id: {x.Message}");
                return "unknown";
            }
        }
    }

    private string? _id;
    private List<Dictionary<string, object>> _inFlight = [];

    /// <summary>Queues one event; ignored while sharing is off or the build has no key. Values that aren't plain are dropped.</summary>
    public void Track(string name, IReadOnlyDictionary<string, object?>? properties = null)
    {
        if (_key is null || !_enabled() || !Identifier().IsMatch(name)) return;
        var e = new Dictionary<string, object>(_common);
        foreach (var (k, v) in Clean((IEnumerable<KeyValuePair<string, object?>>)(properties ?? new Dictionary<string, object?>()))) e[k] = v;
        e["distinct_id"] = _id ??= InstallId;
        e["minutes_in"] = Math.Round((_now() - _started).TotalMinutes, 1);
        // The id lets PostHog drop the second copy of an event that was sent and also kept.
        var item = new Dictionary<string, object> { ["uuid"] = Guid.NewGuid().ToString(), ["event"] = name, ["properties"] = e, ["timestamp"] = _now().ToString("O") };
        bool full;
        lock (_lock)
        {
            if (_queue.Count >= MaxQueued) _queue.RemoveAt(0);
            _queue.Add(item);
            full = _queue.Count >= SendAt;
        }
        if (full) _ = SendAsync();
    }

    /// <summary>Only numbers, yes/no and short lowercase identifiers pass; keys must be identifiers too.</summary>
    internal static IEnumerable<KeyValuePair<string, object>> Clean(IEnumerable<KeyValuePair<string, object?>> properties)
    {
        foreach (var (key, value) in properties)
        {
            if (!Identifier().IsMatch(key) && !key.StartsWith('$')) continue;
            object? kept = value switch
            {
                bool b => b,
                int or long or short or byte => Convert.ToInt64(value),
                double d when double.IsFinite(d) => Math.Round(d, 2),
                float f when float.IsFinite(f) => Math.Round(f, 2),
                Enum e => Name(e.ToString()),
                string s when Identifier().IsMatch(s) => s,
                _ => null,
            };
            if (kept is not null) yield return new(key, kept);
        }
    }

    private static IEnumerable<KeyValuePair<string, object>> Clean(IReadOnlyDictionary<string, object> properties) =>
        Clean(properties.Select(p => new KeyValuePair<string, object?>(p.Key, p.Value)));

    internal static string Name(string pascal) => Regex.Replace(pascal, "(?<=[a-z0-9])([A-Z])", "_$1").ToLowerInvariant();

    [GeneratedRegex("^[a-z0-9][a-z0-9_.-]{0,39}$")]
    private static partial Regex Identifier();

    /// <summary>Sends what is queued. Kept for the next try when offline or refused; never throws.</summary>
    public async Task SendAsync()
    {
        if (_key is null || !await _sending.WaitAsync(0).ConfigureAwait(false)) return;
        try
        {
            List<Dictionary<string, object>> batch;
            lock (_lock)
            {
                if (_queue.Count == 0) return;
                batch = _inFlight = [.. _queue];
                _queue.Clear();
            }
            if (!_enabled())
            {
                lock (_lock) _inFlight = [];
                return; // turned off since they were queued
            }
            var body = JsonSerializer.Serialize(new Dictionary<string, object> { ["api_key"] = _key, ["batch"] = batch });
            try
            {
                using var response = await _http.PostAsync(BatchAddress, new StringContent(body, Encoding.UTF8, "application/json")).ConfigureAwait(false);
                if (!response.IsSuccessStatusCode) throw new HttpRequestException($"PostHog answered {(int)response.StatusCode}.");
                lock (_lock) _inFlight = [];
            }
            catch (Exception x) when (x is HttpRequestException or TaskCanceledException or ObjectDisposedException)
            {
                _log($"Usage stats: sending {batch.Count} events failed, kept for later: {x.Message}");
                lock (_lock)
                {
                    _inFlight = [];
                    if (_isClosed) return; // already on disk
                    _queue.InsertRange(0, batch);
                    if (_queue.Count > MaxQueued) _queue.RemoveRange(0, _queue.Count - MaxQueued);
                }
            }
        }
        finally
        {
            _sending.Release();
        }
    }

    /// <summary>How long quitting may wait for the last events.</summary>
    internal TimeSpan QuitWait { get; init; } = TimeSpan.FromSeconds(1);
    private bool _isClosed;

    private string PendingPath => Path.Combine(_folder, "usage-pending.json");

    private void LoadPending()
    {
        try
        {
            if (!File.Exists(PendingPath)) return;
            var kept = JsonSerializer.Deserialize<List<Dictionary<string, JsonElement>>>(File.ReadAllText(PendingPath)) ?? [];
            File.Delete(PendingPath);
            lock (_lock) _queue.AddRange(kept.TakeLast(MaxQueued).Select(e => e.ToDictionary(p => p.Key, p => (object)p.Value)));
        }
        catch (Exception x) when (x is IOException or UnauthorizedAccessException or JsonException)
        {
            _log($"Usage stats: could not read events kept from last time: {x.Message}");
        }
    }

    /// <summary>One quick try to send, then whatever is left waits on disk for the next start.</summary>
    public void Dispose()
    {
        _timer?.Dispose();
        if (_key is null) return;
        Track("app_exit");
        try
        {
            SendAsync().Wait(QuitWait);
        }
        catch (AggregateException)
        {
        }
        lock (_lock)
        {
            _isClosed = true;
            // What is still on its way may not arrive, so it is kept too.
            _queue.InsertRange(0, _inFlight);
            if (_queue.Count == 0 || !_enabled()) return;
            try
            {
                Directory.CreateDirectory(_folder);
                File.WriteAllText(PendingPath, JsonSerializer.Serialize(_queue));
            }
            catch (Exception x) when (x is IOException or UnauthorizedAccessException)
            {
                _log($"Usage stats: could not keep unsent events: {x.Message}");
            }
        }
        _http.Dispose();
    }
}

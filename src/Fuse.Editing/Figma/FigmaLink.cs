using System.Collections.Concurrent;
using System.Globalization;
using System.Net;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Channels;

namespace Fuse.Editing.Figma;

/// <summary>
/// Where the Figma plugin asks for work. Plugins cannot listen, so the plugin polls and Fuse answers with the next request.
/// Any program or web page can reach a local port, so both sides prove they know the connection code first. See <see cref="FigmaProof"/>.
/// </summary>
internal sealed class FigmaLink : IDisposable
{
    /// <summary>Fixed, because Figma only lets the plugin use the address in its manifest.</summary>
    public const int Port = 47811;
    private const int MaxBody = 2 * 1024 * 1024;
    private static readonly TimeSpan PollHold = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan GoneAfter = TimeSpan.FromSeconds(6);
    private static readonly TimeSpan GreetingLife = TimeSpan.FromSeconds(10);
    private const int MaxGreetings = 1000;
    /// <summary>For the plugin to take a request. It normally does at once, and needs longer only when it has to reconnect first.</summary>
    private static readonly TimeSpan TakeTimeout = TimeSpan.FromSeconds(6);
    private const double TakeBytesPerSecond = 4 * 1024 * 1024; // pictures travel inside the request
    private static readonly TimeSpan AnswerTimeout = TimeSpan.FromSeconds(30);
    private static readonly JsonDocumentOptions Strict = new() { AllowDuplicateProperties = false };

    private readonly HttpListener _listener = new();
    private readonly ConcurrentDictionary<string, Session> _sessions = new();
    private readonly OrderedDictionary<string, Greeting> _greetings = []; // oldest first; also its own lock
    private readonly Task<FigmaProof> _proof;

    public FigmaLink(string code, int port = Port)
    {
        _proof = Task.Run(() => FigmaProof.FromCode(code)); // slow on purpose, so not on the caller's thread
        _listener.Prefixes.Add($"http://localhost:{port}/figma/");
        _listener.Start();
        _ = AcceptAsync();
    }

    public IReadOnlyList<IBridge> Connected()
    {
        // One that is gone is kept: when its window comes back, the plan it ran is still there to undo.
        return [.. _sessions.Values.Where(s => !s.IsGone)];
    }

    public void Dispose() => _listener.Close();

    private async Task AcceptAsync()
    {
        while (_listener.IsListening)
        {
            HttpListenerContext context;
            try { context = await _listener.GetContextAsync().ConfigureAwait(false); }
            catch (Exception e) when (e is HttpListenerException or ObjectDisposedException or InvalidOperationException) { return; } // closed
            _ = AnswerAsync(context);
        }
    }

    private async Task AnswerAsync(HttpListenerContext context)
    {
        var response = context.Response;
        try
        {
            // Plugin windows have no origin of their own, so the browser needs "*". The proofs are what keeps other pages out.
            response.Headers["Access-Control-Allow-Origin"] = "*";
            response.Headers["Access-Control-Allow-Headers"] = "Content-Type";
            response.Headers["Access-Control-Allow-Private-Network"] = "true";
            response.Headers["Cache-Control"] = "no-store";
            response.StatusCode = await HandleAsync(context).ConfigureAwait(false);
            response.Close();
        }
        catch (Exception)
        {
            // Mostly a plugin closed while Fuse was answering. Nobody awaits this method, and an open request would stay open for good.
            response.Abort();
        }
    }

    private async Task<int> HandleAsync(HttpListenerContext context)
    {
        var request = context.Request;
        if (request.HttpMethod == "OPTIONS") return 204;
        if (request.HttpMethod != "POST") return 405;
        if (await ReadAsync(request).ConfigureAwait(false) is not { } body) return 413;
        return request.Url!.AbsolutePath switch
        {
            "/figma/hello" => await HelloAsync(body, context.Response).ConfigureAwait(false),
            "/figma/prove" => await ProveAsync(body).ConfigureAwait(false),
            "/figma/poll" => await TalkAsync("poll", body, context.Response).ConfigureAwait(false),
            "/figma/take" => await TalkAsync("take", body, context.Response).ConfigureAwait(false),
            "/figma/reply" => await TalkAsync("reply", body, context.Response).ConfigureAwait(false),
            _ => 404,
        };
    }

    /// <summary>Fuse proves itself first, so the plugin says nothing to a stranger.</summary>
    private async Task<int> HelloAsync(byte[] body, HttpListenerResponse response)
    {
        if (Text(Parse(body), "nonce") is not { } pluginNonce || !FigmaProof.IsNonce(pluginNonce)) return 400;
        var proof = await _proof.ConfigureAwait(false);
        var fuseNonce = FigmaProof.Nonce();
        lock (_greetings)
        {
            // Any web page can send greetings. Dropping the oldest keeps room for the real plugin, which proves itself within moments.
            while (_greetings.Count > 0 && (_greetings.Count >= MaxGreetings || _greetings.GetAt(0).Value.IsOver)) _greetings.RemoveAt(0);
            _greetings[fuseNonce] = new Greeting(pluginNonce, Environment.TickCount64);
        }
        await WriteAsync(response, Encoding.UTF8.GetBytes(new JsonObject { ["nonce"] = fuseNonce, ["proof"] = proof.OfFuse(pluginNonce, fuseNonce) }.ToJsonString())).ConfigureAwait(false);
        return 200;
    }

    private async Task<int> ProveAsync(byte[] body)
    {
        var said = Parse(body);
        if (Text(said, "nonce") is not { } fuseNonce || Text(said, "window") is not { Length: > 0 and <= 64 } window || Text(said, "proof") is not { } given) return 400;
        // Taken out first, so each greeting allows one try.
        Greeting? greeting;
        lock (_greetings) if (!_greetings.Remove(fuseNonce, out greeting) || greeting.IsOver) return 401;
        var proof = await _proof.ConfigureAwait(false);
        if (!FigmaProof.Same(proof.OfPlugin(greeting.PluginNonce, fuseNonce, window), given)) return 401;
        _sessions.GetOrAdd(window, w => new Session(w)).Trust(new Keys(proof.PluginKey(greeting.PluginNonce, fuseNonce), proof.FuseKey(greeting.PluginNonce, fuseNonce)),
            takes: said!["takes"] is JsonValue takes && takes.TryGetValue<bool>(out var does) && does);
        return 200;
    }

    /// <summary>A message is "window number seal", a line break and JSON. The answer is "seal", a line break and JSON.</summary>
    private async Task<int> TalkAsync(string kind, byte[] message, HttpListenerResponse response)
    {
        var line = Array.IndexOf(message, (byte)'\n');
        if (line is < 0 or > 200 || Encoding.UTF8.GetString(message, 0, line).Split(' ') is not [var window, var digits, var seal]
            || !long.TryParse(digits, NumberStyles.None, CultureInfo.InvariantCulture, out var number)) return 400;
        if (!_sessions.TryGetValue(window, out var session) || session.Open(kind, number, seal, message.AsSpan(line + 1)) is not { } keys) return 401;

        var answer = "{}"u8.ToArray();
        if (kind == "reply")
        {
            if (Parse(message.AsSpan(line + 1)) is not { } reply || !session.Finish(reply)) return 400;
        }
        else if (kind == "take")
        {
            if (Parse(message.AsSpan(line + 1))?["id"] is not JsonValue v || !v.TryGetValue<int>(out var id)) return 400;
            answer = Encoding.UTF8.GetBytes(new JsonObject { ["go"] = session.Take(id) }.ToJsonString());
        }
        else if (await session.NextAsync(PollHold).ConfigureAwait(false) is { } job) answer = job;
        await WriteAsync(response, [.. Encoding.UTF8.GetBytes(FigmaProof.Seal(keys.Fuse, "answer", number, answer)), (byte)'\n', .. answer]).ConfigureAwait(false);
        return 200;
    }

    private static async Task WriteAsync(HttpListenerResponse response, byte[] bytes)
    {
        response.ContentType = "text/plain; charset=utf-8";
        await response.OutputStream.WriteAsync(bytes).ConfigureAwait(false);
    }

    private static async Task<byte[]?> ReadAsync(HttpListenerRequest request)
    {
        var body = new MemoryStream();
        var buffer = new byte[16384];
        for (int read; (read = await request.InputStream.ReadAsync(buffer).ConfigureAwait(false)) > 0;)
        {
            body.Write(buffer, 0, read);
            if (body.Length > MaxBody) return null;
        }
        return body.ToArray();
    }

    private static JsonObject? Parse(ReadOnlySpan<byte> json)
    {
        try { return JsonNode.Parse(json, documentOptions: Strict) as JsonObject; }
        catch (JsonException) { return null; }
    }

    private static string? Text(JsonObject? from, string name) => from?[name] is JsonValue v && v.TryGetValue<string>(out var text) ? text : null;

    private sealed record Greeting(string PluginNonce, long At)
    {
        public bool IsOver => Environment.TickCount64 - At > GreetingLife.TotalMilliseconds;
    }

    private sealed record Keys(byte[] Plugin, byte[] Fuse);

    /// <summary>One open plugin window.</summary>
    private sealed class Session(string id) : IBridge
    {
        private sealed record Job(int Id, byte[] Json)
        {
            public TaskCompletionSource Taken { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
            public TaskCompletionSource<JsonObject> Answer { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        }

        private readonly Channel<Job> _jobs = Channel.CreateUnbounded<Job>();
        private readonly ConcurrentDictionary<int, Job> _waiting = new();
        private long _seen = Environment.TickCount64;
        private readonly Lock _gate = new();
        private Keys? _keys;
        private bool _takes;
        private long _lastNumber;
        private int _polls, _lastJob;

        public string Id => id;
        /// <summary>A plugin busy with a long step does not poll, but it is still there.</summary>
        public bool IsGone => _waiting.IsEmpty && Volatile.Read(ref _polls) == 0 && Environment.TickCount64 - Volatile.Read(ref _seen) > GoneAfter.TotalMilliseconds;

        /// <summary>A new proof from the same window replaces the old keys, for example after a lost connection.</summary>
        /// <param name="takes">The plugin says when it takes a request. Copies written by an older Fuse don't.</param>
        public void Trust(Keys keys, bool takes)
        {
            lock (_gate) (_keys, _takes, _lastNumber) = (keys, takes, 0);
            Volatile.Write(ref _seen, Environment.TickCount64);
        }

        /// <summary>The keys to answer with, or null when the message is forged or was used before.</summary>
        public Keys? Open(string kind, long number, string seal, ReadOnlySpan<byte> body)
        {
            lock (_gate)
            {
                if (_keys is null || number <= _lastNumber || !FigmaProof.Same(FigmaProof.Seal(_keys.Plugin, kind, number, body), seal)) return null;
                _lastNumber = number;
                return _keys;
            }
        }

        public async Task<byte[]?> NextAsync(TimeSpan hold)
        {
            Interlocked.Increment(ref _polls);
            try
            {
                using var limit = new CancellationTokenSource(hold);
                while (true)
                {
                    var job = await _jobs.Reader.ReadAsync(limit.Token).ConfigureAwait(false);
                    // Skips requests Fuse has taken back. An older plugin takes one by receiving it.
                    if (_takes ? _waiting.ContainsKey(job.Id) : Take(job.Id)) return job.Json;
                }
            }
            catch (OperationCanceledException) { return null; }
            finally
            {
                Volatile.Write(ref _seen, Environment.TickCount64);
                Interlocked.Decrement(ref _polls);
            }
        }

        /// <summary>The plugin asks this right before it runs a request. False when Fuse no longer wants it.</summary>
        public bool Take(int id)
        {
            Volatile.Write(ref _seen, Environment.TickCount64);
            lock (_gate) return _waiting.TryGetValue(id, out var job) && job.Taken.TrySetResult();
        }

        /// <summary>False when the plugin has already taken it.</summary>
        private bool Withdraw(Job job)
        {
            lock (_gate) return !job.Taken.Task.IsCompleted && _waiting.TryRemove(job.Id, out _);
        }

        public bool Finish(JsonObject body)
        {
            Volatile.Write(ref _seen, Environment.TickCount64);
            if (body["id"] is not JsonValue v || !v.TryGetValue<int>(out var id) || body["reply"] is not JsonObject reply) return false;
            if (_waiting.TryRemove(id, out var job)) job.Answer.TrySetResult(reply);
            return true;
        }

        public async Task<JsonObject> SendAsync(string command, JsonObject? values, CancellationToken ct, CancellationToken giveUp)
        {
            if (IsGone) throw new IOException("The plugin window is closed.");
            var request = values ?? [];
            request["command"] = command;
            var id = Interlocked.Increment(ref _lastJob);
            var job = _waiting[id] = new Job(id, Encoding.UTF8.GetBytes(new JsonObject { ["id"] = id, ["request"] = request }.ToJsonString()));
            try
            {
                _jobs.Writer.TryWrite(job);
                try { await job.Taken.Task.WaitAsync(TakeTimeout + TimeSpan.FromSeconds(job.Json.Length / TakeBytesPerSecond), ct).ConfigureAwait(false); }
                catch (Exception e) when (e is TimeoutException or OperationCanceledException)
                {
                    if (Withdraw(job))
                    {
                        if (e is TimeoutException) throw new IOException("The plugin window is closed or lost its connection.", e);
                        throw;
                    }
                }
                return await job.Answer.Task.WaitAsync(AnswerTimeout, giveUp).ConfigureAwait(false);
            }
            catch (TimeoutException e) { throw new IOException("The plugin did not answer in time.", e); }
            finally { _waiting.TryRemove(id, out _); }
        }
    }
}

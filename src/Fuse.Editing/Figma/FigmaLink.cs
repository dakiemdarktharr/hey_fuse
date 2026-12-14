using System.Collections.Concurrent;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Channels;

namespace Fuse.Editing.Figma;

/// <summary>
/// Where the Figma plugin asks for work. Plugins cannot listen, so the plugin polls and Fuse answers with the next request.
/// Any web page can reach a local port, so every call needs the code the user typed into the plugin once.
/// </summary>
internal sealed class FigmaLink : IDisposable
{
    /// <summary>Fixed, because Figma only lets the plugin use the address in its manifest.</summary>
    public const int Port = 47811;
    private const int MaxBody = 2 * 1024 * 1024;
    private static readonly TimeSpan PollHold = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan GoneAfter = TimeSpan.FromSeconds(6);
    private static readonly TimeSpan AnswerTimeout = TimeSpan.FromSeconds(30);

    private readonly HttpListener _listener = new();
    private readonly ConcurrentDictionary<string, Session> _sessions = new();
    private readonly byte[] _code;

    public FigmaLink(string code)
    {
        _code = Encoding.UTF8.GetBytes(code);
        _listener.Prefixes.Add($"http://localhost:{Port}/figma/");
        _listener.Start();
        _ = AcceptAsync();
    }

    public IReadOnlyList<IBridge> Connected()
    {
        foreach (var (id, session) in _sessions) if (session.IsGone) _sessions.TryRemove(id, out _);
        return [.. _sessions.Values];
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
            // Plugin windows have no origin of their own, so the browser needs "*". The code is what keeps other pages out.
            response.Headers["Access-Control-Allow-Origin"] = "*";
            response.Headers["Access-Control-Allow-Headers"] = "Authorization, Content-Type";
            response.Headers["Access-Control-Allow-Private-Network"] = "true";
            response.Headers["Cache-Control"] = "no-store";
            response.StatusCode = await HandleAsync(context).ConfigureAwait(false);
            response.Close();
        }
        catch (Exception e) when (e is HttpListenerException or ObjectDisposedException or InvalidOperationException or IOException)
        {
            response.Abort(); // the plugin was closed while Fuse was answering
        }
    }

    private async Task<int> HandleAsync(HttpListenerContext context)
    {
        var request = context.Request;
        if (request.HttpMethod == "OPTIONS") return 204;
        if (request.HttpMethod != "POST") return 405;
        const string scheme = "Bearer ";
        if (request.Headers["Authorization"] is not { } given || !given.StartsWith(scheme, StringComparison.Ordinal)
            || !CryptographicOperations.FixedTimeEquals(Encoding.UTF8.GetBytes(given[scheme.Length..]), _code)) return 401;
        if (await ReadAsync(request).ConfigureAwait(false) is not { } body || body["session"] is not JsonValue value
            || !value.TryGetValue<string>(out var id) || id.Length is 0 or > 64) return 400;

        var session = _sessions.GetOrAdd(id, i => new Session(i));
        switch (request.Url!.AbsolutePath)
        {
            case "/figma/poll":
                if (await session.NextAsync(PollHold).ConfigureAwait(false) is not { } job) return 204;
                context.Response.ContentType = "application/json";
                var bytes = Encoding.UTF8.GetBytes(job.ToJsonString());
                await context.Response.OutputStream.WriteAsync(bytes).ConfigureAwait(false);
                return 200;
            case "/figma/reply":
                return session.Finish(body) ? 204 : 400;
            default: return 404;
        }
    }

    private static async Task<JsonObject?> ReadAsync(HttpListenerRequest request)
    {
        var body = new MemoryStream();
        var buffer = new byte[16384];
        for (int read; (read = await request.InputStream.ReadAsync(buffer).ConfigureAwait(false)) > 0;)
        {
            body.Write(buffer, 0, read);
            if (body.Length > MaxBody) return null;
        }
        try { return JsonNode.Parse(body.ToArray()) as JsonObject; }
        catch (JsonException) { return null; }
    }

    /// <summary>One open plugin window.</summary>
    private sealed class Session(string id) : IBridge
    {
        private readonly Channel<JsonObject> _jobs = Channel.CreateUnbounded<JsonObject>();
        private readonly ConcurrentDictionary<int, TaskCompletionSource<JsonObject>> _waiting = new();
        private long _seen = Environment.TickCount64;
        private int _polls, _lastJob;

        public string Id => id;
        /// <summary>A plugin busy with a long step does not poll, but it is still there.</summary>
        public bool IsGone => _waiting.IsEmpty && Volatile.Read(ref _polls) == 0 && Environment.TickCount64 - Volatile.Read(ref _seen) > GoneAfter.TotalMilliseconds;

        public async Task<JsonObject?> NextAsync(TimeSpan hold)
        {
            Interlocked.Increment(ref _polls);
            try
            {
                using var limit = new CancellationTokenSource(hold);
                return await _jobs.Reader.ReadAsync(limit.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) { return null; }
            finally
            {
                Volatile.Write(ref _seen, Environment.TickCount64);
                Interlocked.Decrement(ref _polls);
            }
        }

        public bool Finish(JsonObject body)
        {
            Volatile.Write(ref _seen, Environment.TickCount64);
            if (body["id"] is not JsonValue v || !v.TryGetValue<int>(out var job) || body["reply"] is not JsonObject reply) return false;
            if (_waiting.TryRemove(job, out var waiting)) waiting.TrySetResult(reply);
            return true;
        }

        public async Task<JsonObject> SendAsync(string command, JsonObject? values, CancellationToken ct)
        {
            if (IsGone) throw new IOException("The plugin window is closed.");
            var job = Interlocked.Increment(ref _lastJob);
            var answer = _waiting[job] = new(TaskCreationOptions.RunContinuationsAsynchronously);
            var request = values ?? [];
            request["command"] = command;
            try
            {
                _jobs.Writer.TryWrite(new JsonObject { ["id"] = job, ["request"] = request });
                return await answer.Task.WaitAsync(AnswerTimeout, ct).ConfigureAwait(false);
            }
            catch (TimeoutException e) { throw new IOException("The plugin did not answer in time.", e); }
            finally { _waiting.TryRemove(job, out _); }
        }
    }
}

using System.IO;
using System.Runtime.CompilerServices;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// One Claude Code conversation without any tools, answering in plain text as it is written. Nothing in a picture can make it search
/// or read anything. One question at a time; failures are <see cref="BrainException"/>s fit for the user.
/// </summary>
/// <param name="contextTokenLimit">Past this the next question starts a new conversation.</param>
internal sealed class PlainClaude(BrainOptions options, string systemPrompt, int contextTokenLimit, string tooLong, Action<string> report) : IAsyncDisposable
{
    private readonly SemaphoreSlim _turn = new(1, 1);
    private ClaudeProcess? _process;
    private Timer? _idle;
    private int _contextTokens;
    private bool _isDisposed;

    /// <param name="fresh">Start a new conversation.</param>
    /// <param name="content">Builds the message; told whether the conversation is new, so what was sent once can be sent again.</param>
    public async IAsyncEnumerable<string> AskAsync(bool fresh, Func<bool, List<object>> content, [EnumeratorCancellation] CancellationToken ct)
    {
        ObjectDisposedException.ThrowIf(_isDisposed, this);
        await _turn.WaitAsync(ct);
        var finished = false;
        try
        {
            _idle ??= new Timer(_ => _ = CloseIdleAsync());
            _idle.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            var isNew = fresh || _process is not { HasExited: false } || _contextTokens > contextTokenLimit;
            if (isNew)
            {
                await StopAsync();
                _process = ClaudeProcess.Start(options, systemPrompt, "");
            }
            var process = _process!;
            await Guarded(process, async () =>
            {
                await process.SendAsync(new { type = "user", message = new { role = "user", content = content(isNew) } }, options.SilenceTimeout, ct);
                return true;
            }, ct);
            string? error = null, stop = null;
            while (!finished)
            {
                var (text, done) = await Guarded(process, async () =>
                {
                    var message = await process.ReadAsync(options.SilenceTimeout, ct) ?? throw new EndOfStreamException("Claude Code closed its output.");
                    switch (Text(message, "type"))
                    {
                        case "stream_event":
                            var e = message.GetProperty("event");
                            switch (Text(e, "type"))
                            {
                                case "message_start":
                                    var usage = e.GetProperty("message").GetProperty("usage");
                                    _contextTokens = Number(usage, "input_tokens") + Number(usage, "cache_creation_input_tokens") + Number(usage, "cache_read_input_tokens");
                                    break;
                                case "content_block_delta" when Text(e.GetProperty("delta"), "type") == "text_delta":
                                    return (Text(e.GetProperty("delta"), "text"), false);
                                case "message_delta":
                                    stop = Text(e.GetProperty("delta"), "stop_reason") ?? stop;
                                    break;
                            }
                            break;
                        case "control_request" when message.GetProperty("request") is var asked && Text(asked, "subtype") == "can_use_tool":
                            // It has no tools, so this should never come; if it does, nothing is allowed.
                            report("A tool was refused: this conversation has none.");
                            await process.SendAsync(new { type = "control_response", response = new { subtype = "success", request_id = Text(message, "request_id"),
                                response = new { behavior = "deny", message = "No tools are available. Answer in text." } } }, options.SilenceTimeout, ct);
                            break;
                        case "assistant":
                            error = Text(message, "error") ?? error;
                            break;
                        case "result":
                            if (stop == "refusal") throw new BrainException("Claude declined this request. Say it differently, then try again.", "stop_reason refusal");
                            if (stop == "max_tokens") throw new BrainException(tooLong, "stop_reason max_tokens");
                            if (message.GetProperty("is_error").GetBoolean()) throw ClaudeBrain.Failure(error, Text(message, "api_error"), Text(message, "result"));
                            return (null, true);
                    }
                    return ((string?)null, false);
                }, ct);
                finished = done;
                if (text is { Length: > 0 }) yield return text;
            }
        }
        finally
        {
            // An answer left half-way, by a stop or a failure, would run into the next one.
            if (!finished) await StopAsync(kill: true);
            if (!_isDisposed) _idle?.Change(options.IdleTimeout, Timeout.InfiniteTimeSpan);
            _turn.Release();
        }
    }

    private static async Task<T> Guarded<T>(ClaudeProcess process, Func<Task<T>> work, CancellationToken ct)
    {
        try
        {
            return await work();
        }
        catch (Exception e) when (e is not BrainException && !(e is OperationCanceledException && ct.IsCancellationRequested))
        {
            throw new BrainException(e is TimeoutException ? "Claude isn't responding. Check your connection, then try again." : "Claude Code stopped unexpectedly. Try again.",
                $"{e.Message}\n{process.Errors}".Trim(), e);
        }
    }

    private async Task StopAsync(bool kill = false)
    {
        if (_process is not { } process) return;
        _process = null;
        _contextTokens = 0;
        if (kill) process.Kill();
        await process.DisposeAsync();
    }

    private async Task CloseIdleAsync()
    {
        if (!await _turn.WaitAsync(0)) return;
        try { await StopAsync(); }
        finally { _turn.Release(); }
    }

    private static string? Text(JsonElement json, string name) =>
        json.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;
    private static int Number(JsonElement json, string name) =>
        json.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number ? value.GetInt32() : 0;

    public async ValueTask DisposeAsync()
    {
        if (_isDisposed) return;
        _isDisposed = true;
        await _turn.WaitAsync();
        try
        {
            if (_idle is not null) await _idle.DisposeAsync();
            await StopAsync();
        }
        finally { _turn.Release(); }
    }
}

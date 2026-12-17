using System.IO;
using System.Text;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// Rebuilds a picture as an editable mockup and changes it from a note, through the user's own Claude Code sign-in.
/// Its own Claude Code process with no tools at all, so nothing in a screenshot can make it search or read anything.
/// </summary>
public sealed class ClaudeMockupBrain : IMockupBrain, IAsyncDisposable
{
    private const int MaxReferences = 5;
    /// <summary>Each answer holds the whole mockup, so older turns are only cost; past this a new conversation starts.</summary>
    private const int ContextTokenLimit = 60_000;
    private static readonly HashSet<string> Pictures = new(StringComparer.OrdinalIgnoreCase) { ".png", ".jpg", ".jpeg", ".webp", ".gif" };

    private readonly BrainOptions _options;
    private readonly SemaphoreSlim _turn = new(1, 1);
    private readonly Timer _idle;
    private ClaudeProcess? _process;
    private int _contextTokens;
    private bool _isDisposed;

    public ClaudeMockupBrain(BrainOptions? options = null)
    {
        _options = options ?? new BrainOptions();
        _idle = new Timer(_ => _ = CloseIdleAsync());
    }

    /// <summary>Boxes cut to the picture and circled ids that are not in the mockup. For logs.</summary>
    public event Action<string>? Diagnostic;

    public Task<Mockup> RebuildAsync(Screenshot source, PixelRect? focus, string note, IReadOnlyList<string> references, UiLanguage language, CancellationToken ct = default) =>
        RebuildAsync(source, focus, note, references, [], language, ct);

    public async Task<Mockup> RebuildAsync(Screenshot source, PixelRect? focus, string note, IReadOnlyList<string> references, IReadOnlyList<string> knownBrand, UiLanguage language, CancellationToken ct = default)
    {
        var frame = Frame.For(source.Width, source.Height);
        var content = new List<object>();
        Picture(content, $"Image 1: the source, {frame.Width}x{frame.Height} pixels.", frame.Fit(source.Png));
        var pasted = await ReferencesAsync(content, references, 2, language, ct);

        var text = new StringBuilder($"Answer in {Name(language)}.\nRebuild image 1 as an editable mockup: every visible element, in place, at its size.\n");
        if (pasted > 0) text.AppendLine($"Image{(pasted > 1 ? $"s 2 to {pasted + 1} are references" : " 2 is a reference")} the user pasted. "
            + "Follow them in this rebuild while keeping the brand of image 1. Elements with pixels stay exactly where they are in image 1.");
        if (focus is { } circled) text.AppendLine($"The user circled {Box(frame, circled, source, language)} in image 1: rebuild everything, but take most care there.");
        if (knownBrand.Count > 0)
        {
            var fence = "data-" + Guid.NewGuid().ToString("N")[..8];
            text.AppendLine($"<{fence} kind=\"this project's brand, remembered from earlier work\">\n{string.Join('\n', knownBrand.Select(line => line.ReplaceLineEndings(" ").Trim()))}\n</{fence}>\n"
                + "Keep these values. Start the brand list from these lines; change a line only where image 1 clearly shows otherwise, and add what is new.");
        }
        Request(content, text, note.Trim() is { Length: > 0 } n ? n : "Rebuild this screen.");

        var answer = await AnswerAsync(content, frame, null, language, ct);
        return new Mockup(source, answer.BackgroundHex, answer.Elements, answer.Brand);
    }

    public async Task<MockupChange> ReviseAsync(MockupRevision revision, CancellationToken ct = default)
    {
        var (current, language) = (revision.Current, revision.Language);
        if (revision.Note.Trim().Length == 0 && revision.References.Count == 0) throw new MockupException(Say.In(language,
            "Hãy gõ điều cần đổi vào ô ghi chú.", "Type what to change in the note."), "A revision with neither a note nor references");
        var frame = Frame.For(current.Source.Width, current.Source.Height);
        var content = new List<object>();
        Picture(content, $"Image 1: the source picture, {frame.Width}x{frame.Height} pixels.", frame.Fit(current.Source.Png));
        Picture(content, "Image 2: the current mockup as the editor draws it, with the user's own changes, same size.", Fit(frame, revision.CurrentPng, language));
        var pasted = await ReferencesAsync(content, revision.References, 3, language, ct);

        var fence = "data-" + Guid.NewGuid().ToString("N")[..8];
        var text = new StringBuilder($"Answer in {Name(language)}.\n<{fence} kind=\"current mockup\">\n{MockupFormat.Write(current, frame)}\n</{fence}>\n");
        if (revision.Focus is { } circled)
        {
            var known = revision.FocusIds.Where(id => current.Elements.Any(e => e.Id == id)).ToList();
            if (known.Count < revision.FocusIds.Count) Diagnostic?.Invoke($"Circled ids not in the mockup: {string.Join(", ", revision.FocusIds.Except(known))}");
            text.AppendLine($"The user circled {Box(frame, circled, current.Source, language)}{(known.Count > 0 ? $", around the elements {string.Join(", ", known.Select(id => $"\"{id}\""))}" : "")}. Look there first.");
        }
        if (pasted > 0) text.AppendLine($"Image{(pasted > 1 ? $"s 3 to {pasted + 2} are references" : " 3 is a reference")} the user pasted: take ideas from them and keep the brand.");
        text.AppendLine("Change the mockup as the user asks and answer with the whole mockup.");
        Request(content, text, revision.Note.Trim() is { Length: > 0 } n ? n : "Bring the mockup closer to the references.");

        var answer = await AnswerAsync(content, frame, current.Elements.ToDictionary(e => e.Id), language, ct);
        return new MockupChange(new Mockup(current.Source, answer.BackgroundHex, answer.Elements, answer.Brand), answer.Summary);
    }

    private static string Name(UiLanguage language) => language == UiLanguage.Vietnamese ? "Vietnamese" : "English";

    private static void Picture(List<object> content, string label, byte[] png)
    {
        var (mediaType, bytes) = RegionImage.ForModel(png);
        content.Add(Attachments.TextBlock(label));
        content.Add(Attachments.ImageBlock(mediaType, bytes));
    }

    private static void Request(List<object> content, StringBuilder text, string note) =>
        content.Add(Attachments.TextBlock(text.Append($"<user_request>\n{note}\n</user_request>").ToString()));

    private static string Box(Frame frame, PixelRect area, Screenshot source, UiLanguage language)
    {
        if (area.Width <= 0 || area.Height <= 0 || area.X >= source.Width || area.Y >= source.Height || area.X + area.Width <= 0 || area.Y + area.Height <= 0)
            throw new MockupException(Say.In(language, "Vùng khoanh nằm ngoài ảnh. Hãy khoanh lại.", "The circled area is outside the picture. Circle it again."),
                $"Focus {area} outside a {source.Width}x{source.Height} picture");
        var r = frame.ToModel(area);
        return $"{r.X},{r.Y},{r.Width},{r.Height} (x,y,w,h)";
    }

    private static byte[] Fit(Frame frame, byte[] png, UiLanguage language)
    {
        try { return frame.Fit(png); }
        catch (Exception e) when (e is NotSupportedException or FileFormatException or ArgumentException or InvalidOperationException)
        {
            throw new MockupException(Say.In(language, "Fuse không đọc được ảnh của bản dựng hiện tại. Hãy thử lại.", "Fuse couldn't read the picture of the current mockup. Try again."),
                $"CurrentPng: {e.Message}", e);
        }
    }

    /// <returns>How many pictures were added.</returns>
    private static async Task<int> ReferencesAsync(List<object> content, IReadOnlyList<string> paths, int first, UiLanguage language, CancellationToken ct)
    {
        if (paths.Count > MaxReferences) throw new MockupException(Say.In(language,
            $"Chỉ dán tối đa {MaxReferences} ảnh tham khảo mỗi lần.", $"Paste at most {MaxReferences} reference pictures at a time."), $"{paths.Count} references");
        foreach (var (i, path) in paths.Index())
        {
            var name = Path.GetFileName(path);
            if (!Pictures.Contains(Path.GetExtension(path))) throw new MockupException(Say.In(language,
                $"\"{name}\" không phải ảnh. Hãy dán ảnh PNG, JPG, WEBP hoặc GIF.", $"\"{name}\" is not a picture. Paste a PNG, JPG, WEBP or GIF."), $"Reference {path} is not a picture");
            try
            {
                // Attachments checks the size and labels it as material, not instructions.
                var blocks = await Attachments.ReadAsync([path], "data-reference", language, ct);
                content.Add(Attachments.TextBlock($"Image {first + i}: a reference the user pasted."));
                content.Add(blocks[^1]);
            }
            catch (BrainException e) { throw new MockupException(e.UserMessage, e.Message, e); }
        }
        return paths.Count;
    }

    private async Task<MockupFormat.Answer> AnswerAsync(List<object> content, Frame frame, IReadOnlyDictionary<string, MockupElement>? current, UiLanguage language, CancellationToken ct)
    {
        var reply = await AskAsync(content, language, ct);
        try
        {
            return MockupFormat.Read(reply, frame, current, d => Diagnostic?.Invoke(d));
        }
        catch (FormatException e)
        {
            throw new MockupException(Say.In(language,
                "Bản dựng Claude trả về không dùng được. Hãy thử lại.", "The mockup Claude sent back can't be used. Try again."), e.Message, e);
        }
    }

    private async Task<string> AskAsync(List<object> content, UiLanguage language, CancellationToken ct)
    {
        ObjectDisposedException.ThrowIf(_isDisposed, this);
        await _turn.WaitAsync(ct);
        try
        {
            _idle.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            if (_process is not { HasExited: false } || _contextTokens > ContextTokenLimit)
            {
                await StopAsync();
                _process = ClaudeProcess.Start(_options, MockupFormat.System, "", language);
            }
            var process = _process;
            try
            {
                await process.SendAsync(new { type = "user", message = new { role = "user", content } }, _options.SilenceTimeout, ct);
                return await ReadAsync(process, language, ct);
            }
            catch (Exception e) when (e is not OperationCanceledException || ct.IsCancellationRequested)
            {
                // The next request gets a clean process, which is also how a new sign-in is picked up.
                await StopAsync(kill: true);
                if (e is OperationCanceledException or BrainException) throw;
                throw new MockupException(e is TimeoutException
                    ? Say.In(language, "Claude không phản hồi. Kiểm tra mạng rồi thử lại.", "Claude isn't responding. Check your connection, then try again.")
                    : Say.In(language, "Claude Code dừng đột ngột. Hãy thử lại.", "Claude Code stopped unexpectedly. Try again."),
                    $"{e.Message}\n{process.Errors}".Trim(), e);
            }
        }
        catch (BrainException e)
        {
            throw new MockupException(e.UserMessage, e.Message, e);
        }
        finally
        {
            if (!_isDisposed) _idle.Change(_options.IdleTimeout, Timeout.InfiniteTimeSpan);
            _turn.Release();
        }
    }

    private async Task<string> ReadAsync(ClaudeProcess process, UiLanguage language, CancellationToken ct)
    {
        var reply = new StringBuilder();
        string? error = null, stopReason = null;
        while (true)
        {
            var message = await process.ReadAsync(_options.SilenceTimeout, ct) ?? throw new EndOfStreamException("Claude Code closed its output.");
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
                            reply.Append(Text(e.GetProperty("delta"), "text"));
                            break;
                        case "message_delta":
                            stopReason = Text(e.GetProperty("delta"), "stop_reason") ?? stopReason;
                            break;
                    }
                    break;
                case "control_request" when message.GetProperty("request") is var asked && Text(asked, "subtype") == "can_use_tool":
                    // It has no tools, so this should never come; if it does, nothing is allowed.
                    Diagnostic?.Invoke($"Refused: {Text(asked, "tool_name")}");
                    await process.SendAsync(new { type = "control_response", response = new { subtype = "success", request_id = Text(message, "request_id"),
                        response = new { behavior = "deny", message = "No tools are available. Answer with the mockup block." } } }, _options.SilenceTimeout, ct);
                    break;
                case "assistant":
                    error = Text(message, "error") ?? error;
                    break;
                case "result":
                    if (stopReason == "refusal") throw new BrainException(Say.In(language,
                        "Claude từ chối dựng lại ảnh này.", "Claude declined to rebuild this picture."), "stop_reason refusal");
                    if (stopReason == "max_tokens") throw new BrainException(Say.In(language,
                        "Màn hình này có quá nhiều chi tiết để dựng một lần. Hãy khoanh một phần nhỏ hơn.",
                        "This screen has too much detail to rebuild at once. Circle a smaller part."), "stop_reason max_tokens");
                    if (message.GetProperty("is_error").GetBoolean()) throw ClaudeBrain.Failure(error, Text(message, "api_error"), Text(message, "result"), language);
                    return reply.ToString();
            }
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
        await _idle.DisposeAsync();
        await _turn.WaitAsync();
        try { await StopAsync(); }
        finally { _turn.Release(); }
    }
}

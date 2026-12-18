using System.IO;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Answers through the user's own Claude Code sign-in. Questions run one at a time and share one conversation.</summary>
public sealed class ClaudeBrain : IBrain
{
    private const int MaxControls = 250, RecapTurns = 6, MaxQuery = 150;

    private readonly BrainOptions _options;
    private readonly IDesignAdvisor _advisor;
    private readonly string _designGuide;
    private readonly IReadOnlyDictionary<DesignApp, string> _actionGuides;
    private readonly SemaphoreSlim _turn = new(1, 1);
    private readonly CancellationTokenSource _disposed = new();
    private readonly Timer _idle;
    // Everything below is only touched while holding _turn.
    private readonly List<(string User, string Fuse)> _history = [];
    private readonly List<string> _guidanceSteps = [];
    private string? _guidanceGoal, _guidanceFindings;
    /// <summary>The last request that was not a next step: "Bước tiếp" repeats its words, but not its findings.</summary>
    private (string Text, string? Findings) _asked;
    private ClaudeProcess? _process;
    private int _contextTokens;
    // Cleared only by ResetAsync: a recap still carries what was said about the files.
    private bool _hasUserFiles, _textOnly;

    /// <param name="designGuide">Design criteria and review format for the system prompt.</param>
    /// <param name="actionGuides">For each app Fuse can edit: the editor's actions and arguments, written for the model.</param>
    /// <summary>For the diagnostics panel: Claude Code found, its version, signed in. Sends no prompt and costs nothing.</summary>
    /// <remarks>A failure to start the program is reported in <see cref="ClaudeCodeStatus.Problem"/>, not thrown.</remarks>
    public async Task<ClaudeCodeStatus> ProbeAsync(CancellationToken ct = default)
    {
        try
        {
            return await ClaudeProcess.ProbeAsync(_options, ct);
        }
        catch (System.ComponentModel.Win32Exception e)
        {
            return new(true, null, null, $"Claude Code could not start: {e.Message}");
        }
    }

    public ClaudeBrain(IDesignAdvisor advisor, string designGuide, IReadOnlyDictionary<DesignApp, string>? actionGuides = null, BrainOptions? options = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(designGuide);
        _advisor = advisor;
        _designGuide = designGuide;
        _actionGuides = actionGuides ?? new Dictionary<DesignApp, string>();
        _options = options ?? new BrainOptions();
        _idle = new Timer(_ => _ = CloseIdleAsync());
    }

    /// <summary>That a web search was allowed or refused, and problems that did not stop an answer. For logs: never what Claude, the user or the screen said.</summary>
    public event Action<string>? Diagnostic;

    /// <summary>Starts Claude Code ahead of the question. Call when activation starts; it hides the process start from the first answer.</summary>
    /// <exception cref="BrainException">Claude Code is missing or cannot start.</exception>
    public async Task WarmUpAsync(UiLanguage language, CancellationToken ct = default)
    {
        await _turn.WaitAsync(ct);
        try
        {
            await EnsureProcessAsync(language);
            _idle.Change(_options.IdleTimeout, Timeout.InfiniteTimeSpan);
        }
        finally { _turn.Release(); }
    }

    /// <summary>Forgets the conversation so far.</summary>
    public async Task ResetAsync(CancellationToken ct = default)
    {
        await _turn.WaitAsync(ct);
        try
        {
            _history.Clear();
            _guidanceSteps.Clear();
            _guidanceGoal = _guidanceFindings = null;
            _asked = default;
            _hasUserFiles = false;
            await StopProcessAsync();
        }
        finally { _turn.Release(); }
    }

    public async IAsyncEnumerable<BrainEvent> AskAsync(BrainRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        ObjectDisposedException.ThrowIf(_disposed.IsCancellationRequested, this);
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct, _disposed.Token);
        var events = Channel.CreateUnbounded<BrainEvent>();
        _ = RunAsync(request, events.Writer, stop.Token);
        try
        {
            await foreach (var e in events.Reader.ReadAllAsync(ct)) yield return e;
            stop.Token.ThrowIfCancellationRequested();
        }
        finally
        {
            // Covers a caller that stops reading early. The turn winds down on its own; the next question waits for it.
            await stop.CancelAsync();
        }
    }

    private async Task RunAsync(BrainRequest request, ChannelWriter<BrainEvent> events, CancellationToken ct)
    {
        var entered = false;
        try
        {
            await _turn.WaitAsync(ct);
            entered = true;
            _idle.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            await AnswerAsync(request, events, ct);
            events.TryWrite(new BrainEvent.Completed());
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
        catch (BrainException e)
        {
            events.TryWrite(new BrainEvent.Failed(e.UserMessage, e.Message));
        }
        catch (Exception e)
        {
            // The contract promises that only cancellation throws.
            events.TryWrite(new BrainEvent.Failed(Say.In(request.Language,
                "Fuse gặp lỗi khi hỏi Claude. Hãy thử lại.", "Something went wrong while asking Claude. Try again."), e.ToString()));
        }
        finally
        {
            events.TryComplete();
            if (entered)
            {
                if (!_disposed.IsCancellationRequested) _idle.Change(_options.IdleTimeout, Timeout.InfiniteTimeSpan);
                _turn.Release();
            }
        }
    }

    private async Task AnswerAsync(BrainRequest request, ChannelWriter<BrainEvent> events, CancellationToken ct)
    {
        if (request.Kind == RequestKind.Objection)
        {
            events.TryWrite(new BrainEvent.ObjectionAnswered(await ObjectAsync(request, ct)));
            return;
        }
        var fence = "data-" + Guid.NewGuid().ToString("N")[..8];
        if (request.Brand is { Count: > 0 } brand) request = request with { Brand = BrandLines.Plain(brand, d => Diagnostic?.Invoke(d)) };
        var content = await Attachments.ReadAsync(request.Attachments, fence, request.Language, ct);

        var image = request.Screen?.Screenshot;
        var isReview = request.Kind == RequestKind.RegionSuggestions;
        if (isReview && image is null) throw new BrainException(Say.In(request.Language,
            "Fuse không có ảnh màn hình để nhận xét. Hãy khoanh lại vùng cần xem.",
            "Fuse has no screenshot to review. Circle the area again."), "RegionSuggestions without a screenshot");
        if (isReview && request.Region is { } region) image = RegionImage.Crop(image!, region);
        var measured = isReview ? await _advisor.MeasureAsync(image!, ct) : null;

        List<UiElement> visible = image is null ? [] : [.. request.Screen!.Elements.Where(e => RegionImage.ToImage(image, e.Bounds) is not null)];
        var controls = visible.Take(MaxControls).ToList();

        if (request.Kind == RequestKind.LiveGuidance)
        {
            if (request.Text.Length > 0 && request.Text != _guidanceGoal)
            {
                _guidanceGoal = request.Text;
                _guidanceFindings = request.Text == _asked.Text ? _asked.Findings : null;
                _guidanceSteps.Clear();
            }
            if (_guidanceGoal is null) throw new BrainException(Say.In(request.Language,
                "Hãy nói bạn muốn làm gì để Fuse hướng dẫn từng bước.", "Say what you want to do so Fuse can guide you step by step."), "LiveGuidance without a goal");
            request = request with { Findings = _guidanceFindings = request.Findings ?? _guidanceFindings };
        }
        else
        {
            _asked = (request.Text, request.Findings);
            // Every Fix has the same words, so a new change never continues the steps of an earlier one.
            if (request.Kind == RequestKind.EditPlan) (_guidanceGoal, _guidanceFindings) = (null, null);
        }

        var actionGuide = _actionGuides.GetValueOrDefault(request.Screen?.App.App ?? DesignApp.Unknown);
        // A change Fuse cannot make is guided by hand, one step at a time; "Bước tiếp" carries on from it as live guidance.
        var isByHand = request.Kind == RequestKind.EditPlan && actionGuide is null;
        var isStep = isByHand || request.Kind == RequestKind.LiveGuidance;

        await EnsureProcessAsync(request.Language);
        var knowsNothing = _contextTokens == 0;
        content.Add(Attachments.TextBlock(Prompts.Message(new Prompts.Context(
            request, image, controls, visible.Count - controls.Count, fence, measured, actionGuide,
            _guidanceSteps, _guidanceGoal, knowsNothing ? _history : []))));
        if (image is not null)
        {
            var (mediaType, bytes) = RegionImage.ForModel(image.Png);
            content.Insert(0, Attachments.ImageBlock(mediaType, bytes));
        }

        var reader = new ReplyReader(request, image, controls, _advisor, d => Diagnostic?.Invoke(d));
        var said = new StringBuilder();
        // A step is held back until it is known to keep the rule, so a long one is never shown and then taken back.
        var held = new List<BrainEvent>();
        string? Problem() => GuideStep.Problem(said.ToString(), held.OfType<BrainEvent.Point>().Count(), needsPoint: image is not null, mayBeDone: !isByHand);
        void Emit(IEnumerable<BrainEvent> found)
        {
            foreach (var e in found)
            {
                if (e is BrainEvent.TextDelta t) said.Append(t.Text);
                if (isStep) held.Add(e);
                else events.TryWrite(e);
            }
        }

        var process = _process!;
        _hasUserFiles |= request.Attachments.Count > 0;
        try
        {
            await process.SendAsync(new { type = "user", message = new { role = "user", content } }, _options.SilenceTimeout, ct);
            await ReadAnswerAsync(process, request.Language, text => Emit(reader.Push(text)), e => events.TryWrite(e), ct);
            Emit(reader.Finish());
            if (isStep && Problem() is { } problem)
            {
                Diagnostic?.Invoke($"A step broke the rule ({problem}) and was asked for again.");
                (reader, held) = (new ReplyReader(request, image, controls, _advisor, d => Diagnostic?.Invoke(d)), []);
                said.Clear();
                await process.SendAsync(new { type = "user", message = new { role = "user", content = new[] { Attachments.TextBlock(
                    $"That step broke the rule: {problem}. Write the same step again as one line of fewer than 7 words with exactly one [POINT] tag, and nothing else.{(isByHand ? "" : $" If the goal is already reached, answer {GuideStep.Done} and a line that short.")}") } } },
                    _options.SilenceTimeout, ct);
                await ReadAnswerAsync(process, request.Language, text => Emit(reader.Push(text)), e => events.TryWrite(e), ct);
                Emit(reader.Finish());
                if (Problem() is { } again)
                    throw new BrainException(Say.In(request.Language,
                        "Fuse chưa viết được bước ngắn gọn. Bấm Bước tiếp để thử lại.", "Fuse couldn't write a short step. Press Next step to try again."),
                        $"A step still breaks the rule after one retry ({again}).");
            }
            if (isStep && GuideStep.IsDone(said.ToString()))
            {
                // The mark is for Fuse; the user sees only the words.
                said.Replace(GuideStep.Done, "");
                held = [new BrainEvent.TextDelta(said.ToString().Trim())];
            }
            foreach (var e in held) events.TryWrite(e);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            events.TryComplete(); // the caller is done; only the winding down is left
            await InterruptAsync(process);
            throw;
        }
        catch (Exception e)
        {
            // Whatever went wrong, the next question gets a clean process. This is also how a new sign-in is picked up.
            await StopProcessAsync(kill: true);
            if (e is BrainException) throw;
            throw new BrainException(
                e is TimeoutException
                    ? Say.In(request.Language, "Claude không phản hồi. Kiểm tra mạng rồi thử lại.", "Claude isn't responding. Check your connection, then try again.")
                    : Say.In(request.Language, "Claude Code dừng đột ngột. Hãy hỏi lại.", "Claude Code stopped unexpectedly. Ask again."),
                $"{e.Message}\n{process.Errors}".Trim(), e);
        }

        var answer = said.ToString().Trim();
        _history.Add((request.Text, answer));
        if (_history.Count > RecapTurns) _history.RemoveAt(0);
        if (isByHand)
        {
            (_guidanceGoal, _guidanceFindings) = (request.Text, request.Findings);
            _guidanceSteps.Clear();
        }
        if (isStep) _guidanceSteps.Add(answer);
        if (_contextTokens > _options.ContextTokenLimit) await StopProcessAsync();
    }

    /// <summary>The user argues with a review: one short text exchange, read strictly, with one retry when the reply cannot be read.</summary>
    private async Task<ObjectionReply> ObjectAsync(BrainRequest request, CancellationToken ct)
    {
        if (request.Review is not { } review || review.Flaws.Count == 0 || string.IsNullOrWhiteSpace(request.Text))
            throw new BrainException(Say.In(request.Language,
                "Fuse không biết bạn đang phản đối nhận xét nào. Hãy nhận xét lại rồi viết vào ô bên dưới.",
                "Fuse doesn't know which review you're answering. Review again, then write in the box below it."), "Objection without a review, flaws or text");

        await EnsureProcessAsync(request.Language);
        var process = _process!;
        var fence = "data-" + Guid.NewGuid().ToString("N")[..8];
        var message = Objections.Message(request, fence);
        string? problem = null;
        // This path has no one to approve a search: every tool is refused at once.
        _textOnly = true;
        try
        {
            for (var attempt = 0; attempt < 2; attempt++)
            {
                await process.SendAsync(new { type = "user", message = new { role = "user", content = new[] { Attachments.TextBlock(message) } } }, _options.SilenceTimeout, ct);
                var said = new StringBuilder();
                await ReadAnswerAsync(process, request.Language, text => said.Append(text), _ => { }, ct);
                try
                {
                    var reply = Objections.Read(said.ToString(), review.Flaws.Count, d => Diagnostic?.Invoke(d));
                    _history.Add((request.Text, reply.Text));
                    if (_history.Count > RecapTurns) _history.RemoveAt(0);
                    if (_contextTokens > _options.ContextTokenLimit) await StopProcessAsync();
                    return reply;
                }
                catch (FormatException e)
                {
                    problem = $"{e.Message} The reply has {said.Length} characters.";
                    Diagnostic?.Invoke($"Objection reply unreadable, attempt {attempt + 1}: {problem}");
                    message = Objections.Again;
                }
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            await InterruptAsync(process);
            throw;
        }
        catch (Exception e)
        {
            await StopProcessAsync(kill: true);
            throw new BrainException(
                e is TimeoutException
                    ? Say.In(request.Language, "Claude không phản hồi. Kiểm tra mạng rồi thử lại.", "Claude isn't responding. Check your connection, then try again.")
                    : Say.In(request.Language, "Claude Code dừng đột ngột. Hãy hỏi lại.", "Claude Code stopped unexpectedly. Ask again."),
                $"{e.Message}\n{process.Errors}".Trim(), e);
        }
        finally
        {
            _textOnly = false;
        }
        throw new BrainException(Say.In(request.Language,
            "Fuse chưa đọc được câu trả lời của Claude. Hãy gửi lại ý kiến của bạn.", "Fuse couldn't read Claude's answer. Send your reply again."),
            $"Objection reply unreadable after one retry: {problem}");
    }

    private async Task ReadAnswerAsync(ClaudeProcess process, UiLanguage language, Action<string> onText, Action<BrainEvent> onApproval, CancellationToken ct)
    {
        string? error = null, stopReason = null;
        var hasText = false;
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
                        case "content_block_start" when hasText && Text(e.GetProperty("content_block"), "type") == "text":
                            onText("\n"); // text after a web search is a new sentence
                            break;
                        case "content_block_delta" when Text(e.GetProperty("delta"), "type") == "text_delta":
                            hasText = true;
                            onText(Text(e.GetProperty("delta"), "text")!);
                            break;
                        case "message_delta":
                            stopReason = Text(e.GetProperty("delta"), "stop_reason") ?? stopReason;
                            break;
                    }
                    break;
                case "control_request" when message.GetProperty("request") is var asked && Text(asked, "subtype") == "can_use_tool":
                    await AnswerPermissionAsync(process, Text(message, "request_id")!, asked, onApproval, ct);
                    break;
                case "assistant":
                    error = Text(message, "error") ?? error;
                    break;
                case "result":
                    if (stopReason == "refusal") throw new BrainException(Say.In(language,
                        "Claude từ chối yêu cầu này. Hãy diễn đạt lại hoặc hỏi việc khác.", "Claude declined this request. Rephrase it or ask something else."), "stop_reason refusal");
                    if (stopReason == "max_tokens") throw new BrainException(Say.In(language,
                        "Câu trả lời dài quá nên bị cắt. Hãy hỏi hẹp hơn.", "The answer was too long and got cut off. Ask for less at once."), "stop_reason max_tokens");
                    if (message.GetProperty("is_error").GetBoolean()) throw Failure(error, Text(message, "api_error"), Text(message, "result"), language);
                    return;
            }
        }
    }

    /// <summary>
    /// Text hidden in a file or on the screen could ask Claude to search for private content, which would send it out.
    /// So the user sees the exact words of every search and decides each time, and searching stops once their files are part of the conversation.
    /// </summary>
    private async Task AnswerPermissionAsync(ClaudeProcess process, string id, JsonElement asked, Action<BrainEvent> onApproval, CancellationToken ct)
    {
        var input = asked.GetProperty("input");
        var query = Text(input, "query");
        string? refusal = null;
        if (_textOnly) refusal = "Do not use tools for this answer. Answer from the review alone.";
        else if (Text(asked, "tool_name") != "WebSearch" || query is null) refusal = "This is not available in Fuse. Answer from what you know.";
        else if (_hasUserFiles) refusal = "Fuse does not search the web while the user's files are in the conversation, to keep them private. Say so briefly and answer from what you know.";
        else if (query.Length > MaxQuery || query.Any(char.IsControl)) refusal = $"A search may hold one line of at most {MaxQuery} characters. Search with a few keywords, or answer from what you know.";
        else
        {
            // The wait has no time limit. Cancelling ends it without an answer, so nothing is searched.
            var decision = new TaskCompletionSource<SearchPermission>(TaskCreationOptions.RunContinuationsAsynchronously);
            onApproval(new BrainEvent.SearchApproval(query, permission => decision.TrySetResult(permission)));
            // Any yes is for this search only.
            if (await decision.Task.WaitAsync(ct) == SearchPermission.Deny)
                refusal = "The user chose not to search the web. Do not search again for this question. Answer from what you know and say briefly that you did not search.";
        }
        var allow = refusal is null;
        Diagnostic?.Invoke(query is null ? "A tool Fuse does not offer was refused." : $"A web search of {query.Length} characters was {(allow ? "allowed" : "refused")}.");
        object answer = allow
            // Only the query the user could read is sent, not the site filters Claude may add.
            ? new { behavior = "allow", updatedInput = new { query } }
            : new { behavior = "deny", message = refusal };
        await process.SendAsync(new { type = "control_response", response = new { subtype = "success", request_id = id, response = answer } }, _options.SilenceTimeout, ct);
    }

    internal static BrainException Failure(string? error, string? apiError, string? result, UiLanguage language)
    {
        var message = (error, apiError) switch
        {
            ("authentication_failed" or "oauth_org_not_allowed", _) => Say.In(language,
                "Claude Code chưa đăng nhập. Mở Terminal, gõ claude, đăng nhập rồi thử lại.",
                "Claude Code isn't signed in. Open Terminal, run claude, sign in, then try again."),
            ("rate_limit" or "billing_error", _) => Say.In(language,
                "Bạn đã dùng hết lượt Claude trong lúc này. Chờ hạn mức được làm mới rồi thử lại.",
                "You've reached your Claude usage limit. Wait for it to reset, then try again."),
            (_, "connection_failed") => Say.In(language,
                "Không kết nối được tới Claude. Kiểm tra mạng rồi thử lại.",
                "Couldn't reach Claude. Check your connection, then try again."),
            ("model_not_found", _) => Say.In(language,
                "Tài khoản Claude này không dùng được model Fuse cần. Cập nhật Claude Code hoặc đổi tài khoản.",
                "This Claude account can't use the model Fuse needs. Update Claude Code or switch accounts."),
            ("overloaded" or "server_error", _) => Say.In(language,
                "Claude đang quá tải hoặc gặp sự cố. Thử lại sau ít phút.",
                "Claude is overloaded or having trouble. Try again in a few minutes."),
            _ => Say.In(language, "Claude báo lỗi nên chưa trả lời được. Hãy thử lại.", "Claude reported an error and couldn't answer. Try again."),
        };
        return new BrainException(message, $"{error}/{apiError}: {result}");
    }

    private async Task EnsureProcessAsync(UiLanguage language)
    {
        ObjectDisposedException.ThrowIf(_disposed.IsCancellationRequested, this);
        if (_process is { HasExited: false }) return;
        await StopProcessAsync();
        _process = ClaudeProcess.Start(_options, Prompts.System(_designGuide), "WebSearch", language);
    }

    /// <summary>Stops the running answer but keeps the conversation; a process that does not stop is killed.</summary>
    private async Task InterruptAsync(ClaudeProcess process)
    {
        using var limit = new CancellationTokenSource(_options.InterruptTimeout);
        try
        {
            await process.SendAsync(new { type = "control_request", request_id = Guid.NewGuid().ToString("N"), request = new { subtype = "interrupt" } },
                _options.InterruptTimeout, limit.Token);
            while (await process.ReadAsync(_options.InterruptTimeout, limit.Token) is { } message)
                if (Text(message, "type") == "result") return;
        }
        catch (Exception e) when (e is OperationCanceledException or TimeoutException or IOException or InvalidOperationException or JsonException) { }
        await StopProcessAsync(kill: true);
    }

    private async Task StopProcessAsync(bool kill = false)
    {
        if (_process is not { } process) return;
        _process = null;
        _contextTokens = 0;
        if (kill) process.Kill();
        await process.DisposeAsync();
    }

    private async Task CloseIdleAsync()
    {
        if (!await _turn.WaitAsync(0)) return; // a question is running; its end sets the timer again
        try { await StopProcessAsync(); }
        finally { _turn.Release(); }
    }

    private static string? Text(JsonElement json, string name) =>
        json.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;
    private static int Number(JsonElement json, string name) =>
        json.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number ? value.GetInt32() : 0;

    public async ValueTask DisposeAsync()
    {
        if (_disposed.IsCancellationRequested) return;
        await _disposed.CancelAsync();
        await _turn.WaitAsync();
        try
        {
            // Only once the last turn is over: that turn sets the timer at its end, and failing there would keep the turn taken for good.
            await _idle.DisposeAsync();
            await StopProcessAsync();
        }
        finally { _turn.Release(); }
    }
}

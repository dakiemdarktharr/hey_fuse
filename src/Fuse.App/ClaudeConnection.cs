using Fuse.Brain;
using Fuse.Contracts;

namespace Fuse.App;

/// <summary>What the connection panel needs from Claude Code; <see cref="ClaudeCodeSetup"/> in the app, a fake in tests.</summary>
internal interface IClaudeSetup
{
    Task<ClaudeCodeStatus> CheckAsync(CancellationToken ct);
    Task<ClaudeCodeStatus> InstallAsync(IProgress<double> progress, CancellationToken ct);
    Task<ClaudeCodeStatus> SignInAsync(CancellationToken ct);
}

internal sealed class OfficialClaudeSetup(ClaudeCodeSetup setup) : IClaudeSetup
{
    public Task<ClaudeCodeStatus> CheckAsync(CancellationToken ct) => setup.CheckAsync(ct);
    public Task<ClaudeCodeStatus> InstallAsync(IProgress<double> progress, CancellationToken ct) => setup.InstallAsync(progress, ct);
    public Task<ClaudeCodeStatus> SignInAsync(CancellationToken ct) => setup.SignInAsync(ct);
}

/// <summary>
/// Walks the user from no Claude Code to a signed-in one, one stage at a time in the overlay's panel. Every failure shows what went
/// wrong and a Retry; Later closes the panel and stops what was running.
/// </summary>
internal sealed class ClaudeConnection : IDisposable
{
    private readonly IOverlay _overlay;
    private readonly IClaudeSetup _setup;
    private readonly Action<string> _log;
    private readonly Func<UiLanguage> _language;
    private readonly Lock _lock = new();
    private CancellationTokenSource? _running;
    private Task _job = Task.CompletedTask;

    public ClaudeConnection(IOverlay overlay, IClaudeSetup setup, Func<UiLanguage> language, Action<string> log)
    {
        (_overlay, _setup, _language, _log) = (overlay, setup, language, log);
        overlay.ClaudeSetupChosen += OnChosen;
    }

    /// <summary>The last status seen, for diagnostics; null before the first check.</summary>
    public ClaudeCodeStatus? Status { get; private set; }

    /// <summary>Raised once Claude Code is found and signed in.</summary>
    public event Action<ClaudeCodeStatus>? Ready;

    /// <summary>Raised when the panel is done with: Claude Code is ready, or the user chose Later.</summary>
    public event Action? Finished;

    /// <summary>Anonymous usage events: which stage was reached and which button was pressed.</summary>
    public Action<string, IReadOnlyDictionary<string, object?>?> Track { get; init; } = (_, _) => { };

    /// <summary>For tests: the newest step. Never faults.</summary>
    internal Task Job { get { lock (_lock) return _job; } }

    /// <summary>Checks and shows the stage that needs doing; when nothing does and <paramref name="quietIfReady"/>, shows nothing.</summary>
    public void Open(bool quietIfReady = false) => Run(async ct =>
    {
        if (!quietIfReady) _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Checking));
        var status = await _setup.CheckAsync(ct);
        Show(status, quietIfReady);
    });

    private void OnChosen(ClaudeSetupAction action)
    {
        Track("claude_setup_action", new Dictionary<string, object?> { ["action"] = action });
        switch (action)
        {
            case ClaudeSetupAction.Install:
                Run(async ct =>
                {
                    _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Installing, 0));
                    var status = await _setup.InstallAsync(new Progress(this), ct);
                    Show(status, quietIfReady: false);
                });
                break;
            case ClaudeSetupAction.SignIn:
                Run(async ct =>
                {
                    _overlay.ShowClaudeSetup(new(ClaudeSetupStage.SigningIn));
                    Show(await _setup.SignInAsync(ct), quietIfReady: false);
                });
                break;
            case ClaudeSetupAction.Retry:
                Open();
                break;
            case ClaudeSetupAction.Later:
                lock (_lock) _running?.Cancel();
                _overlay.ShowClaudeSetup(null);
                Finished?.Invoke();
                break;
        }
    }

    private void Show(ClaudeCodeStatus status, bool quietIfReady)
    {
        Status = status;
        Track("claude_setup", new Dictionary<string, object?>
        {
            ["stage"] = !status.Found ? "not_installed" : status.SignedIn switch { true => "ready", false => "not_signed_in", null => "unknown" }, ["quiet"] = quietIfReady,
        });
        if (!status.Found) _overlay.ShowClaudeSetup(new(ClaudeSetupStage.NotInstalled));
        else if (status.SignedIn is null)
        {
            // Claude Code did not answer in time. Asking someone who is signed in to sign in again would be wrong, and at start it is no news.
            _log("Claude Code did not say whether it is signed in.");
            if (quietIfReady) return;
            _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Failed, Problem: _language() == UiLanguage.Vietnamese
                ? "Claude Code trả lời chậm nên chưa biết đã đăng nhập chưa. Bấm Thử lại."
                : "Claude Code is slow to answer, so Fuse can't tell whether you're signed in. Press Retry."));
        }
        else if (status.SignedIn == false) _overlay.ShowClaudeSetup(new(ClaudeSetupStage.NotSignedIn, Version: status.Version));
        else
        {
            if (!quietIfReady) _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Ready, Version: status.Version));
            Ready?.Invoke(status);
            Finished?.Invoke();
        }
    }

    /// <summary>One step at a time: a new one stops the last.</summary>
    private void Run(Func<CancellationToken, Task> step)
    {
        lock (_lock)
        {
            _running?.Cancel();
            var stop = _running = new CancellationTokenSource();
            _job = RunAsync(step, stop.Token);
        }
    }

    private async Task RunAsync(Func<CancellationToken, Task> step, CancellationToken ct)
    {
        try
        {
            await Task.Yield();
            ct.ThrowIfCancellationRequested();
            await step(ct);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            // Later, or a newer step.
        }
        catch (BrainException x)
        {
            _log($"Connecting Claude Code failed: {x.Message}");
            Track("claude_setup", new Dictionary<string, object?> { ["stage"] = "failed" });
            _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Failed, Problem: x.UserMessage));
        }
        catch (Exception x)
        {
            _log($"Connecting Claude Code failed: {x}");
            _overlay.ShowClaudeSetup(new(ClaudeSetupStage.Failed, Problem: _language() == UiLanguage.Vietnamese
                ? $"Không nối được Claude Code: {x.Message}. Bấm Thử lại; nếu vẫn lỗi, gõ \"chẩn đoán\" để chép báo cáo."
                : $"Couldn't connect Claude Code: {x.Message}. Press Retry; if it fails again, type \"diagnose\" to copy a report."));
        }
    }

    /// <summary>Reports the share done straight to the panel, ignoring values the panel would refuse.</summary>
    private sealed class Progress(ClaudeConnection owner) : IProgress<double>
    {
        public void Report(double done)
        {
            if (done is >= 0 and <= 1) owner._overlay.ShowClaudeSetup(new(ClaudeSetupStage.Installing, done));
        }
    }

    public void Dispose()
    {
        _overlay.ClaudeSetupChosen -= OnChosen;
        lock (_lock) _running?.Cancel();
    }
}

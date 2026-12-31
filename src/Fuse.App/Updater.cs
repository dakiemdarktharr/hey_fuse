using System.IO;
using Velopack;
using Velopack.Locators;
using Velopack.Logging;
using Velopack.Sources;

namespace Fuse.App;

/// <summary>Where new versions come from, so tests can stand in for Velopack and the network.</summary>
internal interface IUpdateFeed
{
    /// <summary>False when Fuse runs from a build folder instead of an installation: there is nothing to update.</summary>
    bool IsInstalled { get; }
    /// <summary>A version downloaded earlier and not yet applied.</summary>
    string? Downloaded { get; }
    /// <summary>The newest version if it is newer than this one, otherwise null.</summary>
    Task<string?> CheckAsync(CancellationToken ct);
    /// <summary>Downloads the version the last check found.</summary>
    Task DownloadAsync(CancellationToken ct);
    /// <summary>Starts the updater, which waits for Fuse to exit, installs the downloaded version and, if asked, opens it.</summary>
    void ApplyAfterExit(bool restart);
}

/// <summary>
/// Keeps Fuse up to date without asking: checks at start and every few hours, downloads quietly, and installs when the user
/// chooses the tray item or quits. Never while a job runs. A check that fails is only logged, because being offline is normal.
/// </summary>
internal sealed class Updater(
    IUpdateFeed feed, Func<Task> currentJob, Action<string> log, Action<string> warn, Action exit,
    Func<TimeSpan, CancellationToken, Task>? wait = null, Action<string>? tellNextStart = null) : IDisposable
{
    public static readonly TimeSpan Interval = TimeSpan.FromHours(6);

    private readonly CancellationTokenSource _stop = new();
    private readonly HashSet<string> _warned = [];
    /// <summary>One check at a time: Velopack refuses a second download while one runs, which would read as a broken connection.</summary>
    private readonly SemaphoreSlim _checking = new(1, 1);
    private readonly Func<TimeSpan, CancellationToken, Task> _wait = wait ?? Task.Delay;
    private volatile string? _ready;
    private int _applying;

    /// <summary>The downloaded version waiting to be installed.</summary>
    public string? ReadyVersion => _ready;

    /// <summary>The tray item that installs it, or null when there is none.</summary>
    public string? MenuItem => _ready is { } v ? $"Update to {v}" : null;

    /// <summary>Raised once for each version that becomes ready, from a background thread.</summary>
    public event Action<string>? Ready;

    /// <summary>The background loop, for tests.</summary>
    internal Task Running { get; private set; } = Task.CompletedTask;

    public void Start() => Running = Task.Run(() => RunAsync(_stop.Token));

    private async Task RunAsync(CancellationToken ct)
    {
        if (!feed.IsInstalled)
        {
            log("Updates: Fuse is not installed, so it does not update itself.");
            return;
        }
        if (feed.Downloaded is { } downloaded) MarkReady(downloaded);
        try
        {
            while (true)
            {
                await CheckOnceAsync(ct);
                await _wait(Interval, ct);
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
    }

    /// <returns>False when the check or the download failed, so it is not known to be the newest version or not ready.</returns>
    internal async Task<bool> CheckOnceAsync(CancellationToken ct)
    {
        await _checking.WaitAsync(ct);
        try
        {
            return await CheckAloneAsync(ct);
        }
        finally
        {
            _checking.Release();
        }
    }

    private async Task<bool> CheckAloneAsync(CancellationToken ct)
    {
        await IdleAsync(ct);
        string? version;
        try
        {
            version = await feed.CheckAsync(ct);
        }
        catch (Exception e) when (!IsStopped(e, ct))
        {
            log($"Updates: the check failed, trying again in {Interval.TotalHours:0} hours. {e.Message}");
            return false;
        }
        if (version is null || version == _ready) return true;

        log($"Updates: downloading {version}.");
        try
        {
            await feed.DownloadAsync(ct);
        }
        catch (Exception e) when (!IsStopped(e, ct))
        {
            log($"Updates: downloading {version} failed. {e}");
            WarnOnce("download " + version, $"Fuse could not download update {version}. It will try again later; if this keeps happening, check the internet connection and free disk space.");
            return false;
        }
        MarkReady(version);
        return true;
    }

    /// <summary>A server that does not answer in time also ends in a cancelled task, but that is a failure like any other.</summary>
    private static bool IsStopped(Exception e, CancellationToken ct) => e is OperationCanceledException && ct.IsCancellationRequested;

    /// <summary>The tray item: installs and reopens Fuse once the current job is done.</summary>
    public async Task RestartIntoUpdateAsync()
    {
        if (_ready is not { } version) return;
        await IdleAsync(_stop.Token);
        if (!TryApply(restart: true)) return;
        exit();
    }

    /// <summary>Called as Fuse quits: the update is installed after it has closed.</summary>
    public void ApplyOnExit()
    {
        if (_ready is not null) TryApply(restart: false);
    }

    private bool TryApply(bool restart)
    {
        if (Interlocked.Exchange(ref _applying, 1) == 1) return false;
        try
        {
            feed.ApplyAfterExit(restart);
            log($"Updates: {_ready} will be installed when Fuse closes.");
            return true;
        }
        catch (Exception e)
        {
            _applying = 0;
            log($"Updates: installing {_ready} failed. {e}");
            var message = $"Fuse could not install update {_ready}. Quit Fuse and open it again to retry.";
            // Each click deserves an answer. While quitting nothing can be shown any more, so the next start says it.
            if (restart) warn(message);
            else tellNextStart?.Invoke(message);
            return false;
        }
    }

    private void MarkReady(string version)
    {
        _ready = version;
        log($"Updates: {version} is ready.");
        lock (_warned)
            if (!_warned.Add("ready " + version)) return;
        Ready?.Invoke(version);
    }

    /// <summary>Nothing new starts while the user is waiting for an answer or a change.</summary>
    private async Task IdleAsync(CancellationToken ct)
    {
        for (var job = currentJob(); !job.IsCompleted; job = currentJob())
            await job.ContinueWith(_ => { }, ct, TaskContinuationOptions.None, TaskScheduler.Default);
    }

    private void WarnOnce(string key, string message)
    {
        lock (_warned)
            if (!_warned.Add(key)) return;
        warn(message);
    }

    /// <summary>Stops checking. The token source is not disposed, so a late tray click finds it still usable.</summary>
    public void Dispose() => _stop.Cancel();
}

/// <summary>Velopack, reading from GitHub Releases, or from a folder named in FUSE_UPDATE_FEED.</summary>
internal sealed class VelopackFeed(UpdateManager manager, bool hasSource) : IUpdateFeed
{
    public const string Repository = "https://github.com/dakiemdarktharr/hey_fuse", FeedVariable = "FUSE_UPDATE_FEED";

    private UpdateInfo? _found;

    /// <summary>Whether updates may come from this folder: only a full path on a drive of this PC, so nobody on the network can hand Fuse a new version.</summary>
    internal static bool IsOnThisPc(string folder) => Path.IsPathFullyQualified(folder) && Path.GetPathRoot(folder) is { Length: 3 } root
        && char.IsAsciiLetter(root[0]) && new DriveInfo(root).DriveType != DriveType.Network;

    /// <summary>
    /// Updates come from GitHub, or from the folder in <see cref="FeedVariable"/> when that is on this PC. Diagnose shows which.
    /// The full edition takes them only from a folder: on GitHub is the launch edition, which would take most of Fuse away.
    /// </summary>
    public static VelopackFeed Create() => Environment.GetEnvironmentVariable(FeedVariable) is { Length: > 0 } folder && IsOnThisPc(folder)
        ? new(new UpdateManager(new SimpleFileSource(new DirectoryInfo(folder))), hasSource: true)
        : new(new UpdateManager(new GithubSource(Repository, null, false)), hasSource: ReadsGitHub(Edition.IsLaunch));

    internal static bool ReadsGitHub(bool isLaunch) => isLaunch;

    /// <summary>False when this Fuse is only ever updated by hand.</summary>
    public bool HasSource => hasSource;

    public bool IsInstalled => manager.IsInstalled;
    public string? Downloaded => manager.UpdatePendingRestart?.Version.ToString();

    /// <summary>The folder that holds this installation's versions, or null when not installed.</summary>
    public string? InstallFolder => manager.IsInstalled && VelopackLocator.IsCurrentSet ? VelopackLocator.Current.RootAppDir : null;

    public async Task<string?> CheckAsync(CancellationToken ct)
    {
        if (!hasSource) return null;
        _found = await manager.CheckForUpdatesAsync().WaitAsync(ct);
        return _found?.TargetFullRelease.Version.ToString();
    }

    public Task DownloadAsync(CancellationToken ct) => manager.DownloadUpdatesAsync(_found!, null, ct);

    public void ApplyAfterExit(bool restart) => manager.WaitExitThenApplyUpdates(manager.UpdatePendingRestart, silent: true, restart: restart);
}

/// <summary>Sends Velopack's messages to Fuse's log, except the chatty ones.</summary>
internal sealed class VelopackLog(Log log) : IVelopackLogger
{
    public void Log(VelopackLogLevel logLevel, string? message, Exception? exception)
    {
        if (logLevel is VelopackLogLevel.Trace or VelopackLogLevel.Debug) return;
        log.Write($"Velopack {logLevel}: {message}{(exception is null ? "" : " " + exception)}");
    }
}

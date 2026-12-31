using System.IO;
using System.Net.Http;

namespace Fuse.App.Tests;

public class UpdaterTests
{
    private sealed class FakeFeed : IUpdateFeed
    {
        public bool IsInstalled { get; set; } = true;
        public string? Downloaded { get; set; }
        public string? Newest { get; set; }
        public Exception? CheckFails { get; set; }
        public Exception? DownloadFails { get; set; }
        public Exception? ApplyFails { get; set; }
        public Task Downloading { get; set; } = Task.CompletedTask;
        public int Checks, Downloads;
        public List<bool> Applied { get; } = [];

        public Task<string?> CheckAsync(CancellationToken ct)
        {
            Checks++;
            return CheckFails is null ? Task.FromResult(Newest) : Task.FromException<string?>(CheckFails);
        }

        public Task DownloadAsync(CancellationToken ct)
        {
            Downloads++;
            return DownloadFails is null ? Downloading : Task.FromException(DownloadFails);
        }

        public void ApplyAfterExit(bool restart)
        {
            if (ApplyFails is not null) throw ApplyFails;
            Applied.Add(restart);
        }
    }

    private readonly FakeFeed _feed = new();
    private readonly List<string> _log = [], _warnings = [];
    private Task _job = Task.CompletedTask;
    private int _exits;

    private Updater Create(Func<TimeSpan, CancellationToken, Task>? wait = null) => new(
        _feed, () => _job, _log.Add, _warnings.Add, () => _exits++, wait);

    [Theory]
    [InlineData(@"C:\feed", true)]
    [InlineData(@"\\server\share\feed", false)]
    [InlineData("//server/share/feed", false)]
    [InlineData(@"\\?\UNC\server\share", false)]
    [InlineData("feed", false)]
    [InlineData(@"C:feed", false)]
    [InlineData(@"\feed", false)]
    public void Updates_come_from_a_folder_only_when_it_is_on_this_pc(string folder, bool allowed) => Assert.Equal(allowed, VelopackFeed.IsOnThisPc(folder));

    [Fact]
    public async Task A_new_version_is_downloaded_quietly_and_offered_in_the_tray()
    {
        _feed.Newest = "1.2.3";
        using var updater = Create();
        var ready = 0;
        updater.Ready += _ => ready++;
        Assert.Null(updater.MenuItem);

        await updater.CheckOnceAsync(default);

        Assert.Equal((1, 1, 1), (_feed.Checks, _feed.Downloads, ready));
        Assert.Equal("Update to 1.2.3", updater.MenuItem);
        Assert.Equal("Update to 1.2.3", updater.MenuItem);
        Assert.Empty(_warnings);
    }

    [Fact]
    public async Task Nothing_new_means_nothing_to_show()
    {
        using var updater = Create();
        Assert.True(await updater.CheckOnceAsync(default));
        Assert.Equal((1, 0), (_feed.Checks, _feed.Downloads));
        Assert.Null(updater.MenuItem);
    }

    [Fact]
    public async Task A_check_waits_until_the_job_is_done()
    {
        _feed.Newest = "1.2.3";
        var job = new TaskCompletionSource();
        _job = job.Task;
        using var updater = Create();

        var checking = updater.CheckOnceAsync(default);
        await Task.Delay(50);
        Assert.Equal(0, _feed.Checks);

        // The next job starts as soon as this one ends: still wait.
        var next = new TaskCompletionSource();
        _job = next.Task;
        job.SetResult();
        await Task.Delay(50);
        Assert.Equal(0, _feed.Checks);

        next.SetResult();
        await checking;
        Assert.Equal(1, _feed.Checks);
    }

    [Fact]
    public async Task Offline_is_logged_and_shows_nothing()
    {
        _feed.CheckFails = new HttpRequestException("No such host is known.");
        using var updater = Create();
        Assert.False(await updater.CheckOnceAsync(default)); // so "update" never claims this is the newest version
        await updater.CheckOnceAsync(default);
        Assert.Empty(_warnings);
        Assert.Equal(2, _log.Count(l => l.Contains("No such host")));
        Assert.Null(updater.MenuItem);
    }

    [Fact]
    public async Task A_server_that_does_not_answer_in_time_does_not_end_the_checks()
    {
        _feed.CheckFails = new TaskCanceledException("The request was canceled due to the configured HttpClient.Timeout.", new TimeoutException());
        var waits = 0;
        using var updater = Create((_, ct) => ++waits < 3 ? Task.CompletedTask : Task.Delay(Timeout.Infinite, ct));
        updater.Start();
        await WaitUntil(() => _feed.Checks == 3);

        // Asked for by hand, it is answered too.
        Assert.False(await updater.CheckOnceAsync(default));
        _feed.CheckFails = null;
        _feed.Newest = "1.2.3";
        _feed.DownloadFails = new TaskCanceledException("The request was canceled due to the configured HttpClient.Timeout.");
        Assert.False(await updater.CheckOnceAsync(default));
        Assert.Contains("1.2.3", Assert.Single(_warnings));
    }

    [Fact]
    public async Task Asking_for_an_update_while_it_is_being_downloaded_waits_for_that_download()
    {
        _feed.Newest = "1.2.3";
        var download = new TaskCompletionSource();
        _feed.Downloading = download.Task;
        using var updater = Create();
        var background = updater.CheckOnceAsync(default);
        var asked = updater.CheckOnceAsync(default);
        Assert.Equal(1, _feed.Downloads);
        Assert.False(asked.IsCompleted);

        download.SetResult();
        Assert.True(await background);
        Assert.True(await asked);
        Assert.Equal(1, _feed.Downloads);
        Assert.Empty(_warnings);
    }

    [Fact]
    public async Task A_failed_download_says_so_once()
    {
        _feed.Newest = "1.2.3";
        _feed.DownloadFails = new IOException("There is not enough space on the disk.");
        using var updater = Create();
        Assert.False(await updater.CheckOnceAsync(default));
        await updater.CheckOnceAsync(default);

        Assert.Equal(2, _feed.Downloads);
        Assert.Contains("1.2.3", Assert.Single(_warnings));
        Assert.Null(updater.MenuItem);

        // A later version that fails is news again.
        _feed.Newest = "1.2.4";
        await updater.CheckOnceAsync(default);
        Assert.Equal(2, _warnings.Count);

        _feed.DownloadFails = null;
        await updater.CheckOnceAsync(default);
        Assert.Equal("Update to 1.2.4", updater.MenuItem);
    }

    [Fact]
    public async Task A_ready_version_is_not_downloaded_or_announced_again()
    {
        _feed.Newest = "1.2.3";
        using var updater = Create();
        var announced = new List<string>();
        updater.Ready += announced.Add;
        await updater.CheckOnceAsync(default);
        await updater.CheckOnceAsync(default);
        Assert.Equal(1, _feed.Downloads);

        _feed.Newest = "1.2.4";
        await updater.CheckOnceAsync(default);
        Assert.Equal(["1.2.3", "1.2.4"], announced);
    }

    [Fact]
    public async Task Checks_at_start_and_every_six_hours()
    {
        var waits = new List<TimeSpan>();
        var nextWait = new TaskCompletionSource();
        var waited = new SemaphoreSlim(0);
        using var updater = Create((time, ct) =>
        {
            waits.Add(time);
            waited.Release();
            return nextWait.Task.WaitAsync(ct);
        });
        updater.Start();

        Assert.True(await waited.WaitAsync(5000));
        Assert.Equal(1, _feed.Checks);
        var first = nextWait;
        nextWait = new();
        first.SetResult();
        Assert.True(await waited.WaitAsync(5000));
        Assert.Equal(2, _feed.Checks);
        Assert.All(waits, w => Assert.Equal(TimeSpan.FromHours(6), w));

        updater.Dispose();
        await updater.Running;
    }

    [Fact]
    public async Task An_update_downloaded_before_is_offered_at_once()
    {
        _feed.Downloaded = "1.2.3";
        var gate = new TaskCompletionSource();
        using var updater = Create((_, ct) => gate.Task.WaitAsync(ct));
        updater.Start();
        await WaitUntil(() => _feed.Checks == 1);
        Assert.Equal("Update to 1.2.3", updater.MenuItem);
        Assert.Equal(0, _feed.Downloads);
    }

    [Fact]
    public async Task Not_installed_means_no_checks()
    {
        _feed.IsInstalled = false;
        using var updater = Create();
        updater.Start();
        await updater.Running;
        Assert.Equal(0, _feed.Checks);
        Assert.Contains(_log, l => l.Contains("not installed"));
    }

    [Fact]
    public async Task The_tray_item_restarts_into_the_update_after_the_job()
    {
        _feed.Newest = "1.2.3";
        using var updater = Create();
        await updater.CheckOnceAsync(default);
        var job = new TaskCompletionSource();
        _job = job.Task;

        var restarting = updater.RestartIntoUpdateAsync();
        await Task.Delay(50);
        Assert.Empty(_feed.Applied);
        Assert.Equal(0, _exits);

        job.SetResult();
        await restarting;
        Assert.Equal([true], _feed.Applied);
        Assert.Equal(1, _exits);

        // Quitting next must not start a second updater.
        updater.ApplyOnExit();
        Assert.Single(_feed.Applied);
    }

    [Fact]
    public async Task A_failed_install_answers_every_click_and_keeps_Fuse_running()
    {
        _feed.Newest = "1.2.3";
        _feed.ApplyFails = new InvalidOperationException("Update.exe not found");
        using var updater = Create();
        await updater.CheckOnceAsync(default);
        await updater.RestartIntoUpdateAsync();
        await updater.RestartIntoUpdateAsync();
        Assert.Equal(0, _exits);
        Assert.Equal(2, _warnings.Count);
        Assert.Contains("1.2.3", _warnings[0]);
    }

    [Fact]
    public async Task An_install_that_fails_while_quitting_is_said_at_the_next_start()
    {
        _feed.Newest = "1.2.3";
        _feed.ApplyFails = new InvalidOperationException("Update.exe not found");
        List<string> next = [];
        using var updater = new Updater(_feed, () => _job, _log.Add, _warnings.Add, () => _exits++, tellNextStart: next.Add);
        await updater.CheckOnceAsync(default);
        updater.ApplyOnExit();
        Assert.Empty(_warnings);
        Assert.Contains("1.2.3", Assert.Single(next));
    }

    [Fact]
    public async Task Quitting_installs_a_ready_update_without_reopening()
    {
        using var updater = Create();
        updater.ApplyOnExit();
        Assert.Empty(_feed.Applied);

        _feed.Newest = "1.2.3";
        await updater.CheckOnceAsync(default);
        updater.ApplyOnExit();
        Assert.Equal([false], _feed.Applied);
        Assert.Equal(0, _exits);
    }

    private static async Task WaitUntil(Func<bool> condition)
    {
        for (var i = 0; i < 100 && !condition(); i++) await Task.Delay(20);
        Assert.True(condition());
    }
}

public class VoiceModelsTests : IDisposable
{
    private readonly DirectoryInfo _root = Directory.CreateTempSubdirectory("fuse-app-tests-");
    private readonly List<string> _log = [];

    private string Program => Path.Combine(_root.FullName, "current");
    private string Install => _root.FullName;

    public void Dispose() => _root.Delete(recursive: true);

    [Fact]
    public void Installed_models_live_next_to_the_program_folder()
    {
        Assert.Equal(Path.Combine(Install, "models"), VoiceModels.Folder(null, Program, Install));
        Assert.Equal(Path.Combine(Program, "models"), VoiceModels.Folder(null, Program, null));
        Assert.Equal(@"E:\voice", VoiceModels.Folder(@"E:\voice", Program, Install));
    }

    [Fact]
    public void Models_from_an_older_version_are_moved_out_of_the_program_folder()
    {
        Directory.CreateDirectory(Path.Combine(Program, "models", "whisper"));
        File.WriteAllText(Path.Combine(Program, "models", "whisper", "model.bin"), "weights");
        var target = Path.Combine(Install, "models");
        Directory.CreateDirectory(target); // empty, as left by an interrupted download

        Assert.Equal(target, VoiceModels.MoveOld(Program, target, _log.Add));
        Assert.Equal("weights", File.ReadAllText(Path.Combine(target, "whisper", "model.bin")));
        Assert.False(Directory.Exists(Path.Combine(Program, "models")));
    }

    [Fact]
    public void Models_already_in_place_are_kept()
    {
        Directory.CreateDirectory(Path.Combine(Program, "models"));
        File.WriteAllText(Path.Combine(Program, "models", "old.bin"), "old");
        var target = Path.Combine(Install, "models");
        Directory.CreateDirectory(target);
        File.WriteAllText(Path.Combine(target, "new.bin"), "new");

        Assert.Equal(target, VoiceModels.MoveOld(Program, target, _log.Add));
        Assert.True(File.Exists(Path.Combine(target, "new.bin")));
        Assert.Single(_log);
    }

    [Fact]
    public void Nothing_to_move_when_not_installed_or_no_models()
    {
        var inPlace = Path.Combine(Program, "models");
        Assert.Equal(inPlace, VoiceModels.MoveOld(Program, inPlace, _log.Add));
        Assert.Equal(Path.Combine(Install, "models"), VoiceModels.MoveOld(Program, Path.Combine(Install, "models"), _log.Add));
        Assert.Empty(_log);
    }

    [Fact]
    public void A_folder_that_cannot_be_moved_is_used_where_it_is()
    {
        var old = Path.Combine(Program, "models");
        Directory.CreateDirectory(old);
        using var locked = File.Open(Path.Combine(old, "model.bin"), FileMode.Create, FileAccess.ReadWrite, FileShare.None);
        Assert.Equal(old, VoiceModels.MoveOld(Program, Path.Combine(Install, "models"), _log.Add));
        Assert.Contains("could not move", Assert.Single(_log));
    }
}

using System.Diagnostics;
using System.IO;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

/// <summary>Installing and signing in, with FakeClaude standing in for both the installer and Claude Code. Nothing is downloaded.</summary>
public sealed class SetupTests : IDisposable
{
    private readonly string _home = Path.Combine(AppContext.BaseDirectory, "setup-" + Guid.NewGuid().ToString("N"));
    private static readonly string Fake = Path.Combine(AppContext.BaseDirectory, "FakeClaude.exe");

    public SetupTests() => Directory.CreateDirectory(_home);

    public void Dispose()
    {
        for (var i = 0; i < 20; i++)
        {
            try { Directory.Delete(_home, recursive: true); return; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Thread.Sleep(200); } // a stopped program may still hold a file
        }
    }

    private ClaudeCodeSetup Setup(string mode = "installed", long free = long.MaxValue, TimeSpan? install = null, TimeSpan? signIn = null, string? claude = null) =>
        new(new BrainOptions { ClaudePath = claude, WorkingDirectory = _home },
            new ClaudeCodeSetup.Installer(Fake, ["fake-install", _home, mode], _home, 1_000_000, _ => free,
                install ?? TimeSpan.FromSeconds(30), signIn ?? TimeSpan.FromSeconds(30), TimeSpan.FromMilliseconds(100), SearchPath: false));

    private sealed class Steps : IProgress<double>
    {
        public List<double> Values { get; } = [];
        public void Report(double value) { lock (Values) Values.Add(value); }
    }

    [Fact]
    public async Task The_installer_runs_hidden_and_the_new_program_is_found_without_a_restart()
    {
        var setup = Setup();
        var lines = new List<string>();
        setup.Output += lines.Add;
        var steps = new Steps();
        var status = await setup.InstallAsync(steps);

        Assert.Equal(new ClaudeCodeStatus(true, "2.1.346", true, null), status);
        Assert.Equal(Path.Combine(_home, ".local", "bin", "claude.exe"), ClaudeProcess.Find(_home));
        Assert.Equal($"> {setup.InstallCommand}", lines[0]);
        Assert.Contains(lines, l => l.Contains("Installation complete"));
        Assert.Equal((0.0, 1.0), (steps.Values[0], steps.Values[^1]));
        Assert.Contains(steps.Values, v => v is > 0 and <= 0.9); // the download was measured as it grew
        Assert.Contains(0.95, steps.Values);
        Assert.Equal(steps.Values.Order(), steps.Values);
    }

    [Fact]
    public void Fuse_runs_the_command_from_Anthropics_setup_page_in_PowerShell()
    {
        var command = new ClaudeCodeSetup().InstallCommand;
        Assert.EndsWith("powershell.exe\" -NoProfile -NonInteractive -Command \"irm https://claude.ai/install.ps1 | iex\"", command);
        Assert.DoesNotContain("npm", command);
        Assert.DoesNotContain("RunAs", command);
    }

    [Theory]
    [InlineData("region", "region")]
    [InlineData("broken", "didn't install")]
    [InlineData("nothing", "can't run")]
    public async Task A_failed_install_says_what_to_do(string mode, string message)
    {
        var lines = new List<string>();
        var setup = Setup(mode);
        setup.Output += lines.Add;
        var failed = await Assert.ThrowsAsync<BrainException>(() => setup.InstallAsync(null));
        Assert.Contains(message, failed.UserMessage);
        Assert.Contains("fake-install", failed.Message);
        if (mode != "nothing") Assert.Contains(lines, l => l.Contains("exit code 1"));
    }

    [Fact]
    public async Task Too_little_disk_space_stops_before_downloading()
    {
        var failed = await Assert.ThrowsAsync<BrainException>(() => Setup(free: 300L * 1024 * 1024).InstallAsync(null));
        Assert.Contains("300 MB", failed.UserMessage);
        Assert.False(Directory.Exists(Path.Combine(_home, ".claude")));
    }

    [Fact]
    public async Task A_stopped_install_leaves_no_download_behind()
    {
        var downloads = Path.Combine(_home, ".claude", "downloads");
        using var cancel = new CancellationTokenSource();
        var install = Setup("hang").InstallAsync(null, cancel.Token);
        await UntilAsync(() => Directory.Exists(downloads) && Directory.GetFiles(downloads).Length > 0);
        cancel.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => install);
        Assert.Empty(Directory.GetFiles(downloads));

        var slow = await Assert.ThrowsAsync<BrainException>(() => Setup("hang", install: TimeSpan.FromSeconds(3)).InstallAsync(null));
        Assert.Contains("too long", slow.UserMessage);
        Assert.Empty(Directory.GetFiles(downloads));
    }

    /// <summary>On a busy PC a program can take seconds to start.</summary>
    private static async Task UntilAsync(Func<bool> done)
    {
        for (var i = 0; i < 600 && !done(); i++) await Task.Delay(50);
        Assert.True(done());
    }

    /// <summary>The thread of an app that quits: from then on nothing handed to it runs.</summary>
    private sealed class AppThread : SynchronizationContext
    {
        public volatile bool HasQuit;
        public override void Post(SendOrPostCallback d, object? state) { if (!HasQuit) base.Post(d, state); }
    }

    [Fact]
    public async Task Quitting_during_an_install_stops_the_installer()
    {
        var app = new AppThread();
        using var cancel = new CancellationTokenSource();
        var before = SynchronizationContext.Current;
        SynchronizationContext.SetSynchronizationContext(app);
        try { _ = Setup("hang").InstallAsync(null, cancel.Token); }
        finally { SynchronizationContext.SetSynchronizationContext(before); }
        var pid = Path.Combine(_home, "installer-pid.txt");
        await UntilAsync(() => File.Exists(pid));
        using var installer = Process.GetProcessById(int.Parse(File.ReadAllText(pid)));
        try
        {
            app.HasQuit = true;
            cancel.Cancel();
            Assert.True(installer.WaitForExit(5000));
        }
        finally
        {
            if (!installer.HasExited) installer.Kill();
        }
    }

    private void Answers(string probe, string login)
    {
        File.WriteAllText(Path.Combine(_home, "probe.txt"), probe);
        File.WriteAllText(Path.Combine(_home, "login.txt"), login);
        File.Delete(Path.Combine(_home, "page-seen.txt"));
    }

    [Theory]
    [InlineData("ok")]
    [InlineData("stay")] // the sign-in program keeps running after success, and is stopped
    public async Task Sign_in_returns_once_Claude_Code_says_signed_in(string login)
    {
        Answers("signed-out", login);
        var setup = Setup(claude: Fake);
        var pages = new List<Uri>();
        var said = new List<string>();
        setup.Output += said.Add;
        setup.SignInPageShown += page =>
        {
            pages.Add(page);
            File.WriteAllText(Path.Combine(_home, "page-seen.txt"), ""); // lets the fake sign-in succeed
        };
        var status = await setup.SignInAsync();
        Assert.True(status.SignedIn);
        Assert.Equal("claude.ai", pages.Single().Host);
        // The address is a key to the account, and what the program says is logged.
        Assert.Contains(said, line => line.Contains("<link>"));
        Assert.DoesNotContain(said, line => line.Contains("https://claude.ai/oauth"));
    }

    [Fact]
    public async Task Someone_already_signed_in_is_not_asked_again()
    {
        Answers("signed-in", "fail");
        Assert.True((await Setup(claude: Fake).SignInAsync()).SignedIn);
    }

    [Fact]
    public async Task A_sign_in_that_fails_or_never_ends_says_what_to_do()
    {
        Answers("signed-out", "fail");
        Assert.Contains("Press", (await Assert.ThrowsAsync<BrainException>(() => Setup(claude: Fake).SignInAsync())).UserMessage);

        Answers("signed-out", "wait");
        var clock = Stopwatch.StartNew();
        Assert.Contains("5 minutes", (await Assert.ThrowsAsync<BrainException>(() => Setup(claude: Fake, signIn: TimeSpan.FromSeconds(2)).SignInAsync())).UserMessage);
        Assert.InRange(clock.Elapsed.TotalSeconds, 1.5, 15);

        using var cancel = new CancellationTokenSource(TimeSpan.FromSeconds(1));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => Setup(claude: Fake).SignInAsync(cancel.Token));
    }

    [Fact]
    public async Task Sign_in_without_Claude_Code_asks_to_install_first() =>
        Assert.Contains("Press Install", (await Assert.ThrowsAsync<BrainException>(() => Setup().SignInAsync())).UserMessage);
}

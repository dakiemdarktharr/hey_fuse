using System.Diagnostics;
using System.IO;

namespace Fuse.Brain.Tests;

/// <summary>The diagnostics probe, against FakeClaude: no prompt is ever sent, so these cost nothing.</summary>
public class ProbeTests
{
    private static async Task<ClaudeCodeStatus> Probe(string? answer, string? path = null)
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "probe-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            if (answer is not null) File.WriteAllText(Path.Combine(folder, "probe.txt"), answer);
            await using var brain = TestData.Brain(o => o with { WorkingDirectory = folder, ClaudePath = path ?? o.ClaudePath });
            return await brain.ProbeAsync();
        }
        finally
        {
            Directory.Delete(folder, recursive: true);
        }
    }

    [Fact]
    public async Task Found_with_its_version_and_signed_in() =>
        Assert.Equal(new ClaudeCodeStatus(true, "2.1.346", true, null), await Probe("signed-in"));

    [Fact]
    public async Task Found_but_signed_out() =>
        Assert.Equal(new ClaudeCodeStatus(true, "2.1.346", false, null), await Probe("signed-out"));

    [Fact]
    public async Task A_program_that_fails_is_found_without_a_version()
    {
        var status = await Probe("broken");
        Assert.Equal((true, null, null), (status.Found, status.Version, status.SignedIn));
        Assert.Contains("exit code 1", status.Problem);
    }

    [Fact]
    public async Task A_status_that_cannot_be_read_leaves_sign_in_unknown()
    {
        var status = await Probe("garbled");
        Assert.Equal((true, "2.1.346", null), (status.Found, status.Version, status.SignedIn));
        Assert.NotNull(status.Problem);
    }

    [Fact]
    public async Task A_check_nobody_waits_for_leaves_no_program_behind()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "probe-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        File.WriteAllText(Path.Combine(folder, "probe.txt"), "stuck");
        await using var brain = TestData.Brain(o => o with { WorkingDirectory = folder });
        using var cancel = new CancellationTokenSource();
        var probe = brain.ProbeAsync(cancel.Token);
        var started = Path.Combine(folder, "pid.txt");
        while (!File.Exists(started) && !probe.IsCompleted) await Task.Delay(10);
        using var program = Process.GetProcessById(int.Parse(File.ReadAllText(started)));
        await cancel.CancelAsync();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => probe);
        Assert.True(program.WaitForExit(10_000));
        Directory.Delete(folder, recursive: true);
    }

    [Fact]
    public void Only_whole_paths_on_PATH_are_searched()
    {
        var name = "planted-" + Guid.NewGuid().ToString("N") + ".exe";
        var real = Directory.CreateTempSubdirectory("fuse-path-").FullName;
        var here = Path.Combine(Environment.CurrentDirectory, name);
        try
        {
            File.WriteAllText(here, "");
            Assert.Null(ClaudeProcess.OnPath(name, $".; ;;{Path.GetPathRoot(here)![..2]};\\"));
            Assert.Null(ClaudeProcess.OnPath(name, null));
            File.WriteAllText(Path.Combine(real, name), "");
            Assert.Equal(Path.Combine(real, name), ClaudeProcess.OnPath(name, $".;{real}"));
        }
        finally
        {
            File.Delete(here);
            Directory.Delete(real, recursive: true);
        }
    }

    [Fact]
    public async Task Missing()
    {
        var status = await Probe(null, Path.Combine(AppContext.BaseDirectory, "nowhere", "claude.exe"));
        Assert.Equal((false, null, null), (status.Found, status.Version, status.SignedIn));
    }

    [Fact]
    public async Task Only_the_sign_in_flag_is_kept() =>
        Assert.DoesNotContain("example.com", (await Probe("signed-in")).ToString());
}

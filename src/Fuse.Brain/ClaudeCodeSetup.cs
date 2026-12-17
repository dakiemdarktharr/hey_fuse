using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>
/// Installs Claude Code with Anthropic's official Windows installer and starts Claude Code's own sign-in, so nobody needs a terminal.
/// Fuse never reads, copies or stores the sign-in: Claude Code keeps it, and Fuse only asks whether there is one.
/// </summary>
public sealed partial class ClaudeCodeSetup
{
    /// <summary>The command from Anthropic's setup page (code.claude.com/docs/en/setup), for PowerShell. It needs no administrator rights.</summary>
    public const string OfficialCommand = "irm https://claude.ai/install.ps1 | iex";

    /// <summary>The download is about 310 MB, then the same again once installed.</summary>
    private const long NeededBytes = 800L * 1024 * 1024;

    private readonly BrainOptions _options;
    private readonly Installer _installer;
    private readonly Func<UiLanguage> _language;

    /// <summary>How the installer is run. Tests swap the program; Fuse uses <see cref="Official"/>.</summary>
    /// <param name="SearchPath">Also look for claude.exe on PATH, as Fuse does; tests look only in <paramref name="Home"/>.</param>
    internal sealed record Installer(string Program, IReadOnlyList<string> Arguments, string Home, long DownloadBytes, Func<string, long> FreeBytes,
        TimeSpan InstallTimeout, TimeSpan SignInTimeout, TimeSpan PollInterval, bool SearchPath = true)
    {
        public static Installer Official { get; } = new(
            Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe"),
            ["-NoProfile", "-NonInteractive", "-Command", OfficialCommand],
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), 320_000_000,
            path => new DriveInfo(Path.GetPathRoot(path)!).AvailableFreeSpace,
            TimeSpan.FromMinutes(15), TimeSpan.FromMinutes(5), TimeSpan.FromSeconds(2));
    }

    /// <param name="language">The language of the messages in the exceptions, read when each call starts.</param>
    public ClaudeCodeSetup(Func<UiLanguage> language, BrainOptions? options = null) : this(language, options, Installer.Official) { }

    internal ClaudeCodeSetup(Func<UiLanguage> language, BrainOptions? options, Installer installer)
    {
        _language = language;
        _options = options ?? new BrainOptions();
        _installer = installer;
    }

    /// <summary>The exact command <see cref="InstallAsync"/> runs, for the log and the diagnostics report.</summary>
    public string InstallCommand => $"\"{_installer.Program}\" {string.Join(' ', _installer.Arguments.Select(a => a.Contains(' ') ? $"\"{a}\"" : a))}";

    /// <summary>Every line the installer and the sign-in write, for the log. Sign-in links appear here too; nothing secret is printed by either.</summary>
    public event Action<string>? Output;

    /// <summary>The sign-in page's address once Claude Code prints it, so the panel can offer to open it again if no browser came up.</summary>
    public event Action<Uri>? SignInPageShown;

    /// <summary>Found, version and sign-in, without sending a prompt.</summary>
    public Task<ClaudeCodeStatus> CheckAsync(CancellationToken ct = default) => ClaudeProcess.ProbeAsync(_options, ct, _installer.Home, _installer.SearchPath);

    /// <summary>Runs the official installer hidden and checks the result with <see cref="CheckAsync"/>.</summary>
    /// <param name="progress">0 to 1. The download is most of it, measured by the file it writes; the rest is reported as it finishes.</param>
    /// <returns>What <see cref="CheckAsync"/> found afterwards: always found.</returns>
    /// <exception cref="BrainException">With a message that says what to do; the installer's output went to <see cref="Output"/>.</exception>
    public async Task<ClaudeCodeStatus> InstallAsync(IProgress<double>? progress, CancellationToken ct = default)
    {
        var language = _language();
        var free = _installer.FreeBytes(_installer.Home);
        if (free < NeededBytes) throw new BrainException(Say.In(language,
            $"Ổ đĩa chứa thư mục người dùng chỉ còn {free / 1048576} MB trống; Claude Code cần khoảng {NeededBytes / 1048576} MB. Dọn bớt rồi bấm Thử lại.",
            $"The drive with your user folder has only {free / 1048576} MB free; Claude Code needs about {NeededBytes / 1048576} MB. Free some space, then press Retry."),
            $"{free} bytes free on {Path.GetPathRoot(_installer.Home)}");

        Output?.Invoke($"> {InstallCommand}");
        progress?.Report(0);
        var downloads = Path.Combine(_installer.Home, ".claude", "downloads");
        // Only files that were not there before are this install's. Creation times can't tell: Windows gives a file made again under
        // a recently deleted name the old one's creation time.
        var before = Downloads(downloads).Select(f => f.Name).ToHashSet(StringComparer.OrdinalIgnoreCase);
        using var watching = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var watch = WatchDownloadAsync(downloads, before, progress, watching.Token);
        var lines = new List<string>();
        int? code;
        try
        {
            code = await RunAsync(_installer.Program, _installer.Arguments, line =>
            {
                lines.Add(line);
                Output?.Invoke(line);
                if (line.StartsWith("Setting up Claude Code", StringComparison.Ordinal)) progress?.Report(0.95);
            }, null, _installer.InstallTimeout, language, ct);
        }
        finally
        {
            await watching.CancelAsync();
            await watch;
            if (ct.IsCancellationRequested) RemoveLeftovers(downloads, before);
        }

        var said = string.Join('\n', lines.TakeLast(20));
        if (code != 0)
        {
            Output?.Invoke(code is null ? "The installer did not finish in time and was stopped." : $"The installer ended with exit code {code}.");
            throw new BrainException(said switch
            {
                _ when said.Contains("supported-countries", StringComparison.Ordinal) => Say.In(language,
                    "Không tải được Claude Code: dịch vụ không truy cập được hoặc chưa có ở khu vực của bạn. Kiểm tra mạng rồi bấm Thử lại.",
                    "Couldn't download Claude Code: the service can't be reached or isn't available in your region. Check your connection, then press Retry."),
                _ when said.Contains("32-bit", StringComparison.Ordinal) => Say.In(language,
                    "Claude Code cần Windows 64-bit.", "Claude Code needs 64-bit Windows."),
                _ when code is null => Say.In(language,
                    "Cài Claude Code quá lâu nên Fuse đã dừng. Kiểm tra mạng rồi bấm Thử lại.",
                    "Installing Claude Code took too long, so Fuse stopped it. Check your connection, then press Retry."),
                _ => Say.In(language,
                    "Cài Claude Code không thành công. Kiểm tra mạng rồi bấm Thử lại; chi tiết có trong nhật ký.",
                    "Claude Code didn't install. Check your connection, then press Retry; the details are in the log."),
            }, $"{InstallCommand} -> {(code is null ? "timed out" : $"exit code {code}")}\n{said}".Trim());
        }

        var status = await CheckAsync(ct);
        if (!status.Found || status.Version is null) throw new BrainException(Say.In(language,
            "Trình cài báo xong nhưng Fuse không chạy được Claude Code. Bấm Thử lại; nếu vẫn lỗi, gửi báo cáo chẩn đoán.",
            "The installer finished but Fuse can't run Claude Code. Press Retry; if it still fails, send the diagnostics report."),
            $"{InstallCommand} -> exit code 0, then {status}\n{said}".Trim());
        progress?.Report(1);
        return status;
    }

    /// <summary>
    /// Starts Claude Code's own sign-in (`claude auth login --claudeai`), which opens the browser, and returns once
    /// `claude auth status` says signed in. Returns at once when already signed in.
    /// </summary>
    /// <exception cref="BrainException">Claude Code is missing, the sign-in failed, or it was not finished within five minutes.</exception>
    public async Task<ClaudeCodeStatus> SignInAsync(CancellationToken ct = default)
    {
        var language = _language();
        var status = await CheckAsync(ct);
        var path = _options.ClaudePath ?? ClaudeProcess.Find(_installer.Home, _installer.SearchPath);
        if (!status.Found || path is null) throw new BrainException(Say.In(language,
            "Chưa có Claude Code trên máy. Bấm Cài đặt trước.", "Claude Code isn't installed yet. Press Install first."), "Sign-in without claude.exe");
        if (status.SignedIn == true) return status;

        Directory.CreateDirectory(_options.WorkingDirectory);
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var login = RunAsync(path, ["auth", "login", "--claudeai"], line =>
        {
            Output?.Invoke(line);
            if (Link().Match(line) is { Success: true } link && Uri.TryCreate(link.Value, UriKind.Absolute, out var page)) SignInPageShown?.Invoke(page);
        }, _options.WorkingDirectory, _installer.SignInTimeout, language, stop.Token);

        var limit = Stopwatch.StartNew();
        try
        {
            while (true)
            {
                // Cheap: one short local command that reads Claude Code's own state, at most every two seconds.
                var done = await Task.WhenAny(login, Task.Delay(_installer.PollInterval, ct));
                ct.ThrowIfCancellationRequested();
                var (signedIn, problem) = await ClaudeProcess.SignedInAsync(path, _options.WorkingDirectory, ct);
                if (signedIn == true) return await CheckAsync(ct);
                if (done == login && await login is var code && code is not null)
                {
                    throw new BrainException(Say.In(language,
                        "Chưa đăng nhập được Claude. Bấm Đăng nhập để thử lại; cần một gói Claude (Pro hoặc Max).",
                        "Signing in to Claude didn't finish. Press Sign in to try again; you need a Claude plan (Pro or Max)."),
                        $"claude auth login ended with exit code {code} while not signed in. {problem}".Trim());
                }
                if (done == login || limit.Elapsed > _installer.SignInTimeout) throw new BrainException(Say.In(language,
                    "Chưa đăng nhập xong sau 5 phút. Bấm Đăng nhập để mở lại trang đăng nhập.",
                    "Sign-in wasn't finished within 5 minutes. Press Sign in to open the page again."), "Sign-in timed out");
            }
        }
        finally
        {
            // Whatever happened, the sign-in program does not outlive this call.
            await stop.CancelAsync();
            try { await login; } catch (OperationCanceledException) { }
        }
    }

    private static IEnumerable<FileInfo> Downloads(string folder) =>
        Directory.Exists(folder) ? new DirectoryInfo(folder).EnumerateFiles("claude-*.exe") : [];

    private async Task WatchDownloadAsync(string folder, HashSet<string> before, IProgress<double>? progress, CancellationToken ct)
    {
        if (progress is null) return;
        try
        {
            while (!ct.IsCancellationRequested)
            {
                await Task.Delay(250, ct);
                var size = 0L;
                foreach (var file in Downloads(folder).Where(f => !before.Contains(f.Name)))
                {
                    // A folder listing can show an old size for a file being written; asking about the file itself does not.
                    try { size = Math.Max(size, new FileInfo(file.FullName).Length); }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
                }
                if (size > 0) progress.Report(Math.Min(0.9, 0.9 * size / _installer.DownloadBytes));
            }
        }
        catch (OperationCanceledException) { }
    }

    /// <summary>A stopped installer can't clean up its own download, which is 310 MB on a drive that may be nearly full.</summary>
    private void RemoveLeftovers(string folder, HashSet<string> before)
    {
        foreach (var file in Downloads(folder).Where(f => !before.Contains(f.Name)).ToList())
        {
            try { file.Delete(); Output?.Invoke($"Removed the unfinished download {file.Name}."); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Output?.Invoke($"Could not remove {file.FullName}: {e.Message}"); }
        }
    }

    /// <returns>The exit code, or null when it ran past <paramref name="timeout"/> and was stopped.</returns>
    /// <exception cref="OperationCanceledException">Cancelled; the program and its children are stopped.</exception>
    private static async Task<int?> RunAsync(string program, IReadOnlyList<string> arguments, Action<string> onLine, string? folder, TimeSpan timeout, UiLanguage language, CancellationToken ct)
    {
        var start = new ProcessStartInfo(program)
        {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = folder ?? "",
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var argument in arguments) start.ArgumentList.Add(argument);
        foreach (var name in start.Environment.Keys.Where(ClaudeProcess.IsRemoved).ToList()) start.Environment.Remove(name);
        using var process = new Process { StartInfo = start };
        var gate = new object();
        void Line(string? text) { if (text is { Length: > 0 }) lock (gate) onLine(text); }
        process.OutputDataReceived += (_, e) => Line(e.Data);
        process.ErrorDataReceived += (_, e) => Line(e.Data);
        try { process.Start(); }
        catch (System.ComponentModel.Win32Exception e)
        {
            throw new BrainException(Say.In(language, "Windows không cho Fuse chạy chương trình này. Bấm Thử lại; nếu vẫn lỗi, gửi báo cáo chẩn đoán.",
                "Windows didn't let Fuse run this program. Press Retry; if it still fails, send the diagnostics report."), $"{program}: {e.Message}", e);
        }
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        // Input stays open and empty: a program waiting for typing waits, rather than reading the end of the input as an answer.
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(timeout);
        try
        {
            await process.WaitForExitAsync(limit.Token);
            process.WaitForExit(); // the last lines of output
            return process.ExitCode;
        }
        catch (OperationCanceledException)
        {
            try { process.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
            process.WaitForExit(5000); // so that its files can be removed
            if (ct.IsCancellationRequested) throw;
            return null;
        }
    }

    [GeneratedRegex(@"https://\S+")]
    private static partial Regex Link();
}

using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>One long-lived Claude Code process speaking JSON lines both ways. The approach comes from buddy's ClaudeBridge (MIT, yxshv/buddy).</summary>
internal sealed class ClaudeProcess : IAsyncDisposable
{
    private readonly Process _process;
    private readonly Channel<JsonElement> _lines = Channel.CreateUnbounded<JsonElement>();
    private readonly Task _reading;
    private readonly StringBuilder _errors = new();

    private ClaudeProcess(Process process)
    {
        _process = process;
        process.ErrorDataReceived += (_, e) =>
        {
            if (e.Data is null) return;
            lock (_errors)
            {
                _errors.AppendLine(e.Data);
                if (_errors.Length > 2000) _errors.Remove(0, _errors.Length - 2000);
            }
        };
        process.BeginErrorReadLine();
        _reading = Task.Run(ReadLinesAsync);
    }

    public bool HasExited => _process.HasExited;
    public string Errors { get { lock (_errors) return _errors.ToString().Trim(); } }

    /// <param name="tools">Built-in tools the model may ask for, space-separated; empty for none.</param>
    public static ClaudeProcess Start(BrainOptions options, string systemPrompt, string tools, UiLanguage language)
    {
        var path = options.ClaudePath ?? Find() ?? throw new BrainException(Say.In(language,
            "Không tìm thấy Claude Code trên máy. Cài Claude Code, đăng nhập rồi thử lại.",
            "Claude Code isn't installed. Install it, sign in, then try again."), "claude.exe was not found in ~/.local/bin or PATH");
        Directory.CreateDirectory(options.WorkingDirectory);
        var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        var start = new ProcessStartInfo(path)
        {
            WorkingDirectory = options.WorkingDirectory,
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8, StandardErrorEncoding = utf8,
        };
        string[] arguments =
        [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
            "--model", options.Model, "--effort", options.Effort, "--no-session-persistence",
            // No settings, plugins, hooks, skills or MCP servers of the user's: they can cost 70 thousand tokens and seconds of startup.
            "--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands",
            // Every tool use is put to Fuse first: a web search query is text that leaves this PC.
            "--tools", tools, "--permission-mode", "default", "--permission-prompt-tool", "stdio",
            "--system-prompt", systemPrompt,
        ];
        foreach (var argument in arguments) start.ArgumentList.Add(argument);
        foreach (var name in start.Environment.Keys.Where(IsRemoved).ToList()) start.Environment.Remove(name);
        try
        {
            return new ClaudeProcess(Process.Start(start)!);
        }
        catch (System.ComponentModel.Win32Exception e)
        {
            throw new BrainException(Say.In(language,
                "Không khởi động được Claude Code. Cài lại Claude Code rồi thử lại.",
                "Claude Code couldn't start. Reinstall it, then try again."), $"{path}: {e.Message}", e);
        }
    }

    /// <summary>Anything that would bill an API key, change the endpoint, load other code, or tie the child to a Claude session Fuse was launched from.</summary>
    internal static bool IsRemoved(string name) =>
        !name.Equals("CLAUDE_CODE_OAUTH_TOKEN", StringComparison.OrdinalIgnoreCase) // a subscription sign-in made with `claude setup-token`
        && (name.StartsWith("ANTHROPIC_", StringComparison.OrdinalIgnoreCase)
            || name.StartsWith("CLAUDE_CODE_", StringComparison.OrdinalIgnoreCase)
            || name.Equals("CLAUDECODE", StringComparison.OrdinalIgnoreCase)
            || name.Equals("NODE_OPTIONS", StringComparison.OrdinalIgnoreCase)
            || name.Equals("OPENAI_API_KEY", StringComparison.OrdinalIgnoreCase));

    /// <summary>
    /// Whether Claude Code is there, which version, and whether it is signed in, without sending a prompt: `claude --version`
    /// and `claude auth status --json`, which only read local state. Only the sign-in flag is read from the status, never the account.
    /// </summary>
    /// <param name="home">The user's folder; the default is this user's.</param>
    public static async Task<ClaudeCodeStatus> ProbeAsync(BrainOptions options, CancellationToken ct, string? home = null, bool searchPath = true)
    {
        var path = options.ClaudePath ?? Find(home, searchPath);
        if (path is null || !File.Exists(path)) return new(false, null, null, "claude.exe was not found in ~/.local/bin or PATH.");
        Directory.CreateDirectory(options.WorkingDirectory);

        var (code, output) = await RunAsync(path, ["--version"], options.WorkingDirectory, ct);
        if (code != 0) return new(true, null, null, $"`claude --version` failed ({(code is null ? "no answer in 10 s" : $"exit code {code}")}).");
        var version = output.Trim().Split(' ', 2)[0];

        var (signedIn, problem) = await SignedInAsync(path, options.WorkingDirectory, ct);
        return new(true, version, signedIn, problem);
    }

    /// <summary>Only `claude auth status --json`, and only its sign-in flag.</summary>
    public static async Task<(bool? SignedIn, string? Problem)> SignedInAsync(string path, string folder, CancellationToken ct)
    {
        var (code, output) = await RunAsync(path, ["auth", "status", "--json"], folder, ct);
        try
        {
            using var status = JsonDocument.Parse(output);
            if (status.RootElement.TryGetProperty("loggedIn", out var loggedIn) && loggedIn.ValueKind is JsonValueKind.True or JsonValueKind.False)
                return (loggedIn.GetBoolean(), null);
        }
        catch (JsonException) { }
        return (null, $"`claude auth status` gave no sign-in answer ({(code is null ? "no answer in 10 s" : $"exit code {code}")}).");
    }

    /// <returns>The exit code, or null when it did not finish in 10 seconds; and what it wrote.</returns>
    private static async Task<(int? Code, string Output)> RunAsync(string path, string[] arguments, string folder, CancellationToken ct)
    {
        var start = new ProcessStartInfo(path)
        {
            WorkingDirectory = folder, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true, StandardOutputEncoding = Encoding.UTF8,
        };
        foreach (var argument in arguments) start.ArgumentList.Add(argument);
        foreach (var name in start.Environment.Keys.Where(IsRemoved).ToList()) start.Environment.Remove(name);
        using var process = Process.Start(start)!;
        process.ErrorDataReceived += (_, _) => { }; // read and dropped, so a full pipe cannot stall it
        process.BeginErrorReadLine();
        var output = process.StandardOutput.ReadToEndAsync(ct);
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(TimeSpan.FromSeconds(10));
        try
        {
            await process.WaitForExitAsync(limit.Token);
            return (process.ExitCode, await output);
        }
        catch (OperationCanceledException)
        {
            // Whether it took too long or nobody waits for it any more, it must not stay behind.
            try { process.Kill(entireProcessTree: true); } catch (InvalidOperationException) { }
            ct.ThrowIfCancellationRequested();
            return (null, "");
        }
    }

    /// <summary>
    /// The official installer's folder comes first and is read from disk each time, not from this process's PATH,
    /// so a Claude Code installed while Fuse runs is found by the next question without restarting Fuse.
    /// </summary>
    internal static string? Find(string? home = null, bool searchPath = true)
    {
        var installed = Path.Combine(InstallFolder(home), "claude.exe");
        return File.Exists(installed) ? installed : searchPath ? OnPath("claude.exe", Environment.GetEnvironmentVariable("PATH")) : null;
    }

    /// <summary>The first folder of PATH that holds the program. Entries such as "." or "bin" mean another folder wherever Fuse is started, so they are skipped.</summary>
    internal static string? OnPath(string program, string? path) =>
        (path ?? "").Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Where(Path.IsPathFullyQualified).Select(f => Path.Combine(f, program)).FirstOrDefault(File.Exists);

    /// <summary>Where Anthropic's native installer puts claude.exe.</summary>
    internal static string InstallFolder(string? home = null) => Path.Combine(home ?? Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".local", "bin");

    /// <summary>A message that cannot be written whole leaves the pipe unusable, so the process is killed.</summary>
    public async Task SendAsync(object message, TimeSpan timeout, CancellationToken ct)
    {
        try
        {
            await WriteAsync().WaitAsync(timeout, ct);
        }
        catch (Exception e) when (e is OperationCanceledException or TimeoutException)
        {
            Kill();
            throw;
        }

        async Task WriteAsync()
        {
            await _process.StandardInput.WriteAsync(JsonSerializer.Serialize(message) + "\n");
            await _process.StandardInput.FlushAsync();
        }
    }

    /// <summary>
    /// The next message of the answer. Claude Code's notes about itself ("system"), such as each retry without a network, are passed
    /// over and do not extend the wait: otherwise a PC that is offline would wait for as long as Claude Code keeps trying.
    /// </summary>
    /// <returns>The next message, or null once the process has closed its output.</returns>
    /// <exception cref="TimeoutException">Nothing arrived in time.</exception>
    public async Task<JsonElement?> ReadAsync(TimeSpan timeout, CancellationToken ct)
    {
        using var timer = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timer.CancelAfter(timeout);
        try
        {
            while (await _lines.Reader.WaitToReadAsync(timer.Token))
            {
                // Checked here too, because waiting returns at once while notes are queued.
                timer.Token.ThrowIfCancellationRequested();
                if (_lines.Reader.TryRead(out var line) && !(line.TryGetProperty("type", out var type) && type.ValueKind == JsonValueKind.String && type.GetString() == "system")) return line;
            }
            return null;
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException($"Claude Code sent no part of an answer for {timeout.TotalSeconds:0} seconds.");
        }
    }

    private async Task ReadLinesAsync()
    {
        try
        {
            while (await _process.StandardOutput.ReadLineAsync() is { } line)
            {
                if (line.Length == 0) continue;
                using var document = JsonDocument.Parse(line);
                _lines.Writer.TryWrite(document.RootElement.Clone());
            }
            _lines.Writer.Complete();
        }
        catch (Exception e)
        {
            _lines.Writer.Complete(e);
        }
    }

    public async ValueTask DisposeAsync()
    {
        try
        {
            // Closing its input is how Claude Code is told to exit; it needs about a second.
            _process.StandardInput.Close();
            using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(3));
            await _process.WaitForExitAsync(limit.Token);
        }
        catch (Exception e) when (e is IOException or InvalidOperationException or OperationCanceledException)
        {
            Kill();
        }
        await Task.WhenAny(_reading, Task.Delay(1000));
        _process.Dispose();
    }

    public void Kill()
    {
        try { _process.Kill(entireProcessTree: true); }
        catch (InvalidOperationException) { } // already gone
    }
}

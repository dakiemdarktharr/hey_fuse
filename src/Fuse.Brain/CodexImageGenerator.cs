using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain;

public sealed record CodexOptions
{
    /// <summary>Null looks for the installed Codex.</summary>
    public string? CodexPath { get; init; }
    /// <summary>Null uses CODEX_HOME, or .codex in the user's folder. Only the pictures Fuse asked for are read from it.</summary>
    public string? CodexHome { get; init; }
    public string Model { get; init; } = "gpt-6-astra";
    /// <summary>A picture usually takes under a minute.</summary>
    public TimeSpan Timeout { get; init; } = TimeSpan.FromMinutes(5);
}

/// <summary>
/// Pictures from the Codex program, paid for by the ChatGPT plan it is signed in with. Failures are <see cref="BrainException"/>;
/// nothing is retried and no other source is tried. Codex chooses the quality, so both tiers give the same picture.
/// </summary>
public sealed class CodexImageGenerator(CodexOptions? options = null) : IImageGenerator
{
    private const int MaxReferences = 16;
    // Each of these adds instructions or tools to every request, and some reach the user's files and accounts.
    private static readonly string[] Unused =
    [
        "shell_tool", "unified_exec", "shell_snapshot", "plugins", "remote_plugin", "apps", "hooks", "multi_agent", "goals", "skill_search",
        "tool_suggest", "workspace_dependencies", "browser_use", "browser_use_external", "in_app_browser", "computer_use",
    ];
    private readonly CodexOptions _options = options ?? new CodexOptions();

    /// <summary>Codex is installed. Whether it is signed in is checked when a picture is asked for.</summary>
    public bool IsConfigured => Find() is not null;

    /// <summary>What each request used of the ChatGPT plan, in tokens. For logs.</summary>
    public event Action<string>? Diagnostic;

    public async Task<GeneratedImage> GenerateAsync(ImageRequest request, CancellationToken ct = default)
    {
        if (request.Mask is not null) throw new BrainException("Codex can't edit only part of a picture. Describe the change in words, then try again.", "Codex's image tool takes no mask");
        if (request.References.Count > MaxReferences) throw new BrainException($"A picture can use at most {MaxReferences} references. Remove some, then try again.", $"{request.References.Count} references");
        var path = Find() ?? throw new BrainException("Codex isn't installed. Install the Codex app, sign in with ChatGPT, then try again.", "codex.exe was not found in %LOCALAPPDATA%\\OpenAI\\Codex\\bin or PATH");

        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(_options.Timeout);
        var folder = Directory.CreateTempSubdirectory("fuse-image-").FullName;
        string? pictures = null;
        try
        {
            await CheckSignInAsync(path, folder, limit.Token);

            var references = new List<string>();
            foreach (var image in request.References)
            {
                references.Add(Path.Combine(folder, $"reference{references.Count + 1}.{Format(image)}"));
                await File.WriteAllBytesAsync(references[^1], image, limit.Token);
            }

            string? failure = null, reply = null;
            var exit = await RunAsync(path, folder, Arguments(folder, references), Instructions(request, references), line =>
            {
                using var json = JsonDocument.Parse(ModelJson.Mend(line));
                var e = json.RootElement;
                switch (e.GetProperty("type").GetString())
                {
                    case "thread.started":
                        // Codex saves every picture itself, in a folder named after the conversation.
                        if (Guid.TryParse(e.GetProperty("thread_id").GetString(), out var id)) pictures = Path.Combine(Home, "generated_images", id.ToString());
                        break;
                    case "turn.completed" when e.TryGetProperty("usage", out var usage):
                        Diagnostic?.Invoke($"Codex picture: {usage.GetRawText()}");
                        break;
                    case "turn.failed":
                        failure = e.GetProperty("error").GetProperty("message").GetString();
                        break;
                    case "item.completed" when e.GetProperty("item") is var item && item.GetProperty("type").GetString() == "agent_message":
                        reply = item.GetProperty("text").GetString();
                        break;
                }
            }, limit.Token);

            var picture = pictures is not null && Directory.Exists(pictures)
                ? new DirectoryInfo(pictures).EnumerateFiles("*.png").OrderByDescending(f => f.LastWriteTimeUtc).FirstOrDefault() : null;
            if (picture is null) throw Failure(failure, reply, exit);
            return new GeneratedImage(await File.ReadAllBytesAsync(picture.FullName, limit.Token), null);
        }
        catch (OperationCanceledException e) when (!ct.IsCancellationRequested)
        {
            throw new BrainException("Codex took too long, so Fuse stopped it. Try again in a few minutes.", $"No picture within {_options.Timeout}", e);
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException)
        {
            throw new BrainException("Codex sent back something Fuse can't read. Update Codex and Fuse, then try again.", e.Message, e);
        }
        finally
        {
            Delete(folder);
            if (pictures is not null) Delete(pictures); // the caller has the picture now, and they are about 2 MB each
        }
    }

    /// <summary>Codex can also be signed in with an API key, which would bill every picture without the user choosing that.</summary>
    private async Task CheckSignInAsync(string path, string folder, CancellationToken ct)
    {
        var status = new StringBuilder();
        var exit = await RunAsync(path, folder, ["login", "status"], "", line => status.AppendLine(line), ct, line => status.AppendLine(line));
        if (exit == 0 && status.ToString().Contains("ChatGPT", StringComparison.OrdinalIgnoreCase)) return;
        if (exit != 0) throw SignedOut($"codex login status: exit {exit}");
        throw new BrainException("Codex is signed in with an API key, so each picture would cost money. Sign in to Codex with ChatGPT, then try again.", "Codex is not signed in with ChatGPT");
    }

    private static BrainException SignedOut(string detail) => new("Codex isn't signed in. Open the Codex app, sign in with ChatGPT, then try again.", detail);

    private IEnumerable<string> Arguments(string folder, List<string> references) =>
    [
        "exec", "-m", _options.Model, "-c", "model_reasoning_effort=low", "--json", "--ephemeral", "--skip-git-repo-check", "-C", folder, "-s", "read-only",
        // Without the user's settings, skills and project notes a request is about a tenth of the size.
        "--ignore-user-config", "--ignore-rules", "-c", "skills.include_instructions=false", "-c", "project_doc_max_bytes=0", "-c", "web_search=disabled",
        .. Unused.SelectMany(name => new[] { "--disable", name }),
        .. references.SelectMany(file => new[] { "-i", file }),
        "-", // the request comes on standard input, which has no length limit
    ];

    private static string Instructions(ImageRequest request, List<string> references) => $"""
        Call the built-in image_gen tool exactly once to make the picture described below, then reply "done". Use no other tool.
        The picture must be {(request.Portrait ? "portrait, 2:3 (1024x1536)" : "landscape, 3:2 (1536x1024)")}; say so in the prompt you give the tool.
        {(references.Count == 0 ? "" : "Pass these files to the tool as referenced_image_paths, in this order:\n" + string.Join('\n', references))}
        If no picture can be made, do not try again: reply with the reason in one short English sentence.

        Description:
        {request.Prompt}
        """;

    private static BrainException Failure(string? failure, string? reply, int exit)
    {
        var detail = $"exit {exit}; error: {failure ?? "none"}; reply: {reply?.Length ?? 0} characters";
        bool Says(params string[] words) => words.Any(w => $"{failure} {reply}".Contains(w, StringComparison.OrdinalIgnoreCase));
        if (Says("401 Unauthorized", "log in again", "sign in again")) return SignedOut(detail);
        if (Says("usage limit", "rate limit", "usage_limit", "rate_limit", "429 Too Many", "quota")) return new("The ChatGPT account has no Codex usage left right now. Wait until it resets, then try again.", detail);
        if (Says("is not supported when using Codex", "requires a newer version")) return new("Codex on this PC can't use the picture model. Update the Codex app, then try again.", detail);
        if (failure is null && reply is { Length: > 0 and <= 300 }) return new($"Codex didn't make the picture. It answered: {reply.Trim()}", detail);
        if (Says("error sending request", "stream disconnected", "workspace routing discovery failed")) return new("Codex couldn't connect. Check your connection, then try again.", detail);
        return new("Codex didn't make the picture. Change the description, then try again.", detail);
    }

    private async Task<int> RunAsync(string path, string folder, IEnumerable<string> arguments, string input, Action<string> onLine, CancellationToken ct, Action<string>? onError = null)
    {
        var utf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        var start = new ProcessStartInfo(path)
        {
            WorkingDirectory = folder,
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8, StandardErrorEncoding = utf8,
        };
        foreach (var argument in arguments) start.ArgumentList.Add(argument);
        foreach (var name in start.Environment.Keys.Where(IsRemoved).ToList()) start.Environment.Remove(name);
        start.Environment["CODEX_HOME"] = Home;

        Process process;
        try { process = Process.Start(start)!; }
        catch (System.ComponentModel.Win32Exception e)
        {
            throw new BrainException("Codex couldn't start. Update the Codex app, then try again.", $"{path}: {e.Message}", e);
        }
        using (process)
        using (ct.Register(() => Kill(process))) // reading its output can't be interrupted, only ended
        {
            try
            {
                var errors = ReadAsync(process.StandardError, onError ?? (_ => { }));
                var output = ReadAsync(process.StandardOutput, onLine);
                try
                {
                    await process.StandardInput.WriteAsync(input.AsMemory(), ct);
                    process.StandardInput.Close();
                }
                catch (IOException) { } // it quit before reading; its exit code and output say why
                await Task.WhenAll(output, errors);
                await process.WaitForExitAsync(ct);
                ct.ThrowIfCancellationRequested();
                return process.ExitCode;
            }
            catch
            {
                Kill(process);
                process.WaitForExit(3000); // so its files can be deleted
                throw;
            }
        }

        async Task ReadAsync(StreamReader reader, Action<string> take)
        {
            while (await reader.ReadLineAsync() is { } line)
                if (line.Length > 0) take(line);
        }
    }

    private static void Kill(Process process)
    {
        try { process.Kill(entireProcessTree: true); }
        catch (InvalidOperationException) { } // already gone
    }

    /// <summary>API keys and other endpoints, which would bill the API, and ties to a Codex session Fuse was launched from.</summary>
    private static bool IsRemoved(string name) =>
        name.StartsWith("OPENAI_", StringComparison.OrdinalIgnoreCase) || name.StartsWith("CODEX_", StringComparison.OrdinalIgnoreCase)
        || name.Equals("NODE_OPTIONS", StringComparison.OrdinalIgnoreCase); // can make a Node program load other code

    private string Home => _options.CodexHome ?? (Environment.GetEnvironmentVariable("CODEX_HOME") is { Length: > 0 } home
        ? home : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".codex"));

    private string? Find()
    {
        if (_options.CodexPath is { } path) return File.Exists(path) ? path : null;
        // Each update of the Codex app puts its program in a new folder.
        var bin = new DirectoryInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "OpenAI", "Codex", "bin"));
        var installed = bin.Exists
            ? bin.EnumerateDirectories().Select(d => new FileInfo(Path.Combine(d.FullName, "codex.exe"))).Where(f => f.Exists).MaxBy(f => f.LastWriteTimeUtc) : null;
        return installed?.FullName ?? ClaudeProcess.OnPath("codex.exe", Environment.GetEnvironmentVariable("PATH"));
    }

    private static void Delete(string folder)
    {
        try { if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // a leftover file must not lose a finished picture
    }

    private static string Format(byte[] image) => image switch
    {
        [0x89, 0x50, ..] => "png",
        [0xFF, 0xD8, ..] => "jpeg",
        [0x52, 0x49, 0x46, 0x46, ..] => "webp",
        _ => throw new ArgumentException("References must be PNG, JPEG or WebP."),
    };
}

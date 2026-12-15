using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.App;

/// <summary>
/// The text "Copy report" puts on the clipboard for whoever helps the user. It holds versions, check results and recent log lines,
/// never questions, answers, pictures, file or window names, the Windows user name or connection codes.
/// </summary>
internal static partial class Diagnostics
{
    public const int LogLines = 30;

    /// <param name="secrets">Exact strings to hide wherever they appear, such as the Figma connection code.</param>
    public static string Report(string version, IReadOnlyList<DiagnosticRow> rows, IEnumerable<string> logTail, IEnumerable<string> secrets)
    {
        var hidden = secrets.Where(s => s.Length >= 4).ToList();
        var text = new StringBuilder()
            .AppendLine($"Fuse {version}")
            .AppendLine($"Windows {Environment.OSVersion.Version}, .NET {Environment.Version}, {(Environment.Is64BitProcess ? "x64" : "x86")}")
            .AppendLine();
        foreach (var row in rows) text.AppendLine($"{(row.IsProblem ? "!" : "·")} {row.Id}: {Redact(row.Text, hidden)}");
        text.AppendLine().AppendLine("Log:");
        foreach (var line in logTail) text.AppendLine(Redact(line, hidden));
        return text.ToString();
    }

    /// <summary>The last lines of the log, or none when there is no log yet.</summary>
    public static IReadOnlyList<string> Tail(string path, int lines = LogLines)
    {
        if (!File.Exists(path)) return [];
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        using var reader = new StreamReader(stream);
        var all = reader.ReadToEnd().Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(l => l.TrimEnd('\r'));
        return [.. all.TakeLast(lines)];
    }

    internal static string Redact(string line, IReadOnlyList<string> secrets)
    {
        foreach (var secret in secrets) line = line.Replace(secret, "<hidden>", StringComparison.OrdinalIgnoreCase);
        line = UserFolder().Replace(line, m => m.Groups[1].Value + "<user>");
        var name = Environment.UserName;
        if (name.Length >= 2) line = Regex.Replace(line, $@"\b{Regex.Escape(name)}\b", "<user>", RegexOptions.IgnoreCase);
        line = Email().Replace(line, "<email>");
        // Quoted text in the log can be a window title, a file name or words from the screen.
        return Quoted().Replace(line, "\"…\"");
    }

    [GeneratedRegex(@"([A-Za-z]:[\\/]+Users[\\/]+)[^\\/\s""']+", RegexOptions.IgnoreCase)]
    private static partial Regex UserFolder();

    [GeneratedRegex(@"[\w.+-]+@[\w-]+\.[\w.-]+")]
    private static partial Regex Email();

    [GeneratedRegex(@"""[^""\r\n]{1,300}""|'[^'\r\n]{3,300}'")]
    private static partial Regex Quoted();
}

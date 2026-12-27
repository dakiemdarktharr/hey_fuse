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
        line = SaidByClaude().Replace(line, "$1 <hidden>");
        line = Link().Replace(line, "<link>");
        line = AnyPath().Replace(line, "<path>");
        var name = Environment.UserName;
        if (name.Length >= 2) line = Regex.Replace(line, $@"\b{Regex.Escape(name)}\b", "<user>", RegexOptions.IgnoreCase);
        line = Email().Replace(line, "<email>");
        // Quoted text in the log can be a window title, a file name or words from the screen.
        return InSingleQuotes().Replace(Quoted().Replace(line, "\"…\""), "\"…\"");
    }

    /// <summary>Lines of older versions that went on with an answer or with search words.</summary>
    [GeneratedRegex(@"(asked again:|Reply:|Web search:|Refused:).*$")]
    private static partial Regex SaidByClaude();

    /// <summary>Older versions wrote down the sign-in page's address, which is a key to the account.</summary>
    [GeneratedRegex(@"\bhttps?://\S+", RegexOptions.IgnoreCase)]
    private static partial Regex Link();

    /// <summary>A path may hold spaces, so it runs to the next character no path can have. Too much hidden is better than a client's name.</summary>
    [GeneratedRegex(@"(?:\b[A-Za-z]:[\\/]|\\\\)[^:*?""<>|\r\n]+")]
    private static partial Regex AnyPath();

    [GeneratedRegex(@"[\w.+-]+@[\w-]+\.[\w.-]+")]
    private static partial Regex Email();

    [GeneratedRegex(@"""[^""\r\n]{1,300}""")]
    private static partial Regex Quoted();

    /// <summary>Not from the apostrophe in "can't" to the next one.</summary>
    [GeneratedRegex(@"(?<!\w)'[^'\r\n]{3,300}'")]
    private static partial Regex InSingleQuotes();
}

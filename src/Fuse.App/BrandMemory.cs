using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Fuse.App;

/// <summary>
/// Each project's brand as short lines ("Xanh #1D4ED8 là màu chính"), kept on this PC so reviews and rebuilds keep it.
/// Projects are known by a hash of the app and the document's name, so no file or window name is stored.
/// </summary>
internal sealed partial class BrandMemory(string path)
{
    public const int MaxLines = 12, MaxProjects = 200;
    private readonly Lock _lock = new();

    public static string DefaultPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "brand.json");

    private sealed record Entry(List<string> Lines, DateTimeOffset Used);

    /// <summary>The same document gives the same key whether or not it has unsaved changes or which app version shows it.</summary>
    public static string? ProjectKey(string processName, string windowTitle)
    {
        // The app's name comes off once, so a document called "Q3 - Plan" stays itself; then marks like "[Compatibility Mode]".
        var title = AppName().Replace(windowTitle.Trim().TrimStart('●', '*').Trim(), "").Trim();
        for (var before = ""; before != title;) (before, title) = (title, Marks().Replace(title, "").Trim().TrimStart('●', '*').Trim());
        if (title.Length == 0) return null;
        var bytes = SHA256.HashData(Encoding.UTF8.GetBytes($"{processName.ToLowerInvariant()}|{title.ToLowerInvariant()}"));
        return Convert.ToHexString(bytes, 0, 12);
    }

    [GeneratedRegex(@"\s+[-–—|]\s+[^-–—|]+$")]
    private static partial Regex AppName();

    [GeneratedRegex(@"\s*[\(\[][^\)\]]*[\)\]]\s*$")]
    private static partial Regex Marks();

    public IReadOnlyList<string> Read(string? project)
    {
        if (project is null) return [];
        lock (_lock) return Load().TryGetValue(project, out var entry) ? entry.Lines : [];
    }

    /// <summary>Every line kept, for the user to read, the latest project first. Which project is not known, only its hash.</summary>
    public IReadOnlyList<string> ReadAll()
    {
        lock (_lock) return [.. Load().Values.OrderByDescending(e => e.Used).SelectMany(e => e.Lines).Distinct()];
    }

    /// <summary>Replaces what is known for the project; the newest lines win, and the least recently used projects are forgotten.</summary>
    public void Remember(string? project, IEnumerable<string> lines)
    {
        if (project is null) return;
        // The lines come from a model that read the screen, and go back into later prompts: keep only short plain descriptions.
        var kept = lines.Select(l => l.Trim()).Where(IsPlainDescription).Distinct().Take(MaxLines).ToList();
        if (kept.Count == 0) return;
        lock (_lock)
        {
            var all = Load();
            all[project] = new(kept, DateTimeOffset.UtcNow);
            foreach (var old in all.OrderByDescending(p => p.Value.Used).Skip(MaxProjects).Select(p => p.Key).ToList()) all.Remove(old);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            var temp = path + ".tmp";
            File.WriteAllText(temp, JsonSerializer.Serialize(all));
            File.Move(temp, path, overwrite: true);
        }
    }

    public const int MaxLineLength = 120;

    /// <summary>
    /// One short line of words, colours and sizes: letters (with Vietnamese marks), digits, spaces and a few plain marks only, so no
    /// line breaks of any kind, invisible characters, markup, code or links that could carry instructions.
    /// </summary>
    internal static bool IsPlainDescription(string line) =>
        line.Length is > 0 and <= MaxLineLength && !line.Contains("://", StringComparison.Ordinal) && line.All(c =>
            c == ' ' || char.IsLetterOrDigit(c) || CharUnicodeInfo.GetUnicodeCategory(c) is UnicodeCategory.NonSpacingMark or UnicodeCategory.SpacingCombiningMark
            || c is '#' or '%' or ',' or '.' or ':' or ';' or '-' or '/' or '(' or ')' or '+' or '&' or '\'' or '"' or '!' or '?' or '–' or '·');

    public void Delete()
    {
        lock (_lock) File.Delete(path);
    }

    private Dictionary<string, Entry> Load()
    {
        if (!File.Exists(path)) return [];
        try
        {
            return JsonSerializer.Deserialize<Dictionary<string, Entry>>(File.ReadAllText(path)) ?? [];
        }
        catch (JsonException e)
        {
            throw new InvalidDataException($"The brand memory at {path} is damaged.", e);
        }
    }
}

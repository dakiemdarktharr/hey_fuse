namespace Fuse.Brain;

/// <summary>
/// A step of a guide is one line of fewer than seven words, pointing at one control. Vietnamese counts by syllables, which are
/// separated by spaces like English words, so both count the same way. The prompt asks for this; this checks it.
/// </summary>
internal static class GuideStep
{
    public const int MaxWords = 6;

    /// <returns>Null when the step keeps the rule, otherwise what is wrong, in English for Claude and the log.</returns>
    public static string? Problem(string text, int points)
    {
        var lines = text.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (lines.Length == 0) return "it was empty";
        if (lines.Length > 1) return $"it had {lines.Length} lines";
        var words = lines[0].Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).Length;
        if (words > MaxWords) return $"it had {words} words";
        if (points > 1) return $"it pointed at {points} places";
        return null;
    }
}

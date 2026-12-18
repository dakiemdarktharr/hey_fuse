namespace Fuse.Brain;

/// <summary>
/// A step of a guide is one line of fewer than seven words, pointing at one control. Vietnamese counts by syllables, which are
/// separated by spaces like English words, so both count the same way. The prompt asks for this; this checks it.
/// </summary>
internal static class GuideStep
{
    public const int MaxWords = 6;

    /// <summary>What Claude writes before its line when the goal is reached: the only line of a guide that points at nothing.</summary>
    public const string Done = "[DONE]";

    public static bool IsDone(string text) => text.Contains(Done, StringComparison.Ordinal);

    /// <param name="needsPoint">False without a screenshot, when there is nothing to point at.</param>
    /// <param name="mayBeDone">False for a first step: a change just asked for is not done yet.</param>
    /// <returns>Null when the step keeps the rule, otherwise what is wrong, in English for Claude and the log.</returns>
    public static string? Problem(string text, int points, bool needsPoint = true, bool mayBeDone = false)
    {
        var isDone = mayBeDone && IsDone(text);
        if (isDone) text = text.Replace(Done, "");
        else if (IsDone(text)) return "it said the goal was reached before the first step";
        var lines = text.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (lines.Length == 0) return "it was empty";
        if (lines.Length > 1) return $"it had {lines.Length} lines";
        var words = lines[0].Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).Length;
        if (words > MaxWords) return $"it had {words} words";
        if (points > 1) return $"it pointed at {points} places";
        if (points == 0 && needsPoint && !isDone) return "it pointed at nothing";
        return null;
    }
}

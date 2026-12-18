using System.Globalization;
using System.Text;
using Fuse.Contracts;

namespace Fuse.Overlay.Panels;

/// <summary>
/// What the text box can run besides a question, found from the words typed: accent- and case-blind, Vietnamese and English together,
/// each typed word the start of a word of the command, in order. Longer text is a question, unless it is a command's whole name or
/// starts with a slash, which says it is a command.
/// </summary>
internal static class Commands
{
    public const int MostWords = 3, MostOffered = 2;

    /// <summary>The command the words name best, or null.</summary>
    public static CommandEntry? Match(string typed, IReadOnlyList<CommandEntry> commands)
    {
        var words = Split(typed);
        // One letter matches too much to mean anything.
        if (words.Length == 0 || words.Length > MostWords && !IsCommand(typed) || words.Sum(w => w.Length) < 2) return null;
        CommandEntry? best = null;
        var bestScore = int.MaxValue;
        foreach (var command in commands)
            foreach (var phrase in command.Words.Append(command.Label))
                if (Score(words, Split(phrase)) is { } score && score < bestScore)
                    (best, bestScore) = (command, score);
        return best;
    }

    /// <summary>Starts with a slash: meant as a command, never as a question.</summary>
    public static bool IsCommand(string typed) => typed.TrimStart().StartsWith('/');

    /// <summary>The command whose whole name this text is, accents, case, spacing and a slash before it aside, or null. Anything more, a question mark too, is a question.</summary>
    public static CommandEntry? Named(string typed, IReadOnlyList<CommandEntry> commands)
    {
        var text = Name(typed);
        return text.Length == 0 ? null : commands.FirstOrDefault(c => c.Words.Prepend(c.Label).Any(name => Name(name) == text));

        static string Name(string s) => string.Join(' ', Fold(s).TrimStart().TrimStart('/').Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
    }

    /// <summary>Offered in an empty box: lowest rank first.</summary>
    /// <param name="all">For someone new to Fuse: every command, the ranked ones first, so the box shows what Fuse can do.</param>
    public static IReadOnlyList<CommandEntry> ForEmptyBox(IReadOnlyList<CommandEntry> commands, bool all = false)
    {
        var ranked = commands.Where(c => c.EmptyBoxRank > 0).OrderBy(c => c.EmptyBoxRank);
        return all ? [.. ranked, .. commands.Where(c => c.EmptyBoxRank <= 0)] : [.. ranked.Take(MostOffered)];
    }

    /// <summary>Lower is better: from the first word of the command, then whole words, then a shorter command.</summary>
    private static int? Score(string[] typed, string[] phrase)
    {
        int? best = null;
        for (var start = 0; start + typed.Length <= phrase.Length; start++)
        {
            var partial = 0;
            var fits = true;
            for (var k = 0; k < typed.Length && fits; k++)
            {
                fits = phrase[start + k].StartsWith(typed[k], StringComparison.Ordinal);
                if (fits && phrase[start + k].Length != typed[k].Length) partial++;
            }
            if (fits && (best is null || start * 1000 + partial * 100 + phrase.Length < best))
                best = start * 1000 + partial * 100 + phrase.Length;
        }
        return best;
    }

    private static string[] Split(string text)
    {
        var folded = Fold(text);
        return folded.Split([.. folded.Where(c => !char.IsLetterOrDigit(c)).Distinct()], StringSplitOptions.RemoveEmptyEntries);
    }

    /// <summary>Lower case, without accents: "Hoàn tác" and "hoan tac" are the same, and đ is d.</summary>
    public static string Fold(string text)
    {
        var plain = new StringBuilder(text.Length);
        foreach (var c in text.Replace('đ', 'd').Replace('Đ', 'D').Normalize(NormalizationForm.FormD))
            if (CharUnicodeInfo.GetUnicodeCategory(c) != UnicodeCategory.NonSpacingMark) plain.Append(char.ToLowerInvariant(c));
        return plain.ToString().Normalize(NormalizationForm.FormC);
    }

    /// <summary>A stable English automation id from the command's id: review becomes CommandReview.</summary>
    public static string AutomationId(string id) => "Command" + (id.Length == 0 ? "" : char.ToUpperInvariant(id[0]) + id[1..]);
}

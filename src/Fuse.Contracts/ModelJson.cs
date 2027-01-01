using System.Text.RegularExpressions;

namespace Fuse.Contracts;

/// <summary>JSON that an AI wrote.</summary>
public static partial class ModelJson
{
    /// <summary>
    /// The same JSON with every half of an emoji, which a model can write as "\ud83d", replaced by the replacement character. It is valid
    /// JSON, but reading such a text throws, and one bad title must not cost the whole answer.
    /// </summary>
    public static string Mend(string json) => json.Contains("\\ud", StringComparison.OrdinalIgnoreCase)
        ? Escapes().Replace(json, m => m.Groups["half"].Success ? "\\uFFFD" : m.Value) : json;

    // A whole pair, a half, then any other escape, so that an escaped backslash before "ud83d" is not taken for one.
    [GeneratedRegex(@"\\u[dD][89abAB][0-9a-fA-F]{2}\\u[dD][c-fC-F][0-9a-fA-F]{2}|(?<half>\\u[dD][89a-fA-F][0-9a-fA-F]{2})|\\.", RegexOptions.Singleline)]
    private static partial Regex Escapes();
}

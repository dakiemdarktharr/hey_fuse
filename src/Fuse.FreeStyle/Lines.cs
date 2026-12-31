using System.Globalization;
using System.Text.RegularExpressions;

namespace Fuse.FreeStyle;

/// <summary>A place on the screenshot: a listed control, or a pixel of the image.</summary>
internal readonly record struct Spot(int? Element, int X, int Y);

/// <param name="Line">The line as it was understood, for the log and for what is told back.</param>
internal abstract record Act(string Line)
{
    public sealed record Move(Spot At, string Line) : Act(Line);
    public sealed record Click(Spot At, MouseButton Button, int Count, bool Shift, string Line) : Act(Line);
    public sealed record Drag(Spot From, Spot To, bool Shift, string Line) : Act(Line);
    /// <param name="Right">Wheel notches to the right.</param>
    /// <param name="Down">Wheel notches down.</param>
    public sealed record Scroll(Spot At, int Right, int Down, string Line) : Act(Line);
    public sealed record Type(string Text, string Line) : Act(Line);
    /// <param name="Keys">Normalized names; modifiers first.</param>
    public sealed record Press(IReadOnlyList<string> Keys, string Line) : Act(Line);
    public sealed record Wait(int Ms, string Line) : Act(Line);
    /// <summary>Puts the design Fuse holds on the canvas in front.</summary>
    public sealed record Paste(string Line) : Act(Line);
    /// <summary>A few words for the user about what is happening.</summary>
    public sealed record Say(string Text, string Line) : Act(Line);
    /// <summary>The next line sends, publishes or deletes something, so the user is asked first.</summary>
    public sealed record AskFirst(string Question, string Line) : Act(Line);
    public sealed record Done(string Text, string Line) : Act(Line);
    public sealed record Stuck(string Text, string Line) : Act(Line);
    /// <summary>A line that is meant as a command but cannot be run. It is told back and nothing happens.</summary>
    /// <param name="Verb">What it tried to do; what it tried to type stays out of the log.</param>
    public sealed record Rejected(string Verb, string Reason, string Line) : Act(Line);
}

internal enum MouseButton { Left, Right, Middle }

/// <summary>
/// One command per line, read as soon as the line is complete. The grammar and its forgiving clean-up follow freefall's
/// clients/brain/lines (MIT, walidboulanouar/freefall); see THIRD_PARTY_NOTICES.md. What FreeStyle has no use for was left out:
/// keys and buttons stay down only within one line, so a stop never leaves something held.
/// </summary>
internal static partial class Lines
{
    public const int MaxWaitMs = 10_000, MaxTypeChars = 2_000, MaxSayChars = 200, MaxNotches = 20;

    private static readonly Dictionary<string, string> Aliases = new()
    {
        ["doubleclick"] = "double", ["double_click"] = "double", ["dblclick"] = "double", ["rightclick"] = "click", ["right_click"] = "click",
        ["hover"] = "move", ["mouse_move"] = "move", ["key"] = "press", ["hotkey"] = "press", ["keypress"] = "press",
        ["sleep"] = "wait", ["finish"] = "done", ["write"] = "type", ["fail"] = "stuck", ["confirm"] = "ask",
    };

    private static readonly HashSet<string> Verbs = ["move", "click", "double", "drag", "scroll", "type", "press", "wait", "paste", "say", "ask", "done", "stuck"];
    private static readonly HashSet<string> Words = ["type", "say", "ask", "done", "stuck"];

    /// <summary>Null for empty lines, comments and prose.</summary>
    public static Act? Parse(string line, int width, int height)
    {
        var s = Clean(line);
        if (s.Length == 0 || s.StartsWith('#') || s.StartsWith("//", StringComparison.Ordinal)) return null;
        if (Verb().Match(s) is not { Success: true } m) return null;
        var word = m.Groups[1].Value;
        var written = word.ToLowerInvariant();
        var verb = Aliases.GetValueOrDefault(written, written);
        if (!Verbs.Contains(verb)) return null;
        var rest = m.Groups[2].Value.Trim();
        // "Type the headline into..." is a sentence, not a command.
        var isProse = char.IsAsciiLetterUpper(word[0]);
        Act? Bad(string reason) => isProse ? null : new Act.Rejected(verb, reason, s);

        if (Words.Contains(verb))
        {
            if (rest.StartsWith(':')) rest = rest[1..].Trim();
            // Only the quotes around the text belong to the command. Those within it are the user's typography.
            if (rest.Length > 1) rest = Straight(rest[0]) + rest[1..^1] + Straight(rest[^1]);
            if (!IsQuoted(rest))
            {
                if (isProse) return null;
                if (rest.Length > 0 && rest[0] is '"' or '\'') return Bad("the quoted text never ends");
                if (verb == "type") return Bad("type needs quoted text: type \"text\"");
            }
            var text = Unquote(rest);
            return verb switch
            {
                "type" when text.Length == 0 => Bad("type needs text"),
                "type" when text.Length > MaxTypeChars => Bad($"type at most {MaxTypeChars} characters at a time"),
                "type" => new Act.Type(text, s),
                "say" when text.Trim().Length == 0 => null,
                "say" => new Act.Say(Short(text), s),
                "ask" when text.Trim().Length == 0 => Bad("ask needs the question"),
                "ask" => new Act.AskFirst(Short(text), s),
                "done" => new Act.Done(Short(text), s),
                _ => new Act.Stuck(Short(text), s),
            };
        }

        rest = string.Concat(rest.Select(Straight));
        var parts = Separator().Split(rest).Where(p => p.Length > 0).ToArray();
        switch (verb)
        {
            case "paste":
                return parts.Length == 0 || !isProse ? new Act.Paste(s) : null;
            case "wait":
                return parts.Length > 0 && Number(parts[0]) is { } ms
                    ? ms is >= 0 and <= MaxWaitMs ? new Act.Wait(ms, s) : Bad($"wait takes 0 to {MaxWaitMs} ms")
                    : Bad("wait needs milliseconds");
            case "press":
                if (parts.Length == 0) return Bad("press needs a key, such as press ctrl+v");
                var names = rest.Contains('+') ? rest.Replace(" ", "") : parts[0];
                return Keys.Combo(names) is { } keys ? new Act.Press(keys, s) : Bad($"unknown key in \"{Short(rest)}\"");
        }

        var i = 0;
        Spot? Next(out string? problem)
        {
            problem = null;
            if (i < parts.Length && parts[i].StartsWith('#') && int.TryParse(parts[i][1..], NumberStyles.None, CultureInfo.InvariantCulture, out var id))
            {
                i++;
                return new(id, 0, 0);
            }
            if (i + 1 >= parts.Length || Number(parts[i]) is not { } x || Number(parts[i + 1]) is not { } y)
            {
                problem = $"{verb} needs X Y or #N";
                return null;
            }
            i += 2;
            if (x >= 0 && y >= 0 && x < width && y < height) return new(null, x, y);
            problem = $"{x},{y} is outside the picture ({width}x{height})";
            return null;
        }

        if (Next(out var wrong) is not { } at) return Bad(wrong!);
        switch (verb)
        {
            case "move":
                return new Act.Move(at, s);
            case "scroll":
                if (i + 1 >= parts.Length || Number(parts[i]) is not { } right || Number(parts[i + 1]) is not { } down) return Bad("scroll needs X Y RIGHT DOWN, in wheel notches");
                return Math.Abs(right) <= MaxNotches && Math.Abs(down) <= MaxNotches ? new Act.Scroll(at, right, down, s) : Bad($"scroll at most {MaxNotches} notches");
            case "drag":
                if (Next(out wrong) is not { } to) return Bad(wrong!.Replace("drag needs X Y", "drag needs X1 Y1 X2 Y2"));
                return i == parts.Length ? new Act.Drag(at, to, false, s)
                    : parts[i].Equals("shift", StringComparison.OrdinalIgnoreCase) ? new Act.Drag(at, to, true, s) : Bad($"unknown drag option \"{Short(parts[i])}\"");
        }

        var (button, count, shift) = (written is "rightclick" or "right_click" ? MouseButton.Right : MouseButton.Left, verb == "double" ? 2 : 1, false);
        // "click #12 Save": the name of the control repeated after its number, also when it is called Right or Middle. Options are small.
        if (at.Element is not null && i < parts.Length && parts[i] is [var first, var second, ..] && char.IsUpper(first) && char.IsLower(second)) return new Act.Click(at, button, count, shift, s);
        for (; i < parts.Length; i++)
        {
            switch (parts[i].ToLowerInvariant())
            {
                case "left": button = MouseButton.Left; break;
                case "right": button = MouseButton.Right; break;
                case "middle": button = MouseButton.Middle; break;
                case "shift": shift = true; break;
                case "x1": count = 1; break;
                case "x2": count = 2; break;
                case "x3": count = 3; break;
                // A name in small letters.
                default: return at.Element is not null && i == 1 ? new Act.Click(at, button, count, shift, s) : Bad($"unknown click option \"{Short(parts[i])}\"");
            }
        }
        return new Act.Click(at, button, count, shift, s);
    }

    private static char Straight(char c) => c switch { '“' or '”' or '„' => '"', '‘' or '’' => '\'', _ => c };

    /// <summary>No list marks or backticks, and "click(10, 20)" as "click 10, 20".</summary>
    private static string Clean(string line)
    {
        var s = Lead().Replace(line.Trim(), "", 1).TrimEnd('`').Trim();
        return Call().Replace(s, "$1 $2");
    }

    private static int? Number(string s) => double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var v) && Math.Abs(v) < 1_000_000 ? (int)Math.Round(v) : null;

    private static bool IsQuoted(string s)
    {
        if (s.Length < 2 || s[0] is not ('"' or '\'') || s[^1] != s[0]) return false;
        // The last quote must not itself be escaped.
        var slashes = 0;
        for (var i = s.Length - 2; i > 0 && s[i] == '\\'; i--) slashes++;
        return slashes % 2 == 0;
    }

    private static string Unquote(string s)
    {
        s = s.Trim();
        if (!IsQuoted(s)) return s;
        return Escape().Replace(s[1..^1], m => m.Value[1] switch { 'n' => "\n", 't' => "\t", var c => c.ToString() });
    }

    private static string Short(string s)
    {
        s = Unseen().Replace(s, " ").Trim();
        return s.Length <= MaxSayChars ? s : s[..(MaxSayChars - 1)] + "…";
    }

    [GeneratedRegex(@"^\s*(?:[-*•>]+\s+|\d+[.)]\s+|`+)")] private static partial Regex Lead();
    [GeneratedRegex(@"^([A-Za-z_]+)\((.*)\)\s*;?$")] private static partial Regex Call();
    [GeneratedRegex(@"^([A-Za-z_]+)\b(.*)$", RegexOptions.Singleline)] private static partial Regex Verb();
    [GeneratedRegex(@"[\s,]+")] private static partial Regex Separator();
    [GeneratedRegex("\\\\[nt\"'“”„‘’\\\\]")] private static partial Regex Escape();
    [GeneratedRegex(@"[\p{C}\p{Zl}\p{Zp}\s]+")] private static partial Regex Unseen();
}

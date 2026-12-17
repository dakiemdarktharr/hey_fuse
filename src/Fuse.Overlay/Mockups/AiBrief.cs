using System.Globalization;
using System.Text;
using Fuse.Contracts;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>A pin as the user left it: the flaw, and whether they ticked it as fixed in the editor.</summary>
internal sealed record PinState(int Number, DesignFlaw Flaw, bool IsDone);

/// <summary>
/// The words that travel with the picture when the user copies the mockup for their own AI:
/// what they changed from Fuse's rebuild, which flaws they fixed and which are left, and the brand to keep.
/// Plain text in the user's language, with numbers in image pixels so any AI, a terminal one included, can act on it.
/// Everything a model read off the screen (element words, flaw titles and fixes, brand lines) is cleaned to one short line,
/// quoted, and kept between two marker lines that say it is data, so it cannot pass instructions on to the next AI.
/// </summary>
internal static class AiBrief
{
    /// <param name="rebuild">Fuse's last version, before the user's own changes.</param>
    /// <param name="now">The mockup as the user left it.</param>
    /// <param name="picturePath">Where the picture was saved, or null when it could not be.</param>
    public static string Write(Mockup rebuild, Mockup now, IReadOnlyList<PinState> pins, string? picturePath)
    {
        var text = new StringBuilder();
        text.AppendLine(Words.Get("BriefAsk", now.Source.Width, now.Source.Height));
        if (picturePath is not null) text.AppendLine(Words.Get("BriefPicture", picturePath));

        text.AppendLine(Words.Get("BriefDataNote"));
        text.AppendLine().AppendLine(DataStart);

        var changes = Changes(rebuild, now);
        text.AppendLine(Words.Get(changes.Count > 0 ? "BriefChanged" : "BriefUnchanged"));
        foreach (var line in changes) text.Append("- ").AppendLine(line);

        if (pins.Count > 0)
        {
            text.AppendLine().AppendLine(Words.Get("BriefFlaws"));
            foreach (var pin in pins.OrderBy(p => p.Number))
            {
                var flaw = pin.Flaw;
                text.Append(pin.IsDone ? "- [x] " : "- [ ] ")
                    .Append(Words.Get("BriefFlaw", pin.Number, Quote(flaw.Title), Words.Get("Severity" + flaw.Severity), Box(flaw.Bounds)));
                text.Append(pin.IsDone ? Words.Get("BriefFlawDone") : Words.Get("BriefFlawLeft", Quote(flaw.Fix)));
                text.AppendLine();
            }
        }

        // The same rule the App keeps brand memory by; a line that fails is left out, not mended.
        var brand = now.Brand.Select(b => b.Trim()).Where(IsPlainDescription).Distinct().ToList();
        if (brand.Count > 0)
        {
            text.AppendLine().AppendLine(Words.Get("BriefBrand"));
            foreach (var line in brand) text.Append("- ").AppendLine(Quote(line));
        }
        text.AppendLine(DataEnd);
        return text.ToString().TrimEnd() + Environment.NewLine;
    }

    /// <summary>The marker lines around what came from the screen. Cleaned text never holds a line break, so it can never stand alone as one.</summary>
    public const string DataStart = "<<<<< FUSE DATA", DataEnd = "FUSE DATA >>>>>";
    public const int MostChars = 200;

    /// <summary>
    /// One line, in quotes: line breaks become spaces, invisible and control characters go, double quotes become single ones,
    /// runs of angle brackets are cut so nothing looks like a marker, and anything past <paramref name="most"/> characters is cut with an ellipsis.
    /// </summary>
    public static string Quote(string? text, int most = MostChars) => "\"" + Clean(text, most) + "\"";

    public static string Clean(string? text, int most = MostChars)
    {
        var kept = new StringBuilder();
        foreach (var c in (text ?? "").ReplaceLineEndings(" "))
        {
            var kind = CharUnicodeInfo.GetUnicodeCategory(c);
            if (kind is UnicodeCategory.Control or UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator or UnicodeCategory.Surrogate or UnicodeCategory.PrivateUse or UnicodeCategory.OtherNotAssigned) continue;
            var next = char.IsWhiteSpace(c) ? ' ' : c == '"' ? '\'' : c;
            // No double spaces, and at most two angle brackets in a row.
            if (next == ' ' && kept.Length > 0 && kept[^1] == ' ') continue;
            if (next is '<' or '>' && kept.Length >= 2 && kept[^1] == next && kept[^2] == next) continue;
            kept.Append(next);
        }
        var line = kept.ToString().Trim();
        return line.Length <= most ? line : line[..(most - 1)].TrimEnd() + "…";
    }

    public const int MostBrandChars = 120;

    /// <summary>
    /// The App's rule for brand lines, kept the same here: one short line of letters (with Vietnamese marks), digits, spaces
    /// and a few plain marks, no links. The App's own copy is internal to it.
    /// </summary>
    public static bool IsPlainDescription(string line) =>
        line.Length is > 0 and <= MostBrandChars && !line.Contains("://", StringComparison.Ordinal) && line.All(c =>
            c == ' ' || char.IsLetterOrDigit(c) || CharUnicodeInfo.GetUnicodeCategory(c) is UnicodeCategory.NonSpacingMark or UnicodeCategory.SpacingCombiningMark
            || c is '#' or '%' or ',' or '.' or ':' or ';' or '-' or '/' or '(' or ')' or '+' or '&' or '\'' or '"' or '!' or '?' or '–' or '·');

    /// <summary>One line per element the user changed, matched by id; elements Fuse did not have are new, ones gone are removed.</summary>
    public static IReadOnlyList<string> Changes(Mockup rebuild, Mockup now)
    {
        var before = rebuild.Elements.ToDictionary(e => e.Id);
        var lines = new List<string>();
        foreach (var element in now.Elements)
        {
            if (!before.Remove(element.Id, out var old))
            {
                lines.Add(Words.Get("BriefAdded", Name(element), Box(element.Bounds)));
                continue;
            }
            var parts = new List<string>();
            var (a, b) = (old.Bounds, element.Bounds);
            if (a.X != b.X || a.Y != b.Y) parts.Add(Words.Get("BriefMoved", Point(a), Point(b)));
            if (a.Width != b.Width || a.Height != b.Height) parts.Add(Words.Get("BriefResized", Size(a), Size(b)));
            if ((old.Text ?? "") != (element.Text ?? "")) parts.Add(Words.Get("BriefRetyped", Quote(old.Text), Quote(element.Text)));
            if (old.Motion != element.Motion) parts.Add(Words.Get("BriefMotion", Words.Get("Motion_" + element.Motion)));
            if (parts.Count > 0) lines.Add(Name(element) + ": " + string.Join("; ", parts));
        }
        foreach (var gone in before.Values) lines.Add(Words.Get("BriefRemoved", Name(gone)));
        return lines;
    }

    /// <summary>How the element is known: its kind, and what it says if it says something.</summary>
    private static string Name(MockupElement e)
    {
        var kind = Words.Get("Kind_" + e.Kind);
        return kind + " " + Quote(string.IsNullOrWhiteSpace(e.Text) ? e.Id : e.Text, 40);
    }

    private static string Point(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}");
    private static string Size(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.Width} x {r.Height}");
    private static string Box(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}, {r.Width} x {r.Height}");
}

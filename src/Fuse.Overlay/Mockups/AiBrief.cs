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
/// Plain text, with numbers in image pixels so any AI, a terminal one included, can act on it.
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

    /// <summary>
    /// The same for a live page: the picture is the page itself with the user's changes, so the list is what tells the AI which of
    /// its thousand details to touch, and what must go on working.
    /// </summary>
    /// <param name="flaws">What was still not right when Fuse checked an earlier change.</param>
    public static string WriteLive(Mockup original, Mockup now, IReadOnlyList<PinState> flaws, string? picturePath)
    {
        var left = Pending(original, now, flaws);
        var text = new StringBuilder();
        text.AppendLine(Words.Get("LiveAsk", now.Source.Width, now.Source.Height));
        if (picturePath is not null) text.AppendLine(Words.Get("BriefPicture", picturePath));
        text.AppendLine(Words.Get("LiveRules"));
        if (now.Notes.Count > 0 || left.Length > 0 || LiveChanges(original, now).Count > 0) text.AppendLine(Words.Get("LiveNotesInPicture", now.Source.Width, now.Source.Height));
        text.AppendLine(Words.Get("LiveDataNote"));
        text.AppendLine().AppendLine(DataStart);

        var changes = LiveChanges(original, now);
        if (changes.Count > 0) text.AppendLine(Words.Get("LiveChanges"));
        foreach (var line in changes) text.Append("- ").AppendLine(line);
        // These carry names read off the page, so they stay in quotes whole.
        if (left.Length > 0)
        {
            if (changes.Count > 0) text.AppendLine();
            text.AppendLine(Words.Get("LiveLeft"));
            foreach (var flaw in left) text.Append("- ").Append(Left(flaw)).AppendLine(" " + Words.Get("LiveNoteAt", Box(flaw.Bounds)));
        }
        if (now.Notes.Count > 0)
        {
            if (changes.Count + left.Length > 0) text.AppendLine();
            text.AppendLine(Words.Get("LiveNotes"));
            foreach (var (index, note) in now.Notes.Index())
            {
                text.Append(CultureInfo.InvariantCulture, $"{flaws.Count + index + 1}. ").Append(Quote(note.Text, MostOwnChars)).Append(note.Area is { } area ? " " + Words.Get("LiveNoteAt", Box(area)) : " " + Words.Get("LiveNotePage"));
                foreach (var picture in note.Pictures) text.Append(' ').Append(Words.Get("LiveNotePicture", Quote(picture, 400)));
                text.AppendLine();
            }
        }
        // An outstanding removal is still a removal even when this copy edits another control.
        bool Removed(MockupElement e) => left.Any(f => f.Severity == FlawSeverity.Major && f.Bounds == e.Bounds
            && f.Title == Words.Get("CheckStillThere", Name(e)) && f.Fix == Words.Get("CheckTakeAway"));
        // The pin is on the card. Include its contents unless the user dragged them clear.
        var removed = now.Elements.Where(Removed).ToArray();
        var works = now.Elements.Where(e => e.Control is not null && !string.IsNullOrWhiteSpace(e.Text)
                && !removed.Any(parent => parent.Id == e.Id || LiveTree.Holds(parent.Bounds, e.Bounds)))
            .OrderBy(e => e.Bounds.Y).ThenBy(e => e.Bounds.X).Select(e => $"{e.Control} {Quote(e.Text, 60)}").Distinct().ToArray();
        if (works.Length > 0)
        {
            text.AppendLine().AppendLine(Words.Get("LiveWorks"));
            foreach (var line in works.Take(MostWorks)) text.Append("- ").AppendLine(line);
            if (works.Length > MostWorks) text.Append("- ").AppendLine(Words.Get("LiveWorksMore", works.Length - MostWorks));
        }
        text.AppendLine(DataEnd);
        return text.ToString().TrimEnd() + Environment.NewLine;
    }

    /// <summary>What is still not right, in quotes: it carries names read off the page. The picture shows the same words.</summary>
    public static string Left(DesignFlaw flaw) => Quote(flaw.Title) + (flaw.Fix.Length > 0 ? ": " + Quote(flaw.Fix, MostOwnChars) : "");

    private const int MostWorks = 60;

    /// <summary>Keep the pin numbering, but leave superseded instructions out of both the picture and the text.</summary>
    public static DesignFlaw[] Pending(Mockup original, Mockup now, IReadOnlyList<PinState> pins)
    {
        if (pins.Count == 0) return [];
        var all = now.Elements.ToDictionary(e => e.Id);
        var tree = new LiveTree(original);
        // A check pin names the part at its current bounds. A new move must not cancel a request to change its words.
        bool Replaced(DesignFlaw flaw, MockupElement was)
        {
            if (flaw.Bounds != was.Bounds || flaw.Severity != FlawSeverity.Major) return false;
            bool Is(string key) => flaw.Title == Words.Get(key, Name(was));
            if (!all.TryGetValue(was.Id, out var e))
                return Is("CheckPlace") || Is("CheckSize") || Is("CheckTurn") || Is("CheckText") || Is("CheckColour") || Is("CheckStillThere");
            if (Is("CheckStillThere")) return LiveCheck.Changes(was, e, now).Count != 0;
            var arranged = now.Arranged.Any(a => a.Ids.Contains(was.Id));
            if (Is("CheckPlace")) return (arranged || tree.IsMoved(e, all, now.Arranged)) && flaw.Fix != LiveCheck.PlaceFix(was.Bounds, e.Bounds);
            if (Is("CheckSize")) return e.Bounds.Width != was.Bounds.Width || e.Bounds.Height != was.Bounds.Height;
            if (Is("CheckTurn")) return e.Angle != was.Angle;
            if (Is("CheckText")) return e.Text != was.Text;
            if (Is("CheckColour")) return e.FillHex != was.FillHex || e.TextHex != was.TextHex;
            return arranged && (Is("CheckNotRow") || Is("CheckNotColumn"));
        }
        bool ReplacedMember(string id) => !all.ContainsKey(id) || now.Arranged.Any(a => a.Ids.Contains(id));
        return [.. pins.Where(p => !p.IsDone && !p.Flaw.ArrangementIds.Any(ReplacedMember)
            && !original.Elements.Any(e => Replaced(p.Flaw, e))).Select(p => p.Flaw)];
    }

    /// <summary>One line for each thing the user changed. What only went along with something is not repeated.</summary>
    public static IReadOnlyList<string> LiveChanges(Mockup original, Mockup now)
    {
        var tree = new LiveTree(original);
        var all = now.Elements.ToDictionary(e => e.Id);
        var lines = new List<string>();
        foreach (var switched in now.Arranged)
        {
            MockupElement[] things = [.. switched.Ids.Where(all.ContainsKey).Select(i => all[i])];
            if (things.Length < 2) continue;
            lines.Add(Words.Get(switched.IsColumn ? "LiveToColumn" : "LiveToRow", string.Join(", ", things.Select(Name))));
        }
        foreach (var was in original.Elements)
        {
            if (!all.TryGetValue(was.Id, out var e))
            {
                if (tree.Parent(was.Id) is { } p && !all.ContainsKey(p)) continue;
                lines.Add(Words.Get("BriefRemoved", Name(was)) + (tree.TookAlong(was.Id, all) ? Words.Get("LiveWithAll") : ""));
                continue;
            }
            if (tree.IsCarried(e, all)) continue;
            var parts = new List<string>();
            var (a, b) = (was.Bounds, e.Bounds);
            // Else it is said in the line about the row or column, or by the thing it lies on.
            if (tree.IsMoved(e, all, now.Arranged)) parts.Add(tree.IsAtItsPlace(e) ? Words.Get("LiveStays", Point(a)) : Words.Get("BriefMoved", Point(a), Point(b)) + (tree.TookAlong(e.Id, all) ? Words.Get("LiveWithAll") : ""));
            if (a.Width != b.Width || a.Height != b.Height) parts.Add(Words.Get("BriefResized", Size(a), Size(b)));
            if (e.Angle != 0) parts.Add(Words.Get("LiveTurned", e.Angle));
            if ((was.Text ?? "") != (e.Text ?? "")) parts.Add(Words.Get("BriefRetyped", Quote(was.Text), Quote(e.Text, MostOwnChars)));
            if (was.FillHex != e.FillHex) parts.Add(Words.Get("LiveFill", was.FillHex ?? "-", e.FillHex ?? "-"));
            if (was.TextHex != e.TextHex) parts.Add(Words.Get("LiveInk", was.TextHex ?? "-", e.TextHex ?? "-"));
            if (parts.Count > 0) lines.Add(Name(was) + Words.Get("LiveAt", Box(a)) + ": " + string.Join("; ", parts));
        }
        return lines;
    }

    /// <summary>The marker lines around what came from the screen. Cleaned text never holds a line break, so it can never stand alone as one.</summary>
    public const string DataStart = "<<<<< FUSE DATA", DataEnd = "FUSE DATA >>>>>";
    public const int MostChars = 200;
    /// <summary>For words the user wrote, which the other AI is to put on the page or do whole.</summary>
    public const int MostOwnChars = 2000;

    /// <summary>
    /// One line, in quotes: line breaks become spaces, invisible and control characters go, double quotes become single ones,
    /// runs of angle brackets are cut so nothing looks like a marker, and anything past <paramref name="most"/> characters is cut with an ellipsis.
    /// </summary>
    public static string Quote(string? text, int most = MostChars) => "\"" + Clean(text, most) + "\"";

    public static string Clean(string? text, int most = MostChars)
    {
        var kept = new StringBuilder();
        var rest = (text ?? "").ReplaceLineEndings(" ").AsSpan();
        while (rest.Length > 0)
        {
            // Half an emoji is no character, and is left out.
            var isWhole = Rune.DecodeFromUtf16(rest, out var rune, out var length) == System.Buffers.OperationStatus.Done;
            rest = rest[length..];
            if (!isWhole || Rune.GetUnicodeCategory(rune) is UnicodeCategory.Control or UnicodeCategory.Format or UnicodeCategory.LineSeparator or UnicodeCategory.ParagraphSeparator or UnicodeCategory.PrivateUse or UnicodeCategory.OtherNotAssigned) continue;
            // Marks of other kinds that draw nothing either: words hidden in them would reach the AI unseen.
            if (PanelFactory.DrawsNothing(rune)) continue;
            if (!rune.IsBmp)
            {
                kept.Append(rune.ToString());
                continue;
            }
            var c = (char)rune.Value;
            var next = char.IsWhiteSpace(c) ? ' ' : c == '"' ? '\'' : c;
            // No double spaces, and at most two angle brackets in a row.
            if (next == ' ' && kept.Length > 0 && kept[^1] == ' ') continue;
            if (next is '<' or '>' && kept.Length >= 2 && kept[^1] == next && kept[^2] == next) continue;
            kept.Append(next);
        }
        var line = kept.ToString().Trim();
        return line.Length <= most ? line : line[..(char.IsHighSurrogate(line[most - 2]) ? most - 2 : most - 1)].TrimEnd() + "…";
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
            if ((old.Text ?? "") != (element.Text ?? "")) parts.Add(Words.Get("BriefRetyped", Quote(old.Text), Quote(element.Text, MostOwnChars)));
            if (old.Motion != element.Motion) parts.Add(Words.Get("BriefMotion", Words.Get("Motion_" + element.Motion)));
            if (parts.Count > 0) lines.Add(Name(element) + ": " + string.Join("; ", parts));
        }
        foreach (var gone in before.Values) lines.Add(Words.Get("BriefRemoved", Name(gone)));
        return lines;
    }

    /// <summary>How the element is known: its kind, and what it says if it says something.</summary>
    internal static string Name(MockupElement e)
    {
        var kind = Words.Get("Kind_" + e.Kind);
        if (e.Control is { } does) kind = char.ToUpperInvariant(does[0]) + does[1..];
        // On a live page an id says nothing to anyone else, and a panel is known by its words.
        if (e.UsesSourcePixels && string.IsNullOrWhiteSpace(e.Text) && e.Id.StartsWith("part-", StringComparison.Ordinal)) return Words.Get("LiveUnnamed", kind, Box(e.Bounds));
        if (e.Kind == MockupKind.Box && e.Id.StartsWith("part-", StringComparison.Ordinal)) return Words.Get("LivePanel", Quote(e.Text, 60));
        return kind + " " + Quote(string.IsNullOrWhiteSpace(e.Text) ? e.Id : e.Text, 40);
    }

    private static string Point(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}");
    private static string Size(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.Width} x {r.Height}");
    private static string Box(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}, {r.Width} x {r.Height}");
}

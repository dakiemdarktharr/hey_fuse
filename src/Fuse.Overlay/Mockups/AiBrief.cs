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

        var changes = Changes(rebuild, now);
        text.AppendLine().AppendLine(Words.Get(changes.Count > 0 ? "BriefChanged" : "BriefUnchanged"));
        foreach (var line in changes) text.Append("- ").AppendLine(line);

        if (pins.Count > 0)
        {
            text.AppendLine().AppendLine(Words.Get("BriefFlaws"));
            foreach (var pin in pins.OrderBy(p => p.Number))
            {
                var flaw = pin.Flaw;
                text.Append(pin.IsDone ? "- [x] " : "- [ ] ")
                    .Append(Words.Get("BriefFlaw", pin.Number, flaw.Title.Trim(), Words.Get("Severity" + flaw.Severity), Box(flaw.Bounds)));
                text.Append(pin.IsDone ? Words.Get("BriefFlawDone") : Words.Get("BriefFlawLeft", flaw.Fix.Trim()));
                text.AppendLine();
            }
        }

        var brand = now.Brand.Where(b => !string.IsNullOrWhiteSpace(b)).Select(b => b.Trim()).ToList();
        if (brand.Count > 0)
        {
            text.AppendLine().AppendLine(Words.Get("BriefBrand"));
            foreach (var line in brand) text.Append("- ").AppendLine(line);
        }
        return text.ToString().TrimEnd() + Environment.NewLine;
    }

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
            if ((old.Text ?? "") != (element.Text ?? "")) parts.Add(Words.Get("BriefRetyped", old.Text ?? "", element.Text ?? ""));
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
        if (string.IsNullOrWhiteSpace(e.Text)) return $"{kind} \"{e.Id}\"";
        var said = e.Text.ReplaceLineEndings(" ").Trim();
        if (said.Length > 40) said = said[..39] + "…";
        return $"{kind} \"{said}\"";
    }

    private static string Point(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}");
    private static string Size(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.Width} x {r.Height}");
    private static string Box(PixelRect r) => string.Create(CultureInfo.InvariantCulture, $"{r.X}, {r.Y}, {r.Width} x {r.Height}");
}

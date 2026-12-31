using Fuse.Contracts;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// Looks at a page again after another AI changed it: which of the user's changes are there, which are not, and whether everything that
/// could be pressed or filled in still exists. What Windows tells is compared, so a page that says nothing about itself cannot be checked.
/// </summary>
public static class LiveCheck
{
    private const int MostFlaws = 12;
    /// <summary>How much of what has a name must be there again for it to be the same page: little, for it may be scrolled.</summary>
    private const double SamePage = .4;
    /// <summary>
    /// The same under another title. Two documents of one app share its bars and often their layout, so nearly everything the user left
    /// alone must be there; what a title counts, or a new one, still does not hide the page.
    /// </summary>
    private const double SamePageRenamed = .9;

    /// <param name="Landed">How many of the changes are there.</param>
    /// <param name="Wanted">How many there were.</param>
    /// <param name="Left">What is not, each with where it is now and what to do; also what got lost, and the notes only the user can judge.</param>
    public sealed record Result(int Landed, int Wanted, IReadOnlyList<DesignFlaw> Left);

    /// <param name="before">The page as the user found it.</param>
    /// <param name="wanted">The same page as they changed it.</param>
    /// <param name="now">The page taken apart again.</param>
    /// <returns>Null when this is another page.</returns>
    public static Result? Compare(Mockup before, Mockup wanted, Mockup now)
    {
        var tree = new LiveTree(before);
        var all = wanted.Elements.ToDictionary(e => e.Id);
        var free = now.Elements.Where(e => Key(e) is not null).GroupBy(e => Key(e)!).ToDictionary(g => g.Key, g => g.ToList());

        // Unchanged things first: they tell whether this is the page, and how far it is scrolled.
        var seen = new Dictionary<string, MockupElement>();
        MockupElement[] named = [.. before.Elements.Where(e => Key(e) is not null)];
        foreach (var e in named)
            if (Free(e, e.Bounds) is { } match)
            {
                free[Key(e)!].Remove(match);
                seen[e.Id] = match;
            }
        if (named.Length == 0 || seen.Count < Math.Max(1, named.Length * SamePage)) return null;
        MockupElement[] still = [.. named.Where(e => seen.ContainsKey(e.Id) && all.TryGetValue(e.Id, out var w) && w.Bounds == e.Bounds)];
        int dx = Middle(still.Select(e => seen[e.Id].Bounds.X - e.Bounds.X)), dy = Middle(still.Select(e => seen[e.Id].Bounds.Y - e.Bounds.Y));
        if (before.WindowTitle != now.WindowTitle)
        {
            // Not a panel, which is named after what is on it, nor what has scrolled out of the window.
            MockupElement[] alone = [.. named.Where(e => e.Kind != MockupKind.Box && all.TryGetValue(e.Id, out var w) && w.Text == e.Text
                && LivePage.Meet(Moved(e.Bounds, dx, dy), new(0, 0, now.Source.Width, now.Source.Height)) is not null)];
            if (alone.Length == 0 || alone.Count(e => seen.ContainsKey(e.Id)) < alone.Length * SamePageRenamed) return null;
        }

        int landed = 0, asked = 0;
        var left = new List<DesignFlaw>();
        // Words that Fuse made readable on a panel's new colour belong to the change of the panel.
        bool IsPaintedAlong(MockupElement was, MockupElement want) => was.TextHex != want.TextHex && was.FillHex == want.FillHex
            && tree.Around(was.Id).Any(p => all.TryGetValue(p, out var panel) && tree.Before(p)!.FillHex != panel.FillHex);
        var arranged = wanted.Arranged.SelectMany(a => a.Ids).ToHashSet();
        foreach (var switched in wanted.Arranged)
        {
            var things = switched.Ids.Where(seen.ContainsKey).Select(i => seen[i]).ToArray();
            if (things.Length < 2) continue;
            var first = things[0].Bounds;
            // A few pixels over each other do not make a column.
            var isColumn = things.Skip(1).All(t => Math.Min(t.Bounds.X + t.Bounds.Width, first.X + first.Width) - Math.Max(t.Bounds.X, first.X) > Math.Min(t.Bounds.Width, first.Width) * .3);
            Say(isColumn == switched.IsColumn, Words.Get(switched.IsColumn ? "CheckNotColumn" : "CheckNotRow", Name(things[0])), Words.Get(switched.IsColumn ? "CheckMakeColumn" : "CheckMakeRow", string.Join(", ", things.Select(Name))), first, FlawSeverity.Major);
        }
        foreach (var was in before.Elements)
        {
            if (!all.TryGetValue(was.Id, out var want))
            {
                // Taking a panel away takes what is on it; one line for the panel says it.
                if (Key(was) is null || tree.Parent(was.Id) is { } p && !all.ContainsKey(p)) continue;
                Say(!seen.TryGetValue(was.Id, out var there), Words.Get("CheckStillThere", Name(was)), Words.Get("CheckTakeAway"), there?.Bounds ?? was.Bounds, FlawSeverity.Major);
                continue;
            }
            if (tree.IsCarried(want, all) || Key(was) is null) continue;
            var retyped = want.Text != was.Text;
            var it = retyped ? Free(want, want.Bounds) : seen.GetValueOrDefault(was.Id);
            // A panel is known by its words; when those changed, by what still lies on it.
            if (it is null && was.Kind == MockupKind.Box)
                it = now.Elements.Where(e => e.Kind == MockupKind.Box && before.Elements.Any(c => tree.Parent(c.Id) == was.Id && seen.TryGetValue(c.Id, out var child) && LiveTree.Holds(e.Bounds, child.Bounds))).MinBy(e => LivePage.Area(e.Bounds));
            var place = Moved(want.Bounds, dx, dy);
            if (retyped) Say(it is not null, Words.Get("CheckText", Name(was)), Words.Get("CheckTextNow", AiBrief.Clean(want.Text, 80)), seen.GetValueOrDefault(was.Id)?.Bounds ?? place, FlawSeverity.Major);
            if (it is null)
            {
                // Something the user did not take away and that is not there is said below, if it did something.
                if (!retyped && was.Control is null) Say(false, Words.Get("CheckGone", Name(was)), Words.Get("CheckBring"), place, FlawSeverity.Minor);
                continue;
            }
            var near = Math.Max(12, before.Source.Width / 40);
            if (want.Angle != 0)
            {
                // Windows gives the box around a turned thing.
                var (w, h) = Around(want);
                Say(Math.Abs(it.Bounds.Width - w) <= Math.Max(near, w * .12) && Math.Abs(it.Bounds.Height - h) <= Math.Max(near, h * .12), Words.Get("CheckTurn", Name(it)), Words.Get("CheckTurnTo", want.Angle), it.Bounds, FlawSeverity.Major);
            }
            else if (want.Bounds.Width != was.Bounds.Width || want.Bounds.Height != was.Bounds.Height)
                Say(Close(it.Bounds.Width, want.Bounds.Width) && Close(it.Bounds.Height, want.Bounds.Height), Words.Get("CheckSize", Name(it)), Words.Get("CheckSizeTo", want.Bounds.Width, want.Bounds.Height), it.Bounds, FlawSeverity.Major);
            var isShifted = tree.Parent(was.Id) is not { } on || !all.TryGetValue(on, out var panel) || tree.Before(on) is var had && (want.Bounds.X - was.Bounds.X != panel.Bounds.X - had!.Bounds.X || want.Bounds.Y - was.Bounds.Y != panel.Bounds.Y - had.Bounds.Y);
            if ((want.Bounds.X != was.Bounds.X || want.Bounds.Y != was.Bounds.Y) && isShifted && want.Angle == 0 && !arranged.Contains(was.Id) && !tree.Around(was.Id).Any(arranged.Contains))
                Say(Math.Abs(it.Bounds.X - place.X) <= near && Math.Abs(it.Bounds.Y - place.Y) <= near, Words.Get("CheckPlace", Name(it)), Words.Get("CheckPlaceTo", Toward(it.Bounds, place)), it.Bounds, FlawSeverity.Major);
            string[] wrong = [.. new[] { (was.FillHex, want.FillHex, it.FillHex), (was.TextHex, want.TextHex, it.TextHex) }
                .Where(c => c.Item1 != c.Item2 && c.Item2 is not null && !(MockupArt.Parse(c.Item3) is { } seenNow && Pixels.Distance(seenNow, MockupArt.Parse(c.Item2)!.Value) <= 24)).Select(c => c.Item2!)];
            if (IsPaintedAlong(was, want))
            {
                // Not a change the user made, but words nobody can read must still be said.
                if (it.TextHex is not null && wrong.Length > 0 && tree.Around(was.Id).Any(p => seen.TryGetValue(p, out var on) && on.FillHex is not null && on.FillHex != tree.Before(p)!.FillHex))
                    left.Add(new(Words.Get("CheckColour", Name(it)), Words.Get("CheckColourTo", string.Join(", ", wrong)), FlawSeverity.Major, LivePage.Meet(it.Bounds, new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40)));
            }
            else if (was.FillHex != want.FillHex || was.TextHex != want.TextHex)
                Say(wrong.Length == 0, Words.Get("CheckColour", Name(it)), Words.Get("CheckColourTo", string.Join(", ", wrong)), it.Bounds, FlawSeverity.Major);
        }
        // Nothing that worked may be lost. What has scrolled out of the window cannot be told.
        foreach (var was in before.Elements)
            if (was.Control is not null && all.TryGetValue(was.Id, out var kept) && kept.Text == was.Text && Key(was) is not null && !seen.ContainsKey(was.Id)
                && LivePage.Meet(Moved(was.Bounds, dx, dy), new(0, 0, now.Source.Width, now.Source.Height)) is { } spot)
                left.Insert(0, new(Words.Get("CheckLost", Name(was)), Words.Get("CheckLostFix", was.Control), FlawSeverity.Critical, spot));
        // The user's words cannot be measured, so they judge them.
        foreach (var note in wanted.Notes)
            left.Add(new(AiBrief.Clean(note.Text, 80), Words.Get("CheckNote"), FlawSeverity.Minor, note.Area is { } area ? LivePage.Meet(Moved(area, dx, dy), new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40) : new(0, 0, 40, 40)));
        return new(landed, asked, [.. left.Take(MostFlaws)]);

        void Say(bool isThere, string title, string fix, PixelRect at, FlawSeverity severity)
        {
            asked++;
            if (isThere) landed++;
            else left.Add(new(title, fix, severity, LivePage.Meet(at, new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40)));
        }

        MockupElement? Free(MockupElement e, PixelRect near) => Key(e) is { } key && free.TryGetValue(key, out var some)
            ? some.MinBy(s => Math.Abs(s.Bounds.X - near.X) + Math.Abs(s.Bounds.Y - near.Y)) : null;
    }

    /// <summary>The same thing on two looks at a page: what it does, or that it is a panel or a picture, and what it says.</summary>
    private static string? Key(MockupElement e) => string.IsNullOrWhiteSpace(e.Text) ? null
        : (e.Control ?? (e.Kind is MockupKind.Box or MockupKind.Image ? e.Kind.ToString() : "words")) + " " + string.Join(' ', e.Text.ToLowerInvariant().Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));

    private static string Name(MockupElement e) => AiBrief.Name(e);
    private static PixelRect Moved(PixelRect r, int dx, int dy) => r with { X = r.X + dx, Y = r.Y + dy };
    private static bool Close(int a, int b) => Math.Abs(a - b) <= Math.Max(8, b * .08);

    private static int Middle(IEnumerable<int> values)
    {
        int[] sorted = [.. values.Order()];
        return sorted.Length == 0 ? 0 : sorted[sorted.Length / 2];
    }

    private static (double Width, double Height) Around(MockupElement e)
    {
        double a = e.Angle * Math.PI / 180, c = Math.Abs(Math.Cos(a)), s = Math.Abs(Math.Sin(a));
        return (e.Bounds.Width * c + e.Bounds.Height * s, e.Bounds.Width * s + e.Bounds.Height * c);
    }

    private static string Toward(PixelRect from, PixelRect to)
    {
        int x = to.X - from.X, y = to.Y - from.Y;
        var ways = new List<string>();
        if (Math.Abs(x) > 4) ways.Add(Words.Get(x > 0 ? "CheckRight" : "CheckLeft", Math.Abs(x)));
        if (Math.Abs(y) > 4) ways.Add(Words.Get(y > 0 ? "CheckDown" : "CheckUp", Math.Abs(y)));
        return string.Join(", ", ways);
    }
}

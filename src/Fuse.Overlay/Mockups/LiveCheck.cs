using System.Windows.Media;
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
    /// <param name="Wanted">How many could be checked.</param>
    /// <param name="Left">What is not, each with where it is now and what to do; also what got lost, and the notes only the user can judge.</param>
    public sealed record Result(int Landed, int Wanted, IReadOnlyList<DesignFlaw> Left)
    {
        /// <summary>Changes nobody can tell about: to something without a name, or to something that is out of the window now.</summary>
        public int Unknown => Unnamed + OutOfView;
        public int Unnamed { get; init; }
        /// <summary>These can be told once the page is scrolled to them.</summary>
        public int OutOfView { get; init; }
    }

    /// <summary>Which part of the page now is which part of the page before.</summary>
    /// <param name="Seen">Found under its old words.</param>
    /// <param name="Reads">Found under the words the user gave it.</param>
    /// <param name="X">How far the page is scrolled.</param>
    /// <param name="Still">What the user left alone and is there: where it was, and where it is.</param>
    private sealed record Matches(Dictionary<string, MockupElement> Seen, Dictionary<string, MockupElement> Reads, int X, int Y, (PixelRect Was, PixelRect Is)[] Still)
    {
        /// <summary>How far the page went at one height: a header may stay where everything under it moves up.</summary>
        public (int X, int Y) At(PixelRect place)
        {
            if (Still.Length == 0) return (X, Y);
            int Off((PixelRect Was, PixelRect Is) s) => Math.Max(0, Math.Max(s.Was.Y - place.Y - place.Height + 1, place.Y - s.Was.Y - s.Was.Height + 1));
            var least = Still.Min(Off);
            var row = Still.Where(s => Off(s) == least).ToArray();
            return (Middle(row.Select(s => s.Is.X - s.Was.X)), Middle(row.Select(s => s.Is.Y - s.Was.Y)));
        }
    }

    /// <returns>Null when this is another page.</returns>
    private static Matches? Match(Mockup before, IReadOnlyDictionary<string, MockupElement> all, Mockup now,
        IReadOnlyDictionary<string, string>? labels = null, IReadOnlySet<string>? overtaken = null)
    {
        var free = now.Elements.Where(e => CandidateKey(e) is not null).GroupBy(e => CandidateKey(e)!).ToDictionary(g => g.Key, g => g.ToList());
        MockupElement[] named = [.. before.Elements.Where(e => Key(e) is not null)];
        if (named.Length == 0) return null;
        bool IsKept(MockupElement e) => all.TryGetValue(e.Id, out var w) && w.Text == e.Text;
        // A part moved by a later copy is not an anchor for measuring scroll.
        bool IsStill(MockupElement e) => IsKept(e) && all[e.Id].Bounds == e.Bounds
            && overtaken?.Contains(e.Id) != true && overtaken?.Contains(e.Id + ":move") != true;

        // What there is only one of tells first how far the page is scrolled, or the nearest of several alike may be its neighbour.
        MockupElement[] single = [.. named.GroupBy(e => Key(e)!).Where(g => g.Count() == 1 && free.GetValueOrDefault(g.Key) is { Count: 1 }).Select(g => g.First()).Where(IsStill)];
        int dx = Middle(single.Select(e => free[Key(e)!][0].Bounds.X - e.Bounds.X)), dy = Middle(single.Select(e => free[Key(e)!][0].Bounds.Y - e.Bounds.Y));

        // Of several alike, those the user left alone have the first choice, then those they changed, and what they took away gets what is left.
        Dictionary<string, MockupElement> seen = [], reads = [];
        foreach (var e in named.Where(IsStill)) Take(seen, e, Key(e), e.Bounds);
        MockupElement[] still = [.. named.Where(e => IsStill(e) && seen.ContainsKey(e.Id))];
        (dx, dy) = (Middle(still.Select(e => seen[e.Id].Bounds.X - e.Bounds.X)), Middle(still.Select(e => seen[e.Id].Bounds.Y - e.Bounds.Y)));
        foreach (var e in named.Where(e => all.ContainsKey(e.Id) && !IsStill(e)))
        {
            var want = all[e.Id];
            var old = Key(e)!;
            // The requested words may already be on a neighbour, as when two labels trade places.
            bool Prefer(string candidate)
            {
                var distance = Nearest(candidate, want.Bounds, e.Bounds);
                var original = Nearest(old, want.Bounds, e.Bounds);
                if (Key(want) is not null) return distance <= original;
                // An unrelated blank button is weaker evidence than the old label at the same distance.
                return distance < original && distance <= Math.Max(12, before.Source.Width / 40);
            }
            if (CandidateKey(want) is { } reworded && reworded != old && Prefer(reworded))
                Take(reads, e, reworded, want.Bounds, e.Bounds);
            else Take(seen, e, old, want.Bounds, e.Bounds);
        }

        // A separate copy may already have renamed the part we are trying to locate.
        if (labels is not null)
            foreach (var e in named)
                if (!reads.ContainsKey(e.Id) && !seen.ContainsKey(e.Id) && labels.TryGetValue(e.Id, out var label) && all.TryGetValue(e.Id, out var target)
                    && (!label.EndsWith(' ') || Nearest(label, target.Bounds, e.Bounds) <= Math.Max(12, before.Source.Width / 40)))
                    Take(seen, e, label, target.Bounds, e.Bounds);

        MockupElement[] kept = [.. named.Where(IsKept)];
        if (kept.Length == 0) kept = [.. named.Where(e => all.ContainsKey(e.Id))];
        if (kept.Length == 0) kept = named;
        foreach (var e in named.Where(e => !all.ContainsKey(e.Id))) Take(seen, e, Key(e), e.Bounds);
        if (kept.Count(e => seen.ContainsKey(e.Id) || reads.ContainsKey(e.Id)) < Math.Max(1, kept.Length * SamePage)) return null;
        if (before.WindowTitle != now.WindowTitle)
        {
            // Not a panel, which is named after what is on it, nor what has scrolled out of the window.
            MockupElement[] alone = [.. named.Where(e => e.Kind != MockupKind.Box && IsKept(e) && LivePage.Meet(Moved(e.Bounds, dx, dy), new(0, 0, now.Source.Width, now.Source.Height)) is not null)];
            if (alone.Length == 0 || alone.Count(e => seen.ContainsKey(e.Id)) < alone.Length * SamePageRenamed) return null;
        }
        return new(seen, reads, dx, dy, [.. still.Select(e => (e.Bounds, seen[e.Id].Bounds))]);

        int Away(MockupElement s, PixelRect[] near) => near.Min(n => Math.Abs(s.Bounds.X - n.X - dx) + Math.Abs(s.Bounds.Y - n.Y - dy));
        int Nearest(string key, params PixelRect[] near) =>
            free.GetValueOrDefault(key) is { Count: > 0 } some ? some.Min(s => Away(s, near)) : int.MaxValue;

        void Take(Dictionary<string, MockupElement> into, MockupElement e, string? key, params PixelRect[] near)
        {
            if (key is null || free.GetValueOrDefault(key) is not { Count: > 0 } some) return;
            var match = some.MinBy(s => Away(s, near))!;
            some.Remove(match);
            into[e.Id] = match;
        }
    }

    // Another copy may start from this label while the rest of this copy is still pending.
    public static Dictionary<string, string> RequestedLabels(Mockup before, Mockup wanted)
    {
        // Copy only records the request. Compare validates unique ids inside the guarded adjustment.
        Dictionary<string, MockupElement> all = [];
        foreach (var e in wanted.Elements) all[e.Id] = e;
        Dictionary<string, string> labels = [];
        foreach (var e in before.Elements)
            if (all.TryGetValue(e.Id, out var target) && target.Text != e.Text && CandidateKey(target) is { } label)
                labels[e.Id] = label;
        return labels;
    }

    public static void RememberLabels(Mockup before, Mockup other, Mockup changes, Dictionary<string, string> labels)
        => RememberChanges(before, other, changes, labels, []);

    /// <summary>Other requested labels and removals, keyed by this copy's ids. Only match across looks at the same page.</summary>
    public static void RememberChanges(Mockup before, Mockup other, Mockup changes, Dictionary<string, string> labels, HashSet<string> overtaken)
    {
        var all = changes.Elements.ToDictionary(e => e.Id);
        var changed = other.Elements.Where(e => !all.TryGetValue(e.Id, out var target) || target.Text != e.Text).ToArray();
        if (changed.Length == 0) return;
        var found = Match(other, all, before);
        // After a second rename only this copy knows how to match the intermediate words.
        var back = labels.Count == 0 ? null : Match(before, before.Elements.ToDictionary(e => e.Id), other, labels);
        var aliases = back?.Seen.Where(pair => labels.ContainsKey(pair.Key)).ToDictionary(pair => pair.Value.Id, pair => pair.Key);
        foreach (var e in changed)
        {
            var id = found?.Seen.GetValueOrDefault(e.Id)?.Id ?? aliases?.GetValueOrDefault(e.Id);
            if (id is null) continue;
            if (!all.TryGetValue(e.Id, out var target)) overtaken.Add(id + ":lost");
            else if (CandidateKey(target) is { } label) labels[id] = label;
        }
    }

    // Only competing instructions replace each other. An id on its own retires the entire part.
    internal static HashSet<string> Changes(MockupElement was, MockupElement want, Mockup page)
    {
        HashSet<string> changes = [];
        if (was.Text != want.Text) changes.Add("text");
        if (was.Angle != want.Angle) changes.Add("turn");
        if (was.FillHex != want.FillHex || was.TextHex != want.TextHex) changes.Add("paint");
        if ((was.Bounds.Width, was.Bounds.Height) != (want.Bounds.Width, want.Bounds.Height)) changes.Add("size");
        if (page.Arranged.Any(a => a.Ids.Contains(was.Id))) changes.Add("arrange");
        if ((was.Bounds.X, was.Bounds.Y) != (want.Bounds.X, want.Bounds.Y) || changes.Contains("arrange")) changes.Add("move");
        return changes;
    }

    public static IReadOnlyCollection<string> Overtaken(Mockup before, Mockup wanted, Mockup laterBefore, Mockup laterWanted, IReadOnlyDictionary<string, string>? labels = null)
    {
        var all = wanted.Elements.ToDictionary(e => e.Id);
        if (Match(before, all, laterBefore, labels) is not { } found) return [];
        var later = laterWanted.Elements.ToDictionary(e => e.Id);
        var tree = new LiveTree(before);
        HashSet<string> removed = [], replaced = [];
        foreach (var was in before.Elements)
        {
            if ((found.Reads.GetValueOrDefault(was.Id) ?? found.Seen.GetValueOrDefault(was.Id)) is not { } there) continue;
            if (!later.TryGetValue(there.Id, out var next))
            {
                removed.Add(was.Id);
                continue;
            }
            var changed = Changes(there, next, laterWanted);
            if (changed.Count == 0) continue;
            if (!all.TryGetValue(was.Id, out var want) || Changes(was, want, wanted).IsSubsetOf(changed)) replaced.Add(was.Id);
            else foreach (var field in changed) replaced.Add(was.Id + ":" + field);
        }
        foreach (var was in before.Elements)
        {
            // A child may have been dragged clear before the user deleted its old panel.
            var there = found.Reads.GetValueOrDefault(was.Id) ?? found.Seen.GetValueOrDefault(was.Id);
            if (removed.Contains(was.Id) || there is null && tree.Around(was.Id).Any(removed.Contains)) replaced.Add(was.Id);
        }
        return replaced;
    }

    /// <param name="before">The page as the user found it.</param>
    /// <param name="wanted">The same page as they changed it.</param>
    /// <param name="now">The page taken apart again.</param>
    /// <param name="overtaken">Parts to say nothing about, because the user has asked for something else there since.</param>
    /// <param name="labels">Alternative names requested in other copies.</param>
    /// <returns>Null when this is another page.</returns>
    public static Result? Compare(Mockup before, Mockup wanted, Mockup now, IReadOnlySet<string>? overtaken = null, IReadOnlyDictionary<string, string>? labels = null)
    {
        var all = wanted.Elements.ToDictionary(e => e.Id);
        if (Match(before, all, now, labels, overtaken) is not { } found) return null;
        var (seen, reads, dx, dy, _) = found;
        var tree = new LiveTree(before);
        bool IsOvertaken(string id) => overtaken?.Contains(id) == true;
        // What was taken away or has another size moves what is under it by about as much. A header that stays while the rest is scrolled
        // looks the same but for the distance.
        var arranged = wanted.Arranged.SelectMany(a => a.Ids).ToHashSet();
        var grown = before.Elements.Where(e => tree.Parent(e.Id) is not { } p || all.ContainsKey(p)).Sum(e =>
            !all.TryGetValue(e.Id, out var want) || arranged.Contains(e.Id) ? e.Bounds.Height : Math.Abs(want.Bounds.Height - e.Bounds.Height));
        PixelRect Placed(PixelRect old) => grown > 0 && found.At(old) is var (x, y) && Math.Abs(y - dy) <= grown + 64 ? Moved(old, x, y) : Moved(old, dx, dy);
        PixelRect? InView(PixelRect old) => LivePage.Meet(Placed(old), new(0, 0, now.Source.Width, now.Source.Height));
        bool IsInView(PixelRect old) => InView(old) is not null;
        MockupElement? Found(string id) => reads.GetValueOrDefault(id) ?? seen.GetValueOrDefault(id);

        int landed = 0, asked = 0, unnamed = 0, outOfView = 0;
        var left = new List<DesignFlaw>();
        // Words that Fuse made readable on a panel's new colour belong to the change of the panel.
        bool IsPaintedAlong(MockupElement was, MockupElement want) => was.TextHex != want.TextHex && was.FillHex == want.FillHex
            && tree.Around(was.Id).Any(p => all.TryGetValue(p, out var panel) && tree.Before(p)!.FillHex != panel.FillHex);
        foreach (var switched in wanted.Arranged)
        {
            if (switched.Ids.Any(id => IsOvertaken(id) || IsOvertaken(id + ":arrange"))) continue;
            var things = switched.Ids.Select(Found).OfType<MockupElement>().ToArray();
            var groups = switched.Groups.Count > 0 ? switched.Groups : [.. switched.Ids.Select(i => new[] { i })];
            // Keep the request until we can see the named groups together.
            bool IsScrolledAway(string id) => tree.Before(id) is { } was && Key(was) is not null && all.TryGetValue(id, out var target)
                && !IsInView(was.Bounds) && !IsInView(target.Bounds);
            if (groups.Any(g => !g.Any(id => Found(id) is not null) && g.Any(IsScrolledAway)))
            {
                outOfView++;
                continue;
            }
            PixelRect[] boxes = [.. groups.Select(g => g.Select(Found).OfType<MockupElement>().Select(e => e.Bounds).ToArray()).Where(g => g.Length > 0).Select(MockupEditor.Union)];
            if (boxes.Length < 2)
            {
                if (groups.Count(g => g.Any(all.ContainsKey)) > 1) unnamed++;
                continue;
            }
            Say(IsArranged(boxes, switched.IsColumn), Words.Get(switched.IsColumn ? "CheckNotColumn" : "CheckNotRow", Name(things[0])), Words.Get(switched.IsColumn ? "CheckMakeColumn" : "CheckMakeRow", string.Join(", ", things.Select(Name))), things[0].Bounds, FlawSeverity.Major, [.. things.Select(e => e.Id)]);
        }
        foreach (var was in before.Elements.Where(e => !IsOvertaken(e.Id)))
        {
            if (!all.TryGetValue(was.Id, out var want))
            {
                // Taking a panel away takes what is on it; one line for the panel says it.
                if (tree.Parent(was.Id) is { } p && !all.ContainsKey(p)) continue;
                var oldPanel = seen.GetValueOrDefault(was.Id);
                var there = oldPanel ?? before.Elements
                    .Where(c => !all.ContainsKey(c.Id) && tree.Around(c.Id).Contains(was.Id))
                    .Select(c => seen.GetValueOrDefault(c.Id)).FirstOrDefault(c => c is not null);
                if (Key(was) is null) unnamed++;
                else if (there is null && !IsInView(was.Bounds)) outOfView++;
                else Say(there is null, Words.Get("CheckStillThere", Name(oldPanel ?? was)), Words.Get("CheckTakeAway"), there?.Bounds ?? was.Bounds, FlawSeverity.Major);
                continue;
            }
            if (tree.IsCarried(want, all)) continue;
            bool Keep(string field) => !IsOvertaken(was.Id + ":" + field);
            var retyped = Keep("text") && want.Text != was.Text;
            var isResized = Keep("size") && (want.Bounds.Width != was.Bounds.Width || want.Bounds.Height != was.Bounds.Height);
            var isMoved = Keep("move") && tree.IsMoved(want, all, wanted.Arranged);
            var isPainted = Keep("paint") && (was.FillHex != want.FillHex || was.TextHex != want.TextHex);
            var turned = Keep("turn") && want.Angle != 0;
            // Else Fuse changed it along with something else, as the words on a panel that was painted dark.
            var otherChange = isResized || isMoved || turned || isPainted && !IsPaintedAlong(was, want);
            var isAsked = retyped || otherChange;
            if (Key(was) is null)
            {
                if (isAsked) unnamed++;
                continue;
            }
            var it = reads.GetValueOrDefault(was.Id) ?? (retyped && Key(want) != Key(was) ? null : seen.GetValueOrDefault(was.Id));
            // A panel is known by its words; when those changed, by what still lies on it.
            if (it is null && was.Kind == MockupKind.Box)
                it = now.Elements.Where(e => e.Kind == MockupKind.Box && before.Elements.Any(c => tree.Parent(c.Id) == was.Id && seen.TryGetValue(c.Id, out var child) && LiveTree.Holds(e.Bounds, child.Bounds))).MinBy(e => LivePage.Area(e.Bounds));
            var place = Placed(want.Bounds);
            var isOut = !IsInView(was.Bounds) && !IsInView(want.Bounds);
            if (retyped)
            {
                var old = seen.GetValueOrDefault(was.Id);
                // Removing words may remove plain text, but a button must still be there.
                var isDone = Key(want) is null && was.Control is null ? old is null : it is not null && Spaced(it.Text) == Spaced(want.Text);
                if (it is null && old is null && isOut) outOfView++;
                else Say(isDone, Words.Get("CheckText", Name(old ?? it ?? was)), Words.Get("CheckTextNow", AiBrief.Clean(want.Text, AiBrief.MostOwnChars)), old?.Bounds ?? it?.Bounds ?? place, FlawSeverity.Major);
                // With its old words it still tells whether the rest was done.
                it ??= old;
            }
            if (it is null)
            {
                if (retyped)
                {
                    if (otherChange && !isOut) unnamed++;
                    continue;
                }
                if (isOut) outOfView += isAsked ? 1 : 0;
                // Something that did something and is not there is said below.
                else if (was.Control is not null) asked++;
                else Say(false, Words.Get("CheckGone", Name(was)), Words.Get("CheckBring"), place, FlawSeverity.Minor);
                continue;
            }
            var near = Math.Max(12, before.Source.Width / 40);
            // There is some room in what counts as done, so what is asked for can be within it from the start: it also has to be nearer to
            // that than to what it was.
            if (turned)
            {
                // Windows only reports a bounding box. Compare all four combinations so
                // the evidence for a resize cannot also stand in for a turn (or vice versa).
                var original = (W: (double)was.Bounds.Width, H: (double)was.Bounds.Height);
                var sized = (W: (double)want.Bounds.Width, H: (double)want.Bounds.Height);
                var rotated = Around(was.Bounds, want.Angle);
                var both = Around(want.Bounds, want.Angle);
                double Off((double W, double H) box) => Math.Abs(it.Bounds.Width - box.W) + Math.Abs(it.Bounds.Height - box.H);
                bool Fits((double W, double H) box, int pixels, double fraction) =>
                    Math.Abs(it.Bounds.Width - box.W) <= Math.Max(pixels, box.W * fraction)
                    && Math.Abs(it.Bounds.Height - box.H) <= Math.Max(pixels, box.H * fraction);
                double Gap((double W, double H) box) => Math.Max(Math.Abs(both.W - box.W), Math.Abs(both.H - box.H));

                if (Gap(sized) < 6 || Gap(original) < 6) unnamed++;
                else
                {
                    var withoutTurn = Math.Min(Off(original), Off(sized));
                    var done = Fits(both, near, .12) && Off(both) < withoutTurn
                        || isResized && Fits(rotated, near, .12) && Off(rotated) < withoutTurn;
                    Say(done, Words.Get("CheckTurn", Name(it)), Words.Get("CheckTurnTo", want.Angle), it.Bounds, FlawSeverity.Major);
                }
                if (isResized)
                {
                    if (Gap(rotated) < .5 || Gap(original) < .5) unnamed++;
                    else
                    {
                        var withoutSize = Math.Min(Off(original), Off(rotated));
                        var done = Fits(sized, 8, .08) && Off(sized) < withoutSize || Fits(both, 8, .08) && Off(both) < withoutSize;
                        Say(done, Words.Get("CheckSize", Name(it)), Words.Get("CheckSizeTo", want.Bounds.Width, want.Bounds.Height), it.Bounds, FlawSeverity.Major);
                    }
                }
            }
            else if (isResized)
                Say(Close(it.Bounds.Width, want.Bounds.Width) && Close(it.Bounds.Height, want.Bounds.Height)
                    && Math.Abs(it.Bounds.Width - want.Bounds.Width) + Math.Abs(it.Bounds.Height - want.Bounds.Height) < Math.Abs(it.Bounds.Width - was.Bounds.Width) + Math.Abs(it.Bounds.Height - was.Bounds.Height),
                    Words.Get("CheckSize", Name(it)), Words.Get("CheckSizeTo", want.Bounds.Width, want.Bounds.Height), it.Bounds, FlawSeverity.Major);
            if (isMoved)
            {
                var stays = tree.IsAtItsPlace(want);
                var home = tree.Home(was.Id, all, wanted.Arranged);
                var (to, from) = (want.Bounds, stays ? want.Bounds with { X = home.X, Y = home.Y } : was.Bounds);
                // A turned thing is known by its middle.
                if (turned) (to, from) = (Around(to, it.Bounds), Around(from, it.Bounds));
                (int X, int Y)[] ways = [(place.X - want.Bounds.X, place.Y - want.Bounds.Y), (dx, dy), found.At(want.Bounds), found.At(was.Bounds)];
                var isThere = ways.Any(way => Along(to, way) is var p && Math.Abs(it.Bounds.X - p.X) <= near && Math.Abs(it.Bounds.Y - p.Y) <= near && Apart(it.Bounds, p) < Apart(it.Bounds, Along(from, way)));
                // What was to stay is no change until it went along.
                if ((to.X, to.Y) != (from.X, from.Y) && !(stays && isThere))
                    Say(isThere, Words.Get("CheckPlace", Name(it)), PlaceFix(it.Bounds, Along(to, ways[0])), it.Bounds, FlawSeverity.Major);
            }
            if (!Keep("paint")) continue;
            string[] wrong = [.. new[] { (was.FillHex, want.FillHex, it.FillHex), (was.TextHex, want.TextHex, it.TextHex) }
                .Where(c => c.Item1 != c.Item2 && c.Item2 is not null && !IsPainted(MockupArt.Parse(c.Item1), MockupArt.Parse(c.Item2)!.Value, MockupArt.Parse(c.Item3))).Select(c => c.Item2!)];
            if (IsPaintedAlong(was, want))
            {
                // Not a change the user made, but words nobody can read must still be said.
                if (it.TextHex is not null && wrong.Length > 0 && tree.Around(was.Id).Any(p => seen.TryGetValue(p, out var on) && on.FillHex is not null && on.FillHex != tree.Before(p)!.FillHex))
                    left.Add(new(Words.Get("CheckColour", Name(it)), Words.Get("CheckColourTo", string.Join(", ", wrong)), FlawSeverity.Major, LivePage.Meet(it.Bounds, new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40)));
            }
            else if (isPainted)
                Say(wrong.Length == 0, Words.Get("CheckColour", Name(it)), Words.Get("CheckColourTo", string.Join(", ", wrong)), it.Bounds, FlawSeverity.Major);
        }
        // Nothing that worked may be lost. What has scrolled out of the window cannot be told.
        foreach (var was in before.Elements)
            if (was.Control is not null && !IsOvertaken(was.Id) && all.TryGetValue(was.Id, out var kept) && (kept.Text == was.Text || Key(kept) is null) && Key(was) is not null && Found(was.Id) is null
                && (!IsOvertaken(was.Id + ":lost") || Changes(was, kept, wanted).Count != 0)
                && InView(was.Bounds) is { } spot)
                left.Insert(0, new(Words.Get("CheckLost", Name(was)), Words.Get("CheckLostFix", was.Control), FlawSeverity.Critical, spot));
        // The user's words cannot be measured, so they judge them.
        foreach (var note in wanted.Notes)
            left.Add(new(AiBrief.Clean(note.Text, 80), Words.Get("CheckNote"), FlawSeverity.Minor, note.Area is { } area ? LivePage.Meet(Moved(area, dx, dy), new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40) : new(0, 0, 40, 40)));
        return new(landed, asked, [.. left.Take(MostFlaws)]) { Unnamed = unnamed, OutOfView = outOfView };

        void Say(bool isThere, string title, string fix, PixelRect at, FlawSeverity severity, string[]? arrangement = null)
        {
            asked++;
            if (isThere) landed++;
            else left.Add(new(title, fix, severity, LivePage.Meet(at, new(0, 0, now.Source.Width, now.Source.Height)) ?? new(0, 0, 40, 40))
            {
                ArrangementIds = arrangement ?? [],
            });
        }
    }

    // An unnamed control can confirm a cleared label near its old or intended position, but cannot identify a page.
    private static string? CandidateKey(MockupElement e) => Key(e) ?? (e.Control is { } control ? control + " " : null);

    /// <summary>The same thing on two looks at a page: what it does, or that it is a panel or a picture, and what it says.</summary>
    private static string? Key(MockupElement e) => string.IsNullOrWhiteSpace(e.Text) ? null
        : (e.Control ?? (e.Kind is MockupKind.Box or MockupKind.Image ? e.Kind.ToString() : "words")) + " " + Spaced(e.Text.ToLowerInvariant());

    private static string Spaced(string? text) => string.Join(' ', (text ?? "").Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));

    private static string Name(MockupElement e) => AiBrief.Name(e);
    private static PixelRect Moved(PixelRect r, int dx, int dy) => r with { X = r.X + dx, Y = r.Y + dy };
    private static PixelRect Along(PixelRect r, (int X, int Y) by) => Moved(r, by.X, by.Y);
    private static int Apart(PixelRect a, PixelRect b) => Math.Abs(a.X - b.X) + Math.Abs(a.Y - b.Y);
    /// <summary>A box of that size with the same middle.</summary>
    private static PixelRect Around(PixelRect middle, PixelRect size) => size with { X = middle.X + (middle.Width - size.Width) / 2, Y = middle.Y + (middle.Height - size.Height) / 2 };
    private static bool IsPainted(Color? was, Color want, Color? now) => now is { } seen && Pixels.Distance(seen, want) is var off && off <= 24 && !(was is { } old && Pixels.Distance(seen, old) <= off);

    /// <summary>Compare alignment on both axes. Nearby controls can have overlapping hit boxes, but coincident boxes have no direction.</summary>
    internal static bool IsArranged(IReadOnlyList<PixelRect> boxes, bool column)
    {
        static double Shared(int a, int sizeA, int b, int sizeB) =>
            (Math.Min(a + sizeA, b + sizeB) - Math.Max(a, b)) / (double)Math.Min(sizeA, sizeB);
        for (var i = 1; i < boxes.Count; i++)
            for (var j = 0; j < i; j++)
            {
                var (a, b) = (boxes[i], boxes[j]);
                var x = Shared(a.X, a.Width, b.X, b.Width);
                var y = Shared(a.Y, a.Height, b.Y, b.Height);
                if (column ? x <= Math.Max(.3, y) : y <= Math.Max(.3, x)) return false;
            }
        return boxes.Count >= 2;
    }

    private static bool Close(int a, int b) => Math.Abs(a - b) <= Math.Max(8, b * .08);

    private static int Middle(IEnumerable<int> values)
    {
        int[] sorted = [.. values.Order()];
        return sorted.Length == 0 ? 0 : sorted[sorted.Length / 2];
    }

    private static (double W, double H) Around(PixelRect bounds, double angle)
    {
        double a = angle * Math.PI / 180, c = Math.Abs(Math.Cos(a)), s = Math.Abs(Math.Sin(a));
        return (bounds.Width * c + bounds.Height * s, bounds.Width * s + bounds.Height * c);
    }

    internal static string PlaceFix(PixelRect from, PixelRect to)
    {
        int x = to.X - from.X, y = to.Y - from.Y;
        var ways = new List<string>();
        if (x != 0) ways.Add(Words.Get(x > 0 ? "CheckRight" : "CheckLeft", Math.Abs(x)));
        if (y != 0) ways.Add(Words.Get(y > 0 ? "CheckDown" : "CheckUp", Math.Abs(y)));
        return Words.Get("CheckPlaceTo", string.Join(", ", ways));
    }
}

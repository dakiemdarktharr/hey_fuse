using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Overlay.Mockups;

/// <summary>What lies in what on the page as it was, and so what goes along when something is changed.</summary>
internal sealed class LiveTree
{
    private readonly Dictionary<string, MockupElement> _was;
    private readonly Dictionary<string, string> _parents = [];

    public LiveTree(Mockup original)
    {
        _was = original.Elements.ToDictionary(e => e.Id);
        foreach (var e in original.Elements)
            if (original.Elements.Where(p => p.Id != e.Id && Holds(p.Bounds, e.Bounds)).MinBy(p => LivePage.Area(p.Bounds)) is { } parent) _parents[e.Id] = parent.Id;
    }

    public static bool Holds(PixelRect outer, PixelRect inner) => LivePage.Area(outer) > LivePage.Area(inner)
        && inner.X >= outer.X - 1 && inner.Y >= outer.Y - 1 && inner.X + inner.Width <= outer.X + outer.Width + 1 && inner.Y + inner.Height <= outer.Y + outer.Height + 1;

    public IReadOnlyCollection<MockupElement> Was => _was.Values;
    public MockupElement? Before(string id) => _was.GetValueOrDefault(id);
    public string? Parent(string id) => _parents.GetValueOrDefault(id);
    public bool HasChildren(string id) => _parents.ContainsValue(id);

    /// <summary>Everything the element lay in, nearest first.</summary>
    public IEnumerable<string> Around(string id)
    {
        for (var p = Parent(id); p is not null; p = Parent(p)) yield return p;
    }

    /// <summary>How far what it lies in has moved, which takes it along.</summary>
    public (int X, int Y) Along(string id, IReadOnlyDictionary<string, MockupElement> all)
    {
        if (Parent(id) is not { } p || !all.TryGetValue(p, out var now)) return default;
        var was = _was[p].Bounds;
        // Pulled by its left or top edge it only grew: nothing on it went anywhere.
        return (now.Bounds.X + now.Bounds.Width == was.X + was.Width ? 0 : now.Bounds.X - was.X, now.Bounds.Y + now.Bounds.Height == was.Y + was.Height ? 0 : now.Bounds.Y - was.Y);
    }

    /// <summary>Something that lay right on it went the same way, or away with it.</summary>
    public bool TookAlong(string id, IReadOnlyDictionary<string, MockupElement> all) => _parents.Where(p => p.Value == id).Select(p => p.Key).Any(child =>
        !all.TryGetValue(child, out var there) ? !all.ContainsKey(id) : all.TryGetValue(id, out var now) && Way(there) == Way(now));

    private (int X, int Y) Way(MockupElement now) => (now.Bounds.X - _was[now.Id].Bounds.X, now.Bounds.Y - _was[now.Id].Bounds.Y);

    /// <summary>The user moved it itself: it neither went along with what it lies in nor stands where a row or column put it.</summary>
    public bool IsMoved(MockupElement now, IReadOnlyDictionary<string, MockupElement> all, IReadOnlyList<MockupArrangement> arranged)
    {
        // What it lies in was pulled to another size, which moves nothing on it.
        if (IsAtItsPlace(now) && !arranged.Any(a => a.Ids.Contains(now.Id)) && Parent(now.Id) is { } p && all.TryGetValue(p, out var panel)
            && (panel.Bounds.Width != _was[p].Bounds.Width || panel.Bounds.Height != _was[p].Bounds.Height)) return false;
        return new PixelPoint(now.Bounds.X, now.Bounds.Y) != Home(now.Id, all, arranged);
    }

    /// <summary>Where it would be had the user not moved it itself: where a row or column put it, and along with what it lies in.</summary>
    public PixelPoint Home(string id, IReadOnlyDictionary<string, MockupElement> all, IReadOnlyList<MockupArrangement> arranged)
    {
        var was = _was[id].Bounds;
        PixelPoint home = new(was.X, was.Y);
        foreach (var a in arranged)
            if (a.Ids.ToList().IndexOf(id) is var i and >= 0 && i < a.Put.Count) home = a.Put[i];
        var (dx, dy) = Along(id, all);
        return new(home.X + dx, home.Y + dy);
    }

    /// <summary>It lies where it did on the page. The user put it back there when what it lies in moved, or its row or column.</summary>
    public bool IsAtItsPlace(MockupElement now) => _was[now.Id].Bounds is var was && now.Bounds.X == was.X && now.Bounds.Y == was.Y;

    /// <summary>It looks and lies as it did, seen from what it lies in: nothing to say or to draw about it on its own.</summary>
    public bool IsCarried(MockupElement now, IReadOnlyDictionary<string, MockupElement> all)
    {
        if (!_was.TryGetValue(now.Id, out var was)) return false;
        if (now.Angle != 0 || now.Text != was.Text || now.FillHex != was.FillHex || now.TextHex != was.TextHex || now.Bounds.Width != was.Bounds.Width || now.Bounds.Height != was.Bounds.Height) return false;
        int dx = now.Bounds.X - was.Bounds.X, dy = now.Bounds.Y - was.Bounds.Y;
        if (Parent(now.Id) is not { } id) return dx == 0 && dy == 0;
        return all.TryGetValue(id, out var parent) && _was[id] is var before && parent.Bounds.X - before.Bounds.X == dx && parent.Bounds.Y - before.Bounds.Y == dy;
    }
}

/// <summary>
/// Draws a live page: the page's own picture, with what was changed lifted off it and the place behind it filled with the colour around it.
/// What lies in something that moved is part of that thing's picture.
/// </summary>
internal sealed class LiveSheet(BitmapSource source, Mockup original)
{
    private readonly Pixels _page = Pixels.From(source);
    private readonly Dictionary<string, (Color Ground, Color? Ink)> _looks = [];
    private readonly Dictionary<string, BitmapSource> _parts = [];
    private (string Key, BitmapSource Picture)? _ground;

    public LiveTree Tree { get; } = new(original);

    private (Color Ground, Color? Ink) Look(MockupElement was) => _looks.TryGetValue(was.Id, out var look) ? look : _looks[was.Id] = _page.Look(was.Bounds);

    /// <summary>The new ground of a part: its own, or that of the panel it lies on when the two had the same.</summary>
    private Color? NewGround(MockupElement now, IReadOnlyDictionary<string, MockupElement> all)
    {
        var was = Tree.Before(now.Id)!;
        if (now.FillHex != was.FillHex) return MockupArt.Parse(now.FillHex);
        if (now.Kind == MockupKind.Image) return null;
        foreach (var id in Tree.Around(now.Id))
        {
            if (!all.TryGetValue(id, out var panel) || Pixels.Distance(Look(Tree.Before(id)!).Ground, Look(was).Ground) > 6) return null;
            if (panel.FillHex != Tree.Before(id)!.FillHex) return MockupArt.Parse(panel.FillHex);
        }
        return null;
    }

    /// <summary>It has to be drawn on its own, because it does not simply go along with what it lies in.</summary>
    private bool IsLifted(MockupElement now, IReadOnlyDictionary<string, MockupElement> all)
    {
        if (!Tree.IsCarried(now, all)) return true;
        if (Tree.Parent(now.Id) is not { } id) return false;
        var (panel, was) = (all[id], Tree.Before(id)!);
        // A stretched panel does not stretch its words, and new paint goes around them.
        return panel.Bounds.Width != was.Bounds.Width || panel.Bounds.Height != was.Bounds.Height || NewGround(panel, all) is not null;
    }

    /// <param name="hidden">Drawn without its words, because they are being retyped over it.</param>
    public void Draw(DrawingContext dc, Mockup mockup, IEnumerable<MockupElement> inOrder, string? hidden = null)
    {
        var all = mockup.Elements.ToDictionary(e => e.Id);
        var gone = Tree.Was.Where(w => !all.TryGetValue(w.Id, out var now) || IsLifted(now, all)).ToDictionary(w => w.Id);
        // Inside something lifted there is nothing left to fill.
        MockupElement[] holes = [.. gone.Values.Where(w => !Tree.Around(w.Id).Any(gone.ContainsKey))];
        dc.DrawImage(Ground(holes), new Rect(0, 0, mockup.Source.Width, mockup.Source.Height));
        foreach (var e in inOrder)
        {
            if (Tree.Before(e.Id) is not { } was) continue;
            var lifted = gone.ContainsKey(e.Id);
            // Something half under what was lifted lost a piece to the filling, and gets it back.
            if (!lifted && !(holes.Any(h => LivePage.Meet(h.Bounds, was.Bounds) is not null && !LiveTree.Holds(was.Bounds, h.Bounds) && !LiveTree.Holds(h.Bounds, was.Bounds)) && !Tree.Around(e.Id).Any(gone.ContainsKey))) continue;
            DrawPart(dc, e, was, all, gone, e.Id == hidden);
        }
    }

    private BitmapSource Ground(MockupElement[] holes)
    {
        if (holes.Length == 0) return source;
        var key = string.Join(' ', holes.Select(h => h.Id));
        if (_ground is { } kept && kept.Key == key) return kept.Picture;
        var page = _page.Copy();
        foreach (var hole in holes.OrderByDescending(h => LivePage.Area(h.Bounds))) page.Fill(hole.Bounds);
        var picture = page.Freeze();
        _ground = (key, picture);
        return picture;
    }

    private void DrawPart(DrawingContext dc, MockupElement e, MockupElement was, IReadOnlyDictionary<string, MockupElement> all, Dictionary<string, MockupElement> gone, bool wordless)
    {
        var r = new Rect(e.Bounds.X, e.Bounds.Y, e.Bounds.Width, e.Bounds.Height);
        var retyped = wordless || e.Text != was.Text && e.Kind != MockupKind.Image;
        var ground = NewGround(e, all);
        // What lies on something turned is turned with it, also when it has to be drawn on its own.
        var turned = e.Angle != 0 ? e : Tree.Around(e.Id).Select(id => all.GetValueOrDefault(id)).FirstOrDefault(p => p is { Angle: not 0 } && LiveTree.Holds(p.Bounds, e.Bounds));
        dc.PushTransform(turned is null ? Transform.Identity : new RotateTransform(turned.Angle, turned.Bounds.X + turned.Bounds.Width / 2.0, turned.Bounds.Y + turned.Bounds.Height / 2.0));
        // What lay over its edge, as a badge does, is not part of it. When it goes away that is drawn again on its own, and so is left out.
        var isAway = gone.ContainsKey(e.Id) && (e.Bounds != was.Bounds || e.Angle != 0) && !Tree.Around(e.Id).Any(gone.ContainsKey);
        bool HangsOver(MockupElement g) => (isAway || gone.ContainsKey(g.Id)) && LivePage.Area(g.Bounds) < LivePage.Area(was.Bounds) && LivePage.Meet(g.Bounds, was.Bounds) is not null
            && !Tree.Around(g.Id).Contains(e.Id) && !LiveTree.Holds(was.Bounds, g.Bounds) && !Tree.Around(g.Id).Any(p => gone.ContainsKey(p) || LivePage.Meet(Tree.Before(p)!.Bounds, was.Bounds) is not null && !LiveTree.Holds(Tree.Before(p)!.Bounds, was.Bounds));
        dc.DrawImage(Part(e, was, [.. Tree.Was.Where(g => gone.ContainsKey(g.Id) && Tree.Around(g.Id).Contains(e.Id) || HangsOver(g))], ground, retyped), r);
        if (retyped && !wordless && e.Text is { Length: > 0 } text)
        {
            var ink = MockupArt.Parse(e.TextHex) ?? MockupArt.Readable(ground ?? Look(was).Ground);
            MockupArt.Write(dc, e, r, text, center: e.Kind == MockupKind.Button, e.FontSize, ink, middle: e.Kind is MockupKind.Button or MockupKind.Input);
        }
        dc.Pop();
    }

    private BitmapSource Part(MockupElement e, MockupElement was, MockupElement[] holes, Color? ground, bool wordless)
    {
        var key = $"{e.Id} {ground} {e.TextHex} {wordless} {string.Join(' ', holes.Select(h => h.Id))}";
        if (_parts.TryGetValue(key, out var kept)) return kept;
        // A few looks are enough to drag with; a long session must not keep them all.
        if (_parts.Count > 200) _parts.Clear();
        var part = _page.Cut(was.Bounds);
        foreach (var hole in holes.OrderByDescending(h => LivePage.Area(h.Bounds))) part.Fill(hole.Bounds with { X = hole.Bounds.X - was.Bounds.X, Y = hole.Bounds.Y - was.Bounds.Y });
        var look = Look(was);
        var isBox = e.Kind == MockupKind.Box;
        var ink = isBox ? null : look.Ink;
        var newInk = e.TextHex != was.TextHex ? MockupArt.Parse(e.TextHex) : ink;
        if (wordless && ink is not null) part.Tint(look.Ground, ink, ground ?? look.Ground, ground ?? look.Ground);
        else if (ground is not null || newInk != ink) part.Tint(look.Ground, ink, ground ?? look.Ground, newInk);
        return _parts[key] = part.Freeze();
    }
}

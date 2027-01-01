using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>Takes the page on screen apart at once, without any AI: what Windows says is on it, and the cards and panels its pixels show.</summary>
public static class LivePage
{
    private const int MostParts = 400;

    /// <param name="shot">The app's window.</param>
    /// <param name="app">Read at the same moment.</param>
    /// <returns>Null when Windows says nothing about what is in the window, so there is nothing to take hold of.</returns>
    public static Mockup? Build(Screenshot shot, ForegroundApp app, IReadOnlyList<UiElement> elements)
    {
        ArgumentNullException.ThrowIfNull(shot);
        ArgumentNullException.ThrowIfNull(app);
        ArgumentNullException.ThrowIfNull(elements);
        var window = Pixels.From(PanelFactory.ReadImage(shot.Png));
        var place = app.Page is { } web && Meet(ToImage(web.Bounds, shot), new(0, 0, window.Width, window.Height)) is { } found ? found : new PixelRect(0, 0, window.Width, window.Height);
        var pixels = window.Cut(place);
        var all = new PixelRect(0, 0, pixels.Width, pixels.Height);
        PixelRect? OnPage(PixelRect screen)
        {
            var image = ToImage(screen, shot);
            return Meet(image with { X = image.X - place.X, Y = image.Y - place.Y }, all);
        }

        var parts = new List<MockupElement>();
        foreach (var element in elements.Take(MostParts))
        {
            if (OnPage(element.Bounds) is not { Width: >= 6, Height: >= 6 } at || Area(at) >= Area(all) * MockupEditor.BackgroundShare) continue;
            var (kind, control) = What(element.Kind);
            Add(at, kind, element.Name, control);
        }
        if (app.Page is { } page)
        {
            foreach (var (role, bounds) in page.UnnamedControls.Take(MostParts))
                if (OnPage(bounds) is { Width: >= 6, Height: >= 6 } blank && Area(blank) < Area(all) * MockupEditor.BackgroundShare)
                {
                    var (kind, control) = What(role);
                    if (control is not null) Add(blank, kind, "", control);
                }
            foreach (var picture in page.Pictures.Take(MostParts))
                if (OnPage(picture) is { Width: >= 6, Height: >= 6 } at && Area(at) < Area(all) * MockupEditor.BackgroundShare) Add(at, MockupKind.Image, null, null);
        }
        if (parts.Count == 0) return null;
        foreach (var plate in Plates(pixels, [.. parts.Select(p => p.Bounds)])) Add(plate, MockupKind.Box, null, null);

        // Larger first, as they lie on each other; then as they are read. A box is known by what is in it.
        MockupElement[] ordered = [.. parts.OrderByDescending(p => Area(p.Bounds)).ThenBy(p => p.Bounds.Y).ThenBy(p => p.Bounds.X).Select((p, i) => p with { Id = $"part-{i + 1}" })];
        for (var i = 0; i < ordered.Length; i++)
            if (string.IsNullOrEmpty(ordered[i].Text) && ordered[i].Kind == MockupKind.Box)
                ordered[i] = ordered[i] with { Text = string.Join(", ", ordered.Where(o => o.Kind != MockupKind.Box && !string.IsNullOrEmpty(o.Text) && LiveTree.Holds(ordered[i].Bounds, o.Bounds)).OrderBy(o => o.Bounds.Y).ThenBy(o => o.Bounds.X).Take(2).Select(o => o.Text)) };

        double sx = (double)shot.ScreenBounds.Width / shot.Width, sy = (double)shot.ScreenBounds.Height / shot.Height;
        var screen = new PixelRect(shot.ScreenBounds.X + (int)Math.Round(place.X * sx), shot.ScreenBounds.Y + (int)Math.Round(place.Y * sy), (int)Math.Round(place.Width * sx), (int)Math.Round(place.Height * sy));
        return new(new(MockupArt.Encode(pixels.Freeze()), pixels.Width, pixels.Height, screen), Pixels.Hex(pixels.Look(all).Ground), ordered, []) { IsLive = true, WindowTitle = app.WindowTitle };

        void Add(PixelRect at, MockupKind kind, string? text, string? control)
        {
            // A link around a picture, or a list item that is only its text, is one thing; the one that does something is kept.
            if (parts.FindIndex(p => Alike(p.Bounds, at)) is var twin and >= 0)
            {
                if (parts[twin].Control is null && control is not null) parts[twin] = parts[twin] with { Control = control };
                return;
            }
            var (ground, ink) = kind == MockupKind.Image ? (default, null) : pixels.Look(at);
            // A link that stands on a ground of its own looks like a button.
            if (control == "link" && kind == MockupKind.Text && Around(pixels, at) is { } around && Pixels.Distance(around, ground) > 24) kind = MockupKind.Button;
            var (size, isBold) = kind is MockupKind.Text or MockupKind.Button or MockupKind.Input ? Letters(pixels, at, text ?? "", ground, ink) : default;
            if (kind == MockupKind.Text && size >= 28) kind = MockupKind.Title;
            parts.Add(new("", kind, at, text, kind is MockupKind.Image or MockupKind.Text or MockupKind.Title ? null : Pixels.Hex(ground), kind is MockupKind.Image or MockupKind.Box || ink is not { } i ? null : Pixels.Hex(i), size, Bold: isBold, UsesSourcePixels: true) { Control = control });
        }
    }

    private static (MockupKind Kind, string? Control) What(string kind) => kind switch
    {
        "Button" or "SplitButton" => (MockupKind.Button, "button"),
        "Link" => (MockupKind.Text, "link"),
        "Edit" or "ComboBox" or "Spinner" => (MockupKind.Input, "field"),
        "CheckBox" => (MockupKind.Input, "check box"),
        "RadioButton" => (MockupKind.Input, "option"),
        "Slider" => (MockupKind.Input, "slider"),
        "Tab" => (MockupKind.Button, "tab"),
        "MenuItem" => (MockupKind.Button, "menu item"),
        "Text" => (MockupKind.Text, null),
        "Image" => (MockupKind.Image, null),
        _ => (MockupKind.Box, null),
    };

    /// <summary>
    /// How large its letters are, and whether they are bold, from the letters themselves: the tallest line of ink, and which weight comes
    /// closest to its width. The page's own font is not known, so this is near, not exact.
    /// </summary>
    internal static (double Size, bool IsBold) Letters(Pixels pixels, PixelRect r, string text, Color ground, Color? ink)
    {
        if (text.Length == 0 || ink is not { } colour) return (0, false);
        var far = Pixels.Distance(colour, ground) / 2;
        int tallest = 0, lines = 0, run = 0, left = int.MaxValue, right = 0;
        for (var y = r.Y; y <= r.Y + r.Height; y++)
        {
            var has = false;
            for (var x = r.X; y < r.Y + r.Height && x < r.X + r.Width; x++)
                if (Pixels.Distance(pixels.At(x, y), colour) < far)
                {
                    has = true;
                    (left, right) = (Math.Min(left, x), Math.Max(right, x + 1));
                }
            if (has) run++;
            else if (run > 0)
            {
                if (run >= 4) lines++;
                (tallest, run) = (Math.Max(tallest, run), 0);
            }
        }
        if (tallest < 4) return (0, false);
        var share = text.Any(c => "gjpqy".Contains(c)) ? .95 : text.Any(c => char.IsUpper(c) || char.IsDigit(c) || "bdfhklt".Contains(c)) ? .73 : .53;
        var size = Math.Round(tallest / share);
        if (lines != 1) return (size, false);
        double Wide(FontWeight weight) => new FormattedText(text, Words.Culture, FlowDirection.LeftToRight, new Typeface(Drawing.Ink.Body, FontStyles.Normal, weight, FontStretches.Normal), size, Brushes.Black, 1).Width;
        return (size, Math.Abs(Wide(FontWeights.Bold) - (right - left)) < Math.Abs(Wide(FontWeights.Normal) - (right - left)));
    }

    // ---- Cards and panels, which Windows does not list

    /// <summary>The areas of one colour, with an edge all around, that hold the parts found so far.</summary>
    internal static IReadOnlyList<PixelRect> Plates(Pixels pixels, IReadOnlyList<PixelRect> parts)
    {
        var known = new bool[pixels.Width * pixels.Height];
        void Know(PixelRect r)
        {
            for (var y = r.Y; y < r.Y + r.Height; y++) Array.Fill(known, true, y * pixels.Width + r.X, r.Width);
        }
        foreach (var part in parts) Know(part);
        var found = new List<PixelRect>();
        var from = parts;
        // Once for the cards, once more for the panels they lie on.
        for (var round = 0; round < 2; round++)
        {
            var next = new List<PixelRect>();
            foreach (var part in from)
            {
                if (Around(pixels, part) is not { } ground) continue;
                if (Grow(pixels, known, part, ground) is not { } plate) continue;
                if (Area(plate) < Area(part) * 1.1 || plate.Width < 24 || plate.Height < 16 || plate.Width >= pixels.Width * .95 || plate.Height >= pixels.Height * .95) continue;
                if (parts.Concat(found).Concat(next).Any(p => Alike(p, plate)) || !HasEdge(pixels, known, plate, ground)) continue;
                next.Add(plate);
            }
            foreach (var plate in next) Know(plate);
            found.AddRange(next);
            from = next;
        }
        return found;
    }

    /// <summary>The colour right around a part, if it is mostly one.</summary>
    private static Color? Around(Pixels pixels, PixelRect r)
    {
        var seen = new Dictionary<Color, int>();
        var total = 0;
        void See(int x, int y)
        {
            if (!pixels.Has(x, y)) return;
            total++;
            var c = pixels.At(x, y);
            seen[c] = seen.GetValueOrDefault(c) + 1;
        }
        for (var x = r.X; x < r.X + r.Width; x += 2) { See(x, r.Y - 3); See(x, r.Y + r.Height + 2); }
        for (var y = r.Y; y < r.Y + r.Height; y += 2) { See(r.X - 3, y); See(r.X + r.Width + 2, y); }
        if (total == 0) return null;
        var most = seen.MaxBy(s => s.Value).Key;
        return seen.Where(s => Pixels.Distance(s.Key, most) <= 3).Sum(s => s.Value) >= total * .7 ? most : null;
    }

    /// <summary>Outward from the part on each side for as long as the ground, or another known part, goes on.</summary>
    private static PixelRect? Grow(Pixels pixels, bool[] known, PixelRect part, Color ground)
    {
        int left = part.X, top = part.Y, right = part.X + part.Width - 1, bottom = part.Y + part.Height - 1;
        bool Goes(int x0, int y0, int x1, int y1)
        {
            int same = 0, all = 0;
            for (var y = y0; y <= y1; y += Math.Max(1, (y1 - y0) / 24))
                for (var x = x0; x <= x1; x += Math.Max(1, (x1 - x0) / 24), all++)
                    if (known[y * pixels.Width + x] || Pixels.Distance(pixels.At(x, y), ground) <= 3) same++;
            return same >= all * .9;
        }
        while (left > 0 && Goes(left - 1, part.Y, left - 1, bottom)) left--;
        while (right < pixels.Width - 1 && Goes(right + 1, part.Y, right + 1, bottom)) right++;
        while (top > 0 && Goes(part.X, top - 1, part.X + part.Width - 1, top - 1)) top--;
        while (bottom < pixels.Height - 1 && Goes(part.X, bottom + 1, part.X + part.Width - 1, bottom + 1)) bottom++;
        return new(left, top, right - left + 1, bottom - top + 1);
    }

    /// <summary>The ground runs along the inside of all four sides and stops at them; corners may be round.</summary>
    private static bool HasEdge(Pixels pixels, bool[] known, PixelRect r, Color ground)
    {
        int insetX = Math.Min(r.Width / 4, 28), insetY = Math.Min(r.Height / 4, 28);
        bool Side(IEnumerable<(int X, int Y, int OutX, int OutY)> line)
        {
            int inside = 0, stops = 0, all = 0;
            foreach (var (x, y, ox, oy) in line)
            {
                all++;
                if (known[y * pixels.Width + x] || Pixels.Distance(pixels.At(x, y), ground) <= 3) inside++;
                if (!pixels.Has(ox, oy) || Pixels.Distance(pixels.At(ox, oy), ground) > 3) stops++;
            }
            return all > 0 && inside >= all * .85 && stops >= all * .8;
        }
        var xs = Enumerable.Range(r.X + insetX, Math.Max(1, r.Width - 2 * insetX)).ToArray();
        var ys = Enumerable.Range(r.Y + insetY, Math.Max(1, r.Height - 2 * insetY)).ToArray();
        int right = r.X + r.Width - 1, bottom = r.Y + r.Height - 1;
        return Side(xs.Select(x => (x, r.Y, x, r.Y - 1))) && Side(xs.Select(x => (x, bottom, x, bottom + 1)))
            && Side(ys.Select(y => (r.X, y, r.X - 1, y))) && Side(ys.Select(y => (right, y, right + 1, y)));
    }

    // ---- Boxes

    internal static double Area(PixelRect r) => (double)r.Width * r.Height;

    internal static PixelRect? Meet(PixelRect a, PixelRect b)
    {
        int left = Math.Max(a.X, b.X), top = Math.Max(a.Y, b.Y), right = Math.Min(a.X + a.Width, b.X + b.Width), bottom = Math.Min(a.Y + a.Height, b.Y + b.Height);
        return right > left && bottom > top ? new(left, top, right - left, bottom - top) : null;
    }

    private static bool Alike(PixelRect a, PixelRect b) => Meet(a, b) is { } m && Area(m) >= .88 * (Area(a) + Area(b) - Area(m));

    private static PixelRect ToImage(PixelRect screen, Screenshot shot)
    {
        double sx = (double)shot.Width / shot.ScreenBounds.Width, sy = (double)shot.Height / shot.ScreenBounds.Height;
        int left = (int)Math.Round((screen.X - shot.ScreenBounds.X) * sx), top = (int)Math.Round((screen.Y - shot.ScreenBounds.Y) * sy);
        return new(left, top, (int)Math.Round((screen.X + screen.Width - shot.ScreenBounds.X) * sx) - left, (int)Math.Round((screen.Y + screen.Height - shot.ScreenBounds.Y) * sy) - top);
    }
}

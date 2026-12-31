using System.Globalization;
using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace Fuse.Design;

/// <summary>
/// Finds the signs of a machine-made page that can be seen in its shapes and words. A sign is a default nobody chose, not proof of
/// anything, so what the user asked for in so many words is left alone.
/// </summary>
public static partial class SlopCheck
{
    private sealed record Words(string Text, double X, double Y, double Size, string? Fill, string Font, bool HasAccent, int Order, int Group)
    {
        /// <summary>About as wide as the letters are; the design app has the real measure.</summary>
        public double Width => Text.Length * Size * .52;
        public int Count => Text.Split(' ', StringSplitOptions.RemoveEmptyEntries).Length;
    }

    private sealed record Shape(string Kind, double X, double Y, double Width, double Height, double Radius, string? Fill, string? Stroke, double Opacity, int Order)
    {
        public double Right => X + Width;
        public double Bottom => Y + Height;
        public bool Holds(double x, double y) => x >= X && x <= Right && y >= Y && y <= Bottom;
        public bool Holds(Shape o) => o.X >= X - 1 && o.Y >= Y - 1 && o.Right <= Right + 1 && o.Bottom <= Bottom + 1;
    }

    private const double HeadingSize = 28;

    /// <param name="asked">Everything the user said about the page: a look they named is theirs, not a sign.</param>
    /// <returns>One line per sign: what kind, then after a colon the words it is about, then what to do instead. Empty for a clean page.</returns>
    public static IReadOnlyList<string> Find(string svg, string asked = "")
    {
        // The space between two tspans is a space between two words.
        var root = XElement.Parse(svg, LoadOptions.PreserveWhitespace);
        var box = root.Attribute("viewBox")!.Value.Split(' ').Select(Number).ToArray();
        var (texts, shapes) = Flatten(root, box);
        if (texts.Count == 0) return [];
        asked = asked.ToLowerInvariant();
        bool Asked(params string[] words) => words.Any(w => asked.Contains(w, StringComparison.Ordinal));
        var signs = new List<string>();
        var headings = texts.Where(t => t.Size >= HeadingSize && t.Count > 1).ToList();
        var title = texts.Where(t => t.Count > 1).MaxBy(t => t.Size);

        // ---- Words that add nothing
        var badge = title is null ? null : shapes.FirstOrDefault(s => s.Kind == "rect" && s.Height is > 14 and <= 46 && s.Radius >= s.Height * .35 && s.Width < 420
            && title.Y - title.Size - s.Bottom is > -4 and < 110 && s.X < title.X + title.Width && texts.Any(t => t.Size <= 17 && s.Holds(t.X, t.Y)));
        if (badge is not null && !Asked("badge", "pill", "huy hiệu"))
            signs.Add($"A badge above the headline: {List(texts.Where(t => badge.Holds(t.X, t.Y)).Select(t => t.Text))}. Remove it and its text.");
        var labels = headings.Select(h => (Heading: h, Label: texts.FirstOrDefault(t => t.Size <= 18 && t.Size < h.Size * .6 && t.Count <= 6 && Math.Abs(t.X - h.X) < 24
            && h.Y - h.Size - t.Y is > -4 and < 64))).Where(p => p.Label is not null && !IsButton(p.Label!, shapes) && badge?.Holds(p.Label!.X, p.Label.Y) != true).DistinctBy(p => p.Label).ToList();
        if (labels.Count > 0 && !Asked("eyebrow", "kicker", "label above"))
            signs.Add($"Small labels above headings: {List(labels.Select(p => p.Label!.Text))}. Remove them; move the heading up or keep the space even.");
        if (texts.Count(t => Marker().IsMatch(t.Text)) >= 2 && !Asked("number", "step", "bước", "đánh số"))
            signs.Add("Numbered markers such as 01, 02. Remove them.");
        // One line under every heading is a habit; under a few it is content.
        var lines = headings.Where(h => !headings.Any(o => o != h && o.X == h.X && o.Y > h.Y && o.Y - h.Y < h.Size * 1.5)).ToList();
        var under = lines.Select(h => texts.FirstOrDefault(t => t.Size is >= 13 and <= 24 && t.Count >= 3 && Math.Abs(t.X - h.X) < 24 && t.Y - h.Y is > 0 and < 72
            && !texts.Any(n => n != t && Math.Abs(n.X - t.X) < 4 && n.Size == t.Size && n.Y - t.Y > t.Size * .9 && n.Y - t.Y < t.Size * 1.9))).OfType<Words>().ToList();
        if (lines.Count >= 3 && under.Count * 2 > lines.Count)
            signs.Add($"Most headings carry one more small line: {List(under.Select(t => t.Text))}. Keep only those that add a fact the section does not show; remove the others.");
        foreach (var twice in texts.Where(t => t.Count >= 6).GroupBy(t => t.Text.ToLowerInvariant()).Where(g => g.Count() > 1).Take(3))
            signs.Add($"Said {twice.Count()} times: \"{Short(twice.First().Text)}\". Say it once.");
        if (texts.Where(t => t.Text.Count(c => c is '·' or '•') >= 2).ToList() is { Count: > 0 } dots)
            signs.Add($"Facts strung together with dots: {List(dots.Select(t => t.Text))}. Keep the one that matters, or remove the line.");

        // ---- Copy
        if (texts.Where(t => Hollow().IsMatch(t.Text)).ToList() is { Count: > 0 } hollow)
            signs.Add($"Worn words: {List(hollow.Select(t => t.Text))}. Say plainly what the product does; a button names what happens.");
        if (texts.Where(t => Contrast().IsMatch(t.Text)).ToList() is { Count: > 0 } forced)
            signs.Add($"Forced contrast or slogans: {List(forced.Select(t => t.Text))}. Write one plain sentence.");
        if (texts.Sum(t => t.Text.Count(c => c == '—')) >= 2) signs.Add("Em dashes. Use a full stop or a comma.");
        if (texts.Where(t => Proof().IsMatch(t.Text) && !asked.Contains(t.Text.ToLowerInvariant(), StringComparison.Ordinal)).ToList() is { Count: > 0 } proof)
            signs.Add($"Proof nobody gave you: {List(proof.Select(t => t.Text))}. Remove it.");
        if (texts.Where(t => Emoji().IsMatch(t.Text)).ToList() is { Count: > 0 } emoji && !Asked("emoji"))
            signs.Add($"Emoji: {List(emoji.Select(t => t.Text))}. Remove them.");
        if (texts.Where(t => Arrow().IsMatch(t.Text)).ToList() is { Count: > 0 } arrows && !Asked("arrow", "mũi tên"))
            signs.Add($"Arrows after words: {List(arrows.Select(t => t.Text))}. Remove the arrows.");

        // ---- Type
        if (title is not null && Worn().Match(title.Font) is { Success: true } worn && !asked.Contains(worn.Value.ToLowerInvariant(), StringComparison.Ordinal))
            signs.Add($"The headline is set in {worn.Value}, the font everyone gets. Use another Google font that suits the subject, everywhere {worn.Value} stands.");
        if (headings.Where(h => h.HasAccent).ToList() is { Count: > 0 } accents && !Asked("italic", "nghiêng", "highlight"))
            signs.Add($"One word of a heading in another colour or in italics: {List(accents.Select(t => t.Text))}. Give the whole heading one style.");
        if (texts.Where(t => t.Size < 11).ToList() is { Count: > 0 } tiny)
            signs.Add($"Text under 11 px: {List(tiny.Select(t => t.Text))}. Make it at least 12, or remove it.");
        if (texts.Select(t => (Text: t, Ratio: ContrastOf(t, shapes, box))).Where(p => p.Ratio < (p.Text.Size >= 24 ? 3 : 4.5)).ToList() is { Count: > 0 } faint)
            signs.Add($"Too faint to read: {string.Join("; ", faint.Take(5).Select(p => $"\"{Short(p.Text.Text)}\" {p.Ratio.ToString("0.0", CultureInfo.InvariantCulture)}:1"))}. Reach 4.5:1, or 3:1 from 24 px.");

        // ---- Shapes
        var figures = texts.Where(t => t.Size >= 30 && Figure().IsMatch(t.Text)).GroupBy(t => Math.Round(t.Y / 6)).FirstOrDefault(g => g.Count() >= 3);
        if (figures is not null && !Asked("stat", "number", "số liệu", "pricing", "giá"))
            signs.Add($"A row of big figures: {List(figures.Select(t => t.Text))}. Remove it unless the user gave the numbers; then put each where it matters.");
        var cards = shapes.Where(s => s.Kind == "rect" && s.Width is >= 180 and <= 620 && s.Height is >= 130 and <= 640).ToList();
        if (!Asked("card", "thẻ", "grid", "pricing", "giá"))
            foreach (var row in cards.GroupBy(c => (Math.Round(c.Y), Math.Round(c.Width), Math.Round(c.Height))).Where(g => g.Count() >= 3))
                if (row.All(c => texts.Count(t => c.Holds(t.X, t.Y)) is >= 2 and <= 6))
                {
                    signs.Add($"{row.Count()} equal cards in a row at y {row.Key.Item1.ToString(CultureInfo.InvariantCulture)}. Lay this content out by what differs between its parts, without boxes.");
                    break;
                }
        if (shapes.Any(s => s.Kind == "rect" && IsVivid(s.Fill) && (s.Width <= 8 && s.Height >= 40 && cards.Any(c => c.Order != s.Order && c.Holds(s) && (Math.Abs(c.X - s.X) < 2 || Math.Abs(c.Right - s.Right) < 2))
            || s.Height <= 8 && s.Width >= 120 && cards.Any(c => c.Order != s.Order && c.Holds(s) && Math.Abs(c.Y - s.Y) < 2 && Math.Abs(c.Width - s.Width) < 40))))
            signs.Add("A coloured stripe along the edge of a card. Remove it.");
        if (!Asked("purple", "violet", "indigo", "lavender", "tím") && (shapes.Where(s => IsPurple(s.Fill) || IsPurple(s.Stroke)).Select(s => s.Fill ?? s.Stroke).Concat(texts.Where(t => IsPurple(t.Fill)).Select(t => t.Fill)).FirstOrDefault() is { } purple))
            signs.Add($"Purple or indigo ({purple}), the colour machines pick. Take one from the subject and use it wherever this one stands.");
        var ground = shapes.FirstOrDefault(s => s.Kind == "rect" && s.Width >= box[2] * .95 && s.Height >= box[3] * .5)?.Fill;
        if (title is not null && IsCream(ground) && Serif().IsMatch(title.Font) && !Asked("cream", "beige", "serif", "paper", "kem"))
            signs.Add($"Cream paper ({ground}) with a serif headline, the other default. Change the ground or the headline's font to something from the subject.");
        return signs;
    }

    // ---- Reading the page

    private static (List<Words>, List<Shape>) Flatten(XElement root, double[] box)
    {
        var texts = new List<Words>();
        var shapes = new List<Shape>();
        var order = 0;
        var group = 0;
        // Percents are parts of the page, as the drawing reads them.
        double Part(XAttribute a) => !a.Value.EndsWith('%') ? Number(a.Value)
            : Number(a.Value[..^1]) / 100 * (a.Name.LocalName switch { "x" or "width" or "cx" or "rx" or "r" => box[2], "y" or "height" or "cy" or "ry" => box[3], _ => 1 });
        void Walk(XElement at, (double Scale, double X, double Y) place, string? fill, string font, double size, int inside)
        {
            place = Move(place, at.Attribute("transform")?.Value);
            fill = at.Attribute("fill")?.Value ?? fill;
            font = at.Attribute("font-family")?.Value ?? font;
            size = at.Attribute("font-size") is { } s ? Number(s.Value) : size;
            double Of(string name) => at.Attribute(name) is { } a ? Part(a) : 0;
            Shape Box(string kind, double x, double y, double w, double h, double r = 0) =>
                new(kind, place.X + x * place.Scale, place.Y + y * place.Scale, w * place.Scale, h * place.Scale, r * place.Scale, fill == "none" ? null : fill ?? "#000000", at.Attribute("stroke")?.Value,
                    at.Attribute("opacity") is null && at.Attribute("fill-opacity") is null ? 1 : Math.Min(at.Attribute("opacity") is null ? 1 : Of("opacity"), at.Attribute("fill-opacity") is null ? 1 : Of("fill-opacity")), ++order);
            switch (at.Name.LocalName)
            {
                case "text":
                    var parts = at.Elements().Where(e => e.Name.LocalName == "tspan").ToList();
                    // A tspan with a place of its own is another line.
                    var lines = parts.Any(p => p.Attribute("x") is not null || p.Attribute("dy") is not null)
                        ? parts.Select(p => (p.Value, X: p.Attribute("x") is null ? Of("x") : Part(p.Attribute("x")!), Y: p.Attribute("y") is null ? Of("y") : Part(p.Attribute("y")!))).ToList()
                        : [(at.Value, Of("x"), Of("y"))];
                    var accent = parts.Any(p => p.Value.Trim().Length > 0 && p.Value.Trim() != at.Value.Trim() && (p.Attribute("fill") is { } f && f.Value != fill || p.Attribute("font-style")?.Value == "italic"));
                    foreach (var (said, x, y) in lines)
                        if (Spaces().Replace(said, " ").Trim() is { Length: > 0 } words)
                            texts.Add(new(words, place.X + x * place.Scale, place.Y + y * place.Scale, size * place.Scale, fill, font, accent, ++order, inside));
                    return;
                case "rect":
                    shapes.Add(Box("rect", Of("x"), Of("y"), Of("width"), Of("height"), Of("rx")));
                    return;
                case "circle":
                    shapes.Add(Box("round", Of("cx") - Of("r"), Of("cy") - Of("r"), Of("r") * 2, Of("r") * 2));
                    return;
                case "ellipse":
                    shapes.Add(Box("round", Of("cx") - Of("rx"), Of("cy") - Of("ry"), Of("rx") * 2, Of("ry") * 2));
                    return;
                case "path" or "polygon" when fill != "none":
                    // Its outline is not worked out: whatever comes after may stand on it.
                    shapes.Add(Box("free", 0, 0, 0, 0));
                    return;
            }
            var own = ++group;
            foreach (var child in at.Elements()) Walk(child, place, fill, font, size, own);
        }
        Walk(root, (1, 0, 0), null, "", 16, 0);
        return (texts, shapes);
    }

    private static (double Scale, double X, double Y) Move((double Scale, double X, double Y) at, string? transform)
    {
        if (transform is null) return at;
        foreach (Match m in Step().Matches(transform))
        {
            var n = m.Groups[2].Value.Split([' ', ','], StringSplitOptions.RemoveEmptyEntries).Select(Number).ToArray();
            if (n.Length == 0) continue;
            if (m.Groups[1].Value == "translate") at = (at.Scale, at.X + n[0] * at.Scale, at.Y + (n.Length > 1 ? n[1] : 0) * at.Scale);
            else if (m.Groups[1].Value == "scale") at = (at.Scale * n[0], at.X, at.Y);
        }
        return at;
    }

    private static bool IsButton(Words text, List<Shape> shapes) => shapes.Any(s => s.Kind == "rect" && s.Height is >= 28 and <= 80 && s.Width < 400 && s.Holds(text.X, text.Y) && s.Radius < s.Height * .35);

    /// <summary>Infinite where the ground under the words cannot be told.</summary>
    private static double ContrastOf(Words text, List<Shape> shapes, double[] box)
    {
        if (Rgb(text.Fill ?? "#000000") is not { } ink) return double.PositiveInfinity;
        double x = text.X + Math.Min(4, text.Width / 2), y = text.Y - text.Size * .3;
        var under = shapes.Where(s => s.Order < text.Order && s.Fill is not null && s.Kind != "free" && s.Holds(x, y)).MaxBy(s => s.Order);
        if (under is null || under.Kind != "rect" || under.Opacity < 1 || Rgb(under.Fill) is not { } ground) return double.PositiveInfinity;
        if (shapes.Any(s => s.Kind == "free" && s.Order > under.Order && s.Order < text.Order)) return double.PositiveInfinity;
        double a = Luminance(ink), b = Luminance(ground);
        return (Math.Max(a, b) + .05) / (Math.Min(a, b) + .05);
    }

    // ---- Colours

    private static (double R, double G, double B)? Rgb(string? colour)
    {
        if (colour is null || colour.Length is not (4 or 7) || colour[0] != '#') return colour switch { "white" => (1, 1, 1), "black" => (0, 0, 0), _ => null };
        var hex = colour.Length == 4 ? string.Concat(colour.Skip(1).Select(c => $"{c}{c}")) : colour[1..];
        var v = int.Parse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return ((v >> 16) / 255.0, (v >> 8 & 255) / 255.0, (v & 255) / 255.0);
    }

    private static double Luminance((double R, double G, double B) c)
    {
        static double Linear(double v) => v <= .04045 ? v / 12.92 : Math.Pow((v + .055) / 1.055, 2.4);
        return .2126 * Linear(c.R) + .7152 * Linear(c.G) + .0722 * Linear(c.B);
    }

    private static (double Hue, double Saturation, double Light)? Hsl(string? colour)
    {
        if (Rgb(colour) is not { } c) return null;
        double max = Math.Max(c.R, Math.Max(c.G, c.B)), min = Math.Min(c.R, Math.Min(c.G, c.B)), d = max - min, light = (max + min) / 2;
        if (d < .001) return (0, 0, light);
        var hue = max == c.R ? (c.G - c.B) / d + (c.G < c.B ? 6 : 0) : max == c.G ? (c.B - c.R) / d + 2 : (c.R - c.G) / d + 4;
        return (hue * 60, d / (1 - Math.Abs(2 * light - 1)), light);
    }

    private static bool IsPurple(string? colour) => Hsl(colour) is { Hue: >= 236 and <= 300, Saturation: > .35, Light: > .2 and < .9 };
    private static bool IsVivid(string? colour) => Hsl(colour) is { Saturation: > .35, Light: > .2 and < .8 };
    private static bool IsCream(string? colour) => Hsl(colour) is { Hue: >= 25 and <= 65, Saturation: > .1, Light: > .88 and < .99 };

    private static double Number(string s) => double.TryParse(s.Replace("px", ""), NumberStyles.Float, CultureInfo.InvariantCulture, out var v) ? v : 0;
    private static string Short(string s) => s.Length <= 48 ? s : s[..47] + "…";
    private static string List(IEnumerable<string> said) => string.Join("; ", said.Distinct().Take(6).Select(s => $"\"{Short(s)}\""));

    [GeneratedRegex(@"\A\W?0\d\b\W*\z|\A0\d\s*[./—–|-]\s*\S")] private static partial Regex Marker();
    [GeneratedRegex(@"\b(elevate|seamless(ly)?|unleash|supercharge|effortless(ly)?|empower|revolutioni[sz]e|game.chang\w+|next.level|world.class|cutting.edge|all.in.one|unlock|get started|learn more)\b", RegexOptions.IgnoreCase)] private static partial Regex Hollow();
    [GeneratedRegex(@"\bnot (just|only) \b.*\b(but|it's|it is)\b|\A(no|not|less|more|zero) [\w' -]{2,30}[.,] (no|not|just|more|only|zero|a)\b|\A([A-Z][\w']+( [\w']+){0,2}\. ){2}[A-Z][\w']+( [\w']+){0,2}\.\z", RegexOptions.IgnoreCase)] private static partial Regex Contrast();
    [GeneratedRegex(@"\b(trusted|loved|used) by\b|★|⭐|\b\d(\.\d)?/5\b|\b\d[\d,.]*\+? (happy )?(customers|users|teams|designers|companies)\b", RegexOptions.IgnoreCase)] private static partial Regex Proof();
    [GeneratedRegex(@"\p{Cs}|[\u2600-\u26FF\u2728\u2705\u274C]")] private static partial Regex Emoji();
    [GeneratedRegex(@"\w\s*[→↗➔➜›»]\s*\z")] private static partial Regex Arrow();
    [GeneratedRegex(@"\A\W{0,2}\d[\d.,]*\s?(%|x|k|m|b|s|ms|h|min)?\W{0,2}\z", RegexOptions.IgnoreCase)] private static partial Regex Figure();
    [GeneratedRegex(@"\A'?(Inter( Tight)?|Geist( Mono)?|Roboto|Poppins|Space Grotesk|Instrument Serif|Fraunces|Playfair Display)\b", RegexOptions.IgnoreCase)] private static partial Regex Worn();
    [GeneratedRegex(@"\b(serif(?<!sans-serif)|Garamond|Playfair|Fraunces|Lora|Merriweather|Caslon|Bodoni|Baskerville|Newsreader|Cormorant|Crimson|Georgia|Times)\b", RegexOptions.IgnoreCase)] private static partial Regex Serif();
    [GeneratedRegex(@"(translate|scale)\(([^)]*)\)")] private static partial Regex Step();
    [GeneratedRegex(@"\s+")] private static partial Regex Spaces();
}

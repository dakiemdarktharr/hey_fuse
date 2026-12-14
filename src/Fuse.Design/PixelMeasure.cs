using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Design;

internal readonly record struct Rgb(byte R, byte G, byte B)
{
    public string Hex => $"#{R:X2}{G:X2}{B:X2}";

    /// <summary>WCAG 2 relative luminance.</summary>
    public double Luminance => 0.2126 * Linear(R) + 0.7152 * Linear(G) + 0.0722 * Linear(B);

    public static double Contrast(Rgb a, Rgb b)
    {
        double x = a.Luminance, y = b.Luminance;
        return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05);
    }

    /// <summary>Largest difference of one channel.</summary>
    public int Distance(Rgb other) => Math.Max(Math.Abs(R - other.R), Math.Max(Math.Abs(G - other.G), Math.Abs(B - other.B)));

    private static double Linear(byte channel)
    {
        var c = channel / 255.0;
        return c <= 0.04045 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
    }
}

internal sealed record TextLine(PixelRect Bounds, Rgb Text, Rgb Background)
{
    public double Contrast => Rgb.Contrast(Text, Background);
}

/// <summary>Two stacked blocks whose left edges differ by only a few pixels.</summary>
internal sealed record NearMiss(PixelRect First, PixelRect Second)
{
    public int Offset => Math.Abs(Second.X - First.X);
}

/// <param name="Margins">Null when the image is one flat color.</param>
internal sealed record Measurement(
    int Width, int Height, IReadOnlyList<(Rgb Color, double Share)> Colors, IReadOnlyList<TextLine> Text,
    IReadOnlyList<NearMiss> Alignment, (int Left, int Top, int Right, int Bottom)? Margins, double TextShare, double EmptyShare);

/// <summary>
/// Estimates from pixels alone, without OCR. A text line is a short, wide patch with many sharp strokes
/// in two consistent colors; photographs and fine patterns can fool it, and the report says so.
/// </summary>
internal static class PixelMeasure
{
    private const int EdgeStep = 18, MaxLines = 80, MaxReported = 8, CellSize = 16;

    public static Measurement Analyze(byte[] png, CancellationToken ct = default)
    {
        var (pixels, width, height) = Decode(png);
        var colors = Dominant(pixels);
        ct.ThrowIfCancellationRequested();
        var edges = Edges(pixels, width, height);
        var lines = TextLines(pixels, edges, width, height, ct);
        var blocks = lines.Select(l => l.Bounds).Concat(Rectangles(edges, width, height, ct)).ToList();
        return new Measurement(width, height, colors, lines, Alignment(blocks, width), Margins(edges, width, height),
            lines.Sum(l => (double)l.Bounds.Area) / (width * (double)height), Empty(edges, width, height));
    }

    public static string Describe(Measurement m)
    {
        var text = new StringBuilder();
        var c = CultureInfo.InvariantCulture;
        static string Box(PixelRect r) => $"{r.X},{r.Y},{r.Width},{r.Height}";
        // Rounded down, so a line just under a limit is never shown as meeting it.
        static string Ratio(double r) => (Math.Floor(r * 10) / 10).ToString("0.0", CultureInfo.InvariantCulture) + ":1";

        text.Append($"Image {m.Width}x{m.Height}. Boxes are x,y,w,h in its pixels. Estimates from pixels, without OCR: text can be missed, and photo detail can look like text.");
        text.Append("\nDominant colors: " + string.Join(", ", m.Colors.Select(x => string.Create(c, $"{x.Color.Hex} {x.Share * 100:0}%"))) + ".");

        if (m.Text.Count == 0) text.Append("\nNo text-like lines found.");
        else
        {
            text.Append(string.Create(c, $"\nText-like lines: {m.Text.Count}, covering {m.TextShare * 100:0}% of the area, heights {m.Text.Min(l => l.Bounds.Height)} to {m.Text.Max(l => l.Bounds.Height)} px."));
            var low = m.Text.Where(l => l.Contrast < 4.5).OrderBy(l => l.Contrast).ToList();
            foreach (var line in low.Take(MaxReported))
                text.Append($"\nLow contrast at {Box(line.Bounds)}: {line.Text.Hex} on {line.Background.Hex} is {Ratio(line.Contrast)}{(line.Contrast < 3 ? ", too low at any size" : ", enough only for large text")}.");
            if (low.Count > MaxReported) text.Append($"\n{low.Count - MaxReported} more lines are below 4.5:1.");
            if (low.Count == 0) text.Append($"\nAll measured lines reach 4.5:1; the lowest is {Ratio(m.Text.Min(l => l.Contrast))}.");
        }

        foreach (var miss in m.Alignment.Take(MaxReported))
            text.Append($"\nLeft edges almost aligned, {miss.Offset} px apart: {Box(miss.First)} and {Box(miss.Second)}.");

        if (m.Margins is { } margin)
            text.Append($"\nSpace around the content: left {margin.Left}, top {margin.Top}, right {margin.Right}, bottom {margin.Bottom} px.");
        text.Append(string.Create(c, $"\nEmpty area: {m.EmptyShare * 100:0}%."));
        return text.ToString();
    }

    private static (Rgb[] Pixels, int Width, int Height) Decode(byte[] png)
    {
        using var stream = new MemoryStream(png);
        var frame = BitmapFrame.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
        var bgra = new FormatConvertedBitmap(frame, PixelFormats.Bgra32, null, 0);
        int width = bgra.PixelWidth, height = bgra.PixelHeight;
        var bytes = new byte[width * height * 4];
        bgra.CopyPixels(bytes, width * 4, 0);

        var pixels = new Rgb[width * height];
        for (var i = 0; i < pixels.Length; i++)
        {
            int a = bytes[i * 4 + 3], white = 255 - a;
            // Transparent parts are read as they would look on white.
            byte Flat(int offset) => (byte)((bytes[i * 4 + offset] * a + 255 * white) / 255);
            pixels[i] = new Rgb(Flat(2), Flat(1), Flat(0));
        }
        return (pixels, width, height);
    }

    private static List<(Rgb, double)> Dominant(Rgb[] pixels)
    {
        var bins = new Bins();
        foreach (var p in pixels) bins.Add(p);

        var merged = new List<(Rgb Color, int Count)>();
        foreach (var (color, count) in bins.Largest(64))
        {
            var near = merged.FindIndex(m => m.Color.Distance(color) <= 24);
            if (near < 0) merged.Add((color, count));
            else merged[near] = (merged[near].Color, merged[near].Count + count);
        }
        return merged.OrderByDescending(m => m.Count).Take(5)
            .Select(m => (m.Color, (double)m.Count / pixels.Length)).Where(m => m.Item2 >= 0.01).ToList();
    }

    private static bool[] Edges(Rgb[] pixels, int width, int height)
    {
        var edges = new bool[pixels.Length];
        for (var y = 0; y < height; y++)
            for (var x = 0; x < width; x++)
            {
                var i = y * width + x;
                edges[i] = x > 0 && pixels[i].Distance(pixels[i - 1]) > EdgeStep
                    || y > 0 && pixels[i].Distance(pixels[i - width]) > EdgeStep;
            }
        return edges;
    }

    private static List<TextLine> TextLines(Rgb[] pixels, bool[] edges, int width, int height, CancellationToken ct)
    {
        // Join the strokes of one line: letters and word gaps sideways, accents up and down.
        var joined = Spread(edges, width, height, 6, 1);
        var lines = new List<TextLine>();
        foreach (var component in Components(joined, width, height))
        {
            ct.ThrowIfCancellationRequested();
            // Cheap rejection first: trimming only ever makes a patch smaller.
            if (component.Bounds.Height < 7 || component.Bounds.Width < 14) continue;
            var box = Tight(edges, width, component.Bounds);
            if (box.Height < 7 || box.Height > Math.Max(40, height / 5) || box.Width < box.Height * 1.3 || box.Width < 14) continue;
            // The outline of a button would otherwise borrow the strokes of the label inside it.
            if (box.Height >= 24 && HasFourSides(edges, width, box)) continue;
            if (StrokesPerRow(edges, width, box) < 4) continue;
            if (TwoTones(pixels, width, box) is { } tones) lines.Add(new TextLine(box, tones.Text, tones.Background));
        }
        return JoinWords(lines).OrderByDescending(l => l.Bounds.Area).Take(MaxLines).OrderBy(l => l.Bounds.Y).ThenBy(l => l.Bounds.X).ToList();
    }

    /// <summary>Large lettering leaves word gaps too wide to join by pixels; puts such words back into one line.</summary>
    private static List<TextLine> JoinWords(List<TextLine> words)
    {
        var lines = new List<TextLine>();
        foreach (var word in words.OrderBy(w => w.Bounds.X))
        {
            var at = lines.FindIndex(l => SameLine(l, word));
            if (at < 0) lines.Add(word);
            else
            {
                var (a, b) = (lines[at].Bounds, word.Bounds);
                int x = Math.Min(a.X, b.X), y = Math.Min(a.Y, b.Y);
                var both = new PixelRect(x, y, Math.Max(a.X + a.Width, b.X + b.Width) - x, Math.Max(a.Y + a.Height, b.Y + b.Height) - y);
                lines[at] = lines[at] with { Bounds = both };
            }
        }
        return lines;
    }

    private static bool SameLine(TextLine left, TextLine right)
    {
        var (a, b) = (left.Bounds, right.Bounds);
        var smaller = Math.Min(a.Height, b.Height);
        var shared = Math.Min(a.Y + a.Height, b.Y + b.Height) - Math.Max(a.Y, b.Y);
        return shared >= smaller * 0.6 && b.X - (a.X + a.Width) <= smaller * 0.6
            && left.Text.Distance(right.Text) <= 40 && left.Background.Distance(right.Background) <= 24;
    }

    private static double StrokesPerRow(bool[] edges, int width, PixelRect box)
    {
        int runs = 0, rows = 0;
        for (var y = box.Y; y < box.Y + box.Height; y++)
        {
            var inRow = 0;
            var on = false;
            for (var x = box.X; x < box.X + box.Width; x++)
            {
                var edge = edges[y * width + x];
                if (edge && !on) inRow++;
                on = edge;
            }
            if (inRow == 0) continue;
            runs += inRow;
            rows++;
        }
        return rows == 0 ? 0 : (double)runs / rows;
    }

    /// <summary>The ink and background of a line, or null when the patch is not two consistent colors.</summary>
    private static (Rgb Text, Rgb Background)? TwoTones(Rgb[] pixels, int width, PixelRect box)
    {
        var all = new Bins();
        for (var y = box.Y; y < box.Y + box.Height; y++)
            for (var x = box.X; x < box.X + box.Width; x++) all.Add(pixels[y * width + x]);
        var (background, backgroundCount) = all.Largest(1).First();
        if (backgroundCount < box.Area * 0.3) return null;

        var farthest = 0;
        for (var y = box.Y; y < box.Y + box.Height; y++)
            for (var x = box.X; x < box.X + box.Width; x++) farthest = Math.Max(farthest, pixels[y * width + x].Distance(background));
        if (farthest <= EdgeStep) return null;

        // Softened edges sit between the two colors; the ink is what lies well away from the background.
        var ink = new Bins();
        var inked = 0;
        for (var y = box.Y; y < box.Y + box.Height; y++)
            for (var x = box.X; x < box.X + box.Width; x++)
            {
                var p = pixels[y * width + x];
                if (p.Distance(background) < farthest * 0.6) continue;
                ink.Add(p);
                inked++;
            }
        var (color, count) = ink.Largest(1).First();
        return count >= inked * 0.2 ? (color, background) : null;
    }

    /// <summary>Buttons, fields, cards and pictures: anything with four straight sides, filled or only outlined.</summary>
    private static List<PixelRect> Rectangles(bool[] edges, int width, int height, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        return Components(edges, width, height)
            .Select(c => c.Bounds)
            .Where(b => b.Width >= 24 && b.Height >= 24 && b.Area < width * (long)height / 2 && HasFourSides(edges, width, b))
            .Take(MaxLines).ToList();
    }

    private static bool HasFourSides(bool[] edges, int width, PixelRect b)
    {
        int across = 0, down = 0;
        for (var x = b.X; x < b.X + b.Width; x++)
        {
            if (edges[b.Y * width + x]) across++;
            if (edges[(b.Y + b.Height - 1) * width + x]) across++;
        }
        for (var y = b.Y; y < b.Y + b.Height; y++)
        {
            if (edges[y * width + b.X]) down++;
            if (edges[y * width + b.X + b.Width - 1]) down++;
        }
        // Rounded corners leave a little of each side empty.
        return across >= b.Width * 1.7 && down >= b.Height * 1.7;
    }

    private static List<NearMiss> Alignment(List<PixelRect> blocks, int width)
    {
        var tolerance = Math.Max(14, width / 80);
        var misses = new List<NearMiss>();
        var ordered = blocks.OrderBy(b => b.Y).ThenBy(b => b.X).ToList();
        for (var j = 1; j < ordered.Count; j++)
        {
            var b = ordered[j];
            // Only the closest block above in the same column can tell whether this one was meant to line up.
            for (var i = j - 1; i >= 0; i--)
            {
                var a = ordered[i];
                if (a.Y + a.Height > b.Y || Math.Abs(b.X - a.X) > tolerance) continue;
                var centered = Math.Abs(b.Center.X - a.Center.X) <= 3;
                var rightAligned = Math.Abs(b.X + b.Width - a.X - a.Width) <= 3;
                // Glyph shapes alone move a text line's left edge by up to about 3 px.
                if (Math.Abs(b.X - a.X) > 3 && !centered && !rightAligned) misses.Add(new NearMiss(a, b));
                break;
            }
        }
        return misses;
    }

    private static (int, int, int, int)? Margins(bool[] edges, int width, int height)
    {
        if (!edges.Contains(true)) return null;
        var box = Tight(edges, width, new PixelRect(0, 0, width, height));
        return (box.X, box.Y, width - box.X - box.Width, height - box.Y - box.Height);
    }

    private static double Empty(bool[] edges, int width, int height)
    {
        int empty = 0, cells = 0;
        for (var top = 0; top < height; top += CellSize)
            for (var left = 0; left < width; left += CellSize)
            {
                var busy = false;
                for (var y = top; y < Math.Min(top + CellSize, height) && !busy; y++)
                    for (var x = left; x < Math.Min(left + CellSize, width) && !busy; x++) busy = edges[y * width + x];
                cells++;
                if (!busy) empty++;
            }
        return (double)empty / cells;
    }

    private static bool[] Spread(bool[] mask, int width, int height, int sideways, int updown)
    {
        var across = new bool[mask.Length];
        for (var y = 0; y < height; y++)
            for (var x = 0; x < width; x++)
                if (mask[y * width + x])
                    for (var i = Math.Max(0, x - sideways); i <= Math.Min(width - 1, x + sideways); i++) across[y * width + i] = true;
        var both = new bool[mask.Length];
        for (var y = 0; y < height; y++)
            for (var x = 0; x < width; x++)
                if (across[y * width + x])
                    for (var i = Math.Max(0, y - updown); i <= Math.Min(height - 1, y + updown); i++) both[i * width + x] = true;
        return both;
    }

    private static IEnumerable<(PixelRect Bounds, int Pixels)> Components(bool[] mask, int width, int height)
    {
        var seen = new bool[mask.Length];
        var open = new Stack<int>();
        for (var start = 0; start < mask.Length; start++)
        {
            if (!mask[start] || seen[start]) continue;
            seen[start] = true;
            open.Push(start);
            int left = width, top = height, right = 0, bottom = 0, count = 0;
            while (open.TryPop(out var i))
            {
                int x = i % width, y = i / width;
                count++;
                left = Math.Min(left, x); right = Math.Max(right, x);
                top = Math.Min(top, y); bottom = Math.Max(bottom, y);
                void Visit(int next)
                {
                    if (!mask[next] || seen[next]) return;
                    seen[next] = true;
                    open.Push(next);
                }
                if (x > 0) Visit(i - 1);
                if (x < width - 1) Visit(i + 1);
                if (y > 0) Visit(i - width);
                if (y < height - 1) Visit(i + width);
            }
            yield return (new PixelRect(left, top, right - left + 1, bottom - top + 1), count);
        }
    }

    /// <summary>The smallest box around the set pixels inside <paramref name="within"/>; empty when there are none.</summary>
    private static PixelRect Tight(bool[] mask, int width, PixelRect within)
    {
        int left = int.MaxValue, top = int.MaxValue, right = -1, bottom = -1;
        for (var y = within.Y; y < within.Y + within.Height; y++)
            for (var x = within.X; x < within.X + within.Width; x++)
            {
                if (!mask[y * width + x]) continue;
                left = Math.Min(left, x); right = Math.Max(right, x);
                top = Math.Min(top, y); bottom = Math.Max(bottom, y);
            }
        return right < 0 ? default : new PixelRect(left, top, right - left + 1, bottom - top + 1);
    }

    /// <summary>Colors grouped by the top four bits of each channel; a group is reported as its average.</summary>
    private sealed class Bins
    {
        private readonly Dictionary<int, (long R, long G, long B, int Count)> _bins = [];

        public void Add(Rgb c)
        {
            var key = (c.R >> 4) << 8 | (c.G >> 4) << 4 | c.B >> 4;
            var bin = _bins.GetValueOrDefault(key);
            _bins[key] = (bin.R + c.R, bin.G + c.G, bin.B + c.B, bin.Count + 1);
        }

        public IEnumerable<(Rgb Color, int Count)> Largest(int count) => _bins.OrderByDescending(b => b.Value.Count).ThenBy(b => b.Key).Take(count)
            .Select(b => (new Rgb((byte)(b.Value.R / b.Value.Count), (byte)(b.Value.G / b.Value.Count), (byte)(b.Value.B / b.Value.Count)), b.Value.Count));
    }
}

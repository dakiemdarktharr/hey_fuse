using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Overlay.Board;

/// <summary>Covers the place an object was lifted from with the color around it: one flat color, or a plane for a gradient.</summary>
internal static class HoleFill
{
    private const int Ring = 3, Samples = 4000;

    private readonly record struct Sample(double X, double Y, double B, double G, double R)
    {
        public double this[int channel] => channel switch { 0 => B, 1 => G, _ => R };
    }

    /// <summary>The margin to include around the hole in the picture given to <see cref="Render"/>.</summary>
    public const int Margin = Ring + 1;

    /// <param name="around">The hole with <see cref="Margin"/> pixels on every side. Transparent pixels are outside the layer and are not looked at.</param>
    /// <returns>The filling, as large as the hole. Null when the hole takes up its whole layer, so there is nothing around it.</returns>
    public static BitmapSource? Render(BitmapSource around)
    {
        int w = around.PixelWidth, h = around.PixelHeight, holeWidth = w - Margin * 2, holeHeight = h - Margin * 2;
        var pixels = new byte[w * h * 4];
        new FormatConvertedBitmap(around, PixelFormats.Bgra32, null, 0).CopyPixels(pixels, w * 4, 0);
        var ring = new List<Sample>();
        for (var y = 0; y < h; y++)
            for (var x = 0; x < w; x++)
            {
                // The pixels that touch the hole are skipped: they often hold the soft edge of what was lifted.
                if (x == Ring && y >= Ring && y < h - Ring) x = w - Ring;
                var i = (y * w + x) * 4;
                if (pixels[i + 3] == 255) ring.Add(new(x, y, pixels[i], pixels[i + 1], pixels[i + 2]));
            }
        if (ring.Count == 0) return null;
        if (ring.Count > Samples) ring = [.. Enumerable.Range(0, Samples).Select(i => ring[(int)((long)i * ring.Count / Samples)])];

        var planes = Fit(ring, w / 2.0, h / 2.0);
        var fill = new byte[holeWidth * holeHeight * 4];
        for (var y = 0; y < holeHeight; y++)
            for (var x = 0; x < holeWidth; x++)
            {
                var i = (y * holeWidth + x) * 4;
                for (var c = 0; c < 3; c++)
                {
                    var (a, dx, dy, low, high) = planes[c];
                    fill[i + c] = (byte)Math.Round(Math.Clamp(a + dx * (x + Margin - w / 2.0) + dy * (y + Margin - h / 2.0), low, high));
                }
                fill[i + 3] = 255;
            }
        var image = BitmapSource.Create(holeWidth, holeHeight, 96, 96, PixelFormats.Bgra32, null, fill, holeWidth * 4);
        image.Freeze();
        return image;
    }

    private static (double A, double X, double Y, double Low, double High)[] Fit(List<Sample> ring, double cx, double cy)
    {
        // Mostly one color: exactly that color, whatever else touches the edge.
        double[] middle = [.. Enumerable.Range(0, 3).Select(c => Median(ring.Select(s => s[c])))];
        if (ring.Count(s => Enumerable.Range(0, 3).All(c => Math.Abs(s[c] - middle[c]) <= 3)) * 2 >= ring.Count)
            return [.. middle.Select(m => (m, 0.0, 0.0, m, m))];

        var kept = ring;
        var planes = new (double A, double X, double Y)[3];
        for (var round = 0; round < 8; round++)
        {
            for (var c = 0; c < 3; c++) planes[c] = Plane(kept, c, cx, cy);
            // Lines and neighbors that cross the edge are not background, so the worst fits are left out of the next round.
            double Miss(Sample s) => Enumerable.Range(0, 3).Max(c => Math.Abs(s[c] - planes[c].A - planes[c].X * (s.X - cx) - planes[c].Y * (s.Y - cy)));
            var limit = Math.Max(2.5, 1.6 * Median(ring.Select(Miss)));
            var next = ring.Where(s => Miss(s) <= limit).ToList();
            if (next.Count == kept.Count && round > 0) break;
            kept = next;
        }
        // Never a color that is not around the hole, even where the plane runs on past what could be seen.
        return [.. planes.Select((p, c) => (p.A, p.X, p.Y, kept.Min(s => s[c]), kept.Max(s => s[c])))];
    }

    /// <summary>Least squares for color = a + x * dx + y * dy.</summary>
    private static (double A, double X, double Y) Plane(List<Sample> samples, int channel, double cx, double cy)
    {
        double n = samples.Count, mx = samples.Average(s => s.X - cx), my = samples.Average(s => s.Y - cy), mc = samples.Average(s => s[channel]);
        double xx = 0, xy = 0, yy = 0, xc = 0, yc = 0;
        foreach (var s in samples)
        {
            double x = s.X - cx - mx, y = s.Y - cy - my, v = s[channel] - mc;
            (xx, xy, yy, xc, yc) = (xx + x * x, xy + x * y, yy + y * y, xc + x * v, yc + y * v);
        }
        var det = xx * yy - xy * xy;
        // All samples on one line, as beside a hole along the whole edge of a layer: use only the direction that can be seen.
        double dx = 0, dy = 0;
        if (det > 1e-6 * Math.Max(1, xx * yy)) (dx, dy) = ((xc * yy - yc * xy) / det, (yc * xx - xc * xy) / det);
        else if (xx >= yy && xx > n) dx = xc / xx;
        else if (yy > n) dy = yc / yy;
        return (mc - dx * mx - dy * my, dx, dy);
    }

    private static double Median(IEnumerable<double> values)
    {
        double[] sorted = [.. values.Order()];
        return sorted[sorted.Length / 2];
    }

    /// <summary>The picture sent for a generated filling: 3:2 or 2:3 as the generators draw, wide enough to show what surrounds the hole.</summary>
    public static PixelRect Frame(PixelRect hole, int width, int height)
    {
        double w = Math.Max(256, hole.Width * 1.6), h = Math.Max(256, hole.Height * 1.6);
        if (IsPortrait(hole)) (w, h) = (Math.Max(w, h * 2 / 3), Math.Max(h, w * 3 / 2));
        else (w, h) = (Math.Max(w, h * 3 / 2), Math.Max(h, w * 2 / 3));
        int fw = (int)Math.Ceiling(w), fh = (int)Math.Ceiling(h);
        // Kept on the picture when it fits there; past its edge there is nothing to learn from.
        int Along(int center, int size, int limit) => size >= limit ? (limit - size) / 2 : Math.Clamp(center - size / 2, 0, limit - size);
        return new(Along(hole.Center.X, fw, width), Along(hole.Center.Y, fh, height), fw, fh);
    }

    public static bool IsPortrait(PixelRect hole) => hole.Height > hole.Width;
}

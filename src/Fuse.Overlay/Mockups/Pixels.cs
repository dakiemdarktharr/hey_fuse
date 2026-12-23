using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Board;

namespace Fuse.Overlay.Mockups;

/// <summary>A picture's pixels to read and change, four bytes each: blue, green, red, alpha.</summary>
internal sealed class Pixels
{
    public Pixels(int width, int height) : this(new byte[width * height * 4], width, height) { }
    private Pixels(byte[] data, int width, int height) => (Data, Width, Height) = (data, width, height);

    public static Pixels From(BitmapSource picture)
    {
        var data = new byte[picture.PixelWidth * picture.PixelHeight * 4];
        new FormatConvertedBitmap(picture, PixelFormats.Bgra32, null, 0).CopyPixels(data, picture.PixelWidth * 4, 0);
        return new(data, picture.PixelWidth, picture.PixelHeight);
    }

    public byte[] Data { get; }
    public int Width { get; }
    public int Height { get; }

    public Pixels Copy() => new([.. Data], Width, Height);

    public BitmapSource Freeze()
    {
        var picture = BitmapSource.Create(Width, Height, 96, 96, PixelFormats.Bgra32, null, Data, Width * 4);
        picture.Freeze();
        return picture;
    }

    public Color At(int x, int y)
    {
        var i = (y * Width + x) * 4;
        return Color.FromRgb(Data[i + 2], Data[i + 1], Data[i]);
    }

    public bool Has(int x, int y) => x >= 0 && y >= 0 && x < Width && y < Height;

    /// <summary>The largest difference of one channel.</summary>
    public static int Distance(Color a, Color b) => Math.Max(Math.Abs(a.R - b.R), Math.Max(Math.Abs(a.G - b.G), Math.Abs(a.B - b.B)));
    public static string Hex(Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    /// <summary>A part of it; what lies outside the picture is transparent.</summary>
    public Pixels Cut(PixelRect r)
    {
        var cut = new Pixels(r.Width, r.Height);
        for (var y = Math.Max(0, -r.Y); y < r.Height && r.Y + y < Height; y++)
        {
            int from = Math.Max(0, -r.X), to = Math.Min(r.Width, Width - r.X);
            if (to > from) Array.Copy(Data, ((r.Y + y) * Width + r.X + from) * 4, cut.Data, (y * r.Width + from) * 4, (to - from) * 4);
        }
        return cut;
    }

    /// <summary>Covers a place with the colour around it. Left as it is when there is nothing around it.</summary>
    public void Fill(PixelRect hole)
    {
        if (hole.Width <= 0 || hole.Height <= 0) return;
        const int m = HoleFill.Margin;
        if (HoleFill.Render(Cut(new(hole.X - m, hole.Y - m, hole.Width + 2 * m, hole.Height + 2 * m)).Freeze()) is not { } filling) return;
        var fill = From(filling);
        for (var y = Math.Max(0, -hole.Y); y < hole.Height && hole.Y + y < Height; y++)
        {
            int from = Math.Max(0, -hole.X), to = Math.Min(hole.Width, Width - hole.X);
            if (to > from) Array.Copy(fill.Data, (y * hole.Width + from) * 4, Data, ((hole.Y + y) * Width + hole.X + from) * 4, (to - from) * 4);
        }
    }

    /// <summary>The colour most of a place has, and the one that stands out most on it: its words, if it has any.</summary>
    public (Color Ground, Color? Ink) Look(PixelRect r)
    {
        var counts = new Dictionary<int, int>();
        var total = 0;
        for (var y = Math.Max(0, r.Y); y < Math.Min(Height, r.Y + r.Height); y++)
            for (var x = Math.Max(0, r.X); x < Math.Min(Width, r.X + r.Width); x++, total++)
            {
                var i = (y * Width + x) * 4;
                var key = Data[i + 2] << 16 | Data[i + 1] << 8 | Data[i];
                counts[key] = counts.GetValueOrDefault(key) + 1;
            }
        if (total == 0) return (Colors.White, null);
        static Color Of(int key) => Color.FromRgb((byte)(key >> 16), (byte)(key >> 8), (byte)key);
        var ground = Of(counts.MaxBy(c => c.Value).Key);
        // The edges of letters are mixtures; the letters themselves are the far end that still has some pixels.
        var ink = counts.Where(c => Distance(Of(c.Key), ground) >= 40 && c.Value >= Math.Max(2, total / 2000)).OrderByDescending(c => Distance(Of(c.Key), ground) * Math.Pow(c.Value, .35)).Select(c => (Color?)Of(c.Key)).FirstOrDefault();
        return (ground, ink);
    }

    /// <summary>
    /// Gives a part new colours: what is ground becomes the new ground, what is ink the new ink, and what lies between stays between, so
    /// soft edges stay soft. Rounded corners, where another colour shows, are left alone.
    /// </summary>
    public void Tint(Color ground, Color? ink, Color newGround, Color? newInk)
    {
        var outside = Corners(ground);
        double br = ground.R, bg = ground.G, bb = ground.B;
        double ir = 0, ig = 0, ib = 0, length = 0;
        if (ink is { } n) (ir, ig, ib) = (n.R - br, n.G - bg, n.B - bb);
        length = ir * ir + ig * ig + ib * ib;
        var to = newInk ?? ink ?? newGround;
        for (int p = 0, i = 0; i < Data.Length; p++, i += 4)
        {
            if (outside[p] || Data[i + 3] == 0) continue;
            double r = Data[i + 2] - br, g = Data[i + 1] - bg, b = Data[i] - bb;
            if (length > 0)
            {
                var t = Math.Clamp((r * ir + g * ig + b * ib) / length, 0, 1);
                Put(i, newGround.R + t * (to.R - newGround.R) + r - t * ir, newGround.G + t * (to.G - newGround.G) + g - t * ig, newGround.B + t * (to.B - newGround.B) + b - t * ib);
            }
            else
            {
                var w = 1 - Math.Min(1, Math.Max(Math.Abs(r), Math.Max(Math.Abs(g), Math.Abs(b))) / 90);
                Put(i, Data[i + 2] + w * (newGround.R - br), Data[i + 1] + w * (newGround.G - bg), Data[i] + w * (newGround.B - bb));
            }
        }

        void Put(int i, double r, double g, double b) => (Data[i + 2], Data[i + 1], Data[i]) = (Byte(r), Byte(g), Byte(b));
        static byte Byte(double v) => (byte)Math.Clamp(Math.Round(v), 0, 255);
    }

    /// <summary>What can be reached from a corner without leaving the corner's own colour, when that is not the ground.</summary>
    private bool[] Corners(Color ground)
    {
        var outside = new bool[Width * Height];
        foreach (var (cx, cy) in new[] { (0, 0), (Width - 1, 0), (0, Height - 1), (Width - 1, Height - 1) })
        {
            var corner = At(cx, cy);
            if (Distance(corner, ground) <= 10) continue;
            // Never past a quarter of the part: a corner is small.
            int reachX = Math.Max(1, Width / 4), reachY = Math.Max(1, Height / 2);
            var next = new Stack<(int X, int Y)>([(cx, cy)]);
            while (next.TryPop(out var at))
            {
                if (!Has(at.X, at.Y) || outside[at.Y * Width + at.X] || Math.Abs(at.X - cx) > reachX || Math.Abs(at.Y - cy) > reachY || Distance(At(at.X, at.Y), corner) > 10) continue;
                outside[at.Y * Width + at.X] = true;
                next.Push((at.X + 1, at.Y));
                next.Push((at.X - 1, at.Y));
                next.Push((at.X, at.Y + 1));
                next.Push((at.X, at.Y - 1));
            }
        }
        return outside;
    }
}

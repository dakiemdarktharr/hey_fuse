using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>Draws a mockup in image pixels of its source picture, the same way on screen, in the copied picture and in what Fuse is sent.</summary>
/// <param name="live">Draws the page itself instead, for a mockup that is one.</param>
internal sealed class MockupArt(BitmapSource source, LiveSheet? live = null)
{
    public static readonly TimeSpan MotionLength = TimeSpan.FromMilliseconds(450), MotionStagger = TimeSpan.FromMilliseconds(70);
    private static readonly Color DefaultInk = Color.FromRgb(0x25, 0x24, 0x21);
    private readonly Dictionary<(PixelRect, PixelRect), ImageSource> _crops = [];

    public BitmapSource Source => source;

    /// <summary>Throws with the element and the value when a colour cannot be read, so a broken mockup is never drawn as a guess.</summary>
    public static void Check(Mockup mockup)
    {
        ArgumentNullException.ThrowIfNull(mockup);
        if (mockup.Source.Width <= 0 || mockup.Source.Height <= 0) throw new ArgumentException($"The mockup's source picture is {mockup.Source.Width} x {mockup.Source.Height}.", nameof(mockup));
        if (Parse(mockup.BackgroundHex) is null) throw new ArgumentException($"The mockup's background \"{mockup.BackgroundHex}\" is not a colour such as #F4F0E6.", nameof(mockup));
        foreach (var e in mockup.Elements)
        {
            foreach (var (name, hex) in new[] { ("fill", e.FillHex), ("text colour", e.TextHex) })
                if (hex is not null && Parse(hex) is null) throw new ArgumentException($"Element {e.Id} has the {name} \"{hex}\", which is not a colour such as #1F6FEB.", nameof(mockup));
            if (e.Bounds.Width <= 0 || e.Bounds.Height <= 0) throw new ArgumentException($"Element {e.Id} is {e.Bounds.Width} x {e.Bounds.Height} pixels.", nameof(mockup));
        }
        var twice = mockup.Elements.GroupBy(e => e.Id).FirstOrDefault(g => g.Count() > 1);
        if (twice is not null) throw new ArgumentException($"Two elements have the id {twice.Key}.", nameof(mockup));
    }

    public static Color? Parse(string? hex)
    {
        if (hex is null) return null;
        var digits = hex.Trim().TrimStart('#');
        if (digits.Length is not (6 or 8) || !uint.TryParse(digits, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var v)) return null;
        return digits.Length == 6
            ? System.Windows.Media.Color.FromRgb((byte)(v >> 16), (byte)(v >> 8), (byte)v)
            : System.Windows.Media.Color.FromArgb((byte)(v >> 24), (byte)(v >> 16), (byte)(v >> 8), (byte)v);
    }

    /// <param name="homes">Where the pixels of each picture element come from in the source.</param>
    /// <param name="playing">Time since a motion playback began, or null to draw everything at rest.</param>
    /// <param name="only">The one element playing its motion; the others stay still. Null plays the whole page, one after another.</param>
    /// <param name="hidden">An element drawn without its words, because they are being retyped over it.</param>
    public void Draw(DrawingContext dc, Mockup mockup, IEnumerable<MockupElement> inOrder, IReadOnlyDictionary<string, PixelRect> homes, TimeSpan? playing = null, string? only = null, string? hidden = null)
    {
        if (live is not null)
        {
            live.Draw(dc, mockup, inOrder, hidden);
            return;
        }
        dc.DrawRectangle(Brush(Parse(mockup.BackgroundHex)!.Value), null, new Rect(0, 0, mockup.Source.Width, mockup.Source.Height));
        var index = 0;
        foreach (var e in inOrder)
        {
            var at = playing is not { } t || only is not null && e.Id != only ? TimeSpan.MaxValue : only is null ? t - MotionStagger * index++ : t;
            var (opacity, transform) = Motion(e, at);
            if (opacity <= 0) continue;
            dc.PushOpacity(opacity);
            dc.PushTransform(transform);
            DrawElement(dc, e, homes, writeText: e.Id != hidden);
            dc.Pop();
            dc.Pop();
        }
    }

    /// <summary>How far into its entrance an element is at <paramref name="time"/> since it started.</summary>
    public static (double Opacity, Transform Transform) Motion(MockupElement e, TimeSpan time)
    {
        if (e.Motion == MockupMotion.None || time >= MotionLength) return (1, Transform.Identity);
        var p = Math.Clamp(time / MotionLength, 0, 1);
        var ease = 1 - Math.Pow(1 - p, 3);
        var b = e.Bounds;
        double cx = b.X + b.Width / 2.0, cy = b.Y + b.Height / 2.0;
        return e.Motion switch
        {
            MockupMotion.Fade => (ease, Transform.Identity),
            MockupMotion.SlideUp => (ease, new TranslateTransform(0, (1 - ease) * Math.Max(24, b.Height * .4))),
            MockupMotion.SlideLeft => (ease, new TranslateTransform((1 - ease) * Math.Max(32, b.Width * .3), 0)),
            MockupMotion.Scale => (ease, new ScaleTransform(.6 + .4 * ease, .6 + .4 * ease, cx, cy)),
            // Past full size and back, like something dropped onto the page.
            MockupMotion.Pop => (Math.Min(1, p * 3), new ScaleTransform(Pop(p), Pop(p), cx, cy)),
            _ => throw new ArgumentOutOfRangeException(nameof(e), e.Motion, "Unknown motion."),
        };

        static double Pop(double p) => p < .6 ? .3 + .85 * (p / .6) : 1.15 - .15 * ((p - .6) / .4);
    }

    private void DrawElement(DrawingContext dc, MockupElement e, IReadOnlyDictionary<string, PixelRect> homes, bool writeText)
    {
        var r = new Rect(e.Bounds.X, e.Bounds.Y, e.Bounds.Width, e.Bounds.Height);
        var fill = Parse(e.FillHex);
        var radius = Math.Min(e.CornerRadius, Math.Min(r.Width, r.Height) / 2);
        if (e.UsesSourcePixels && Crop(homes.TryGetValue(e.Id, out var home) ? home : e.Bounds) is { } pixels)
        {
            dc.PushClip(new RectangleGeometry(r, radius, radius));
            dc.DrawImage(pixels, r);
            dc.Pop();
            return;
        }
        switch (e.Kind)
        {
            case MockupKind.Line:
                var pen = new Pen(Brush(fill ?? Parse(e.TextHex) ?? DefaultInk), Math.Max(1, Math.Min(r.Width, r.Height)));
                if (r.Width >= r.Height) dc.DrawLine(pen, new(r.Left, r.Top + r.Height / 2), new(r.Right, r.Top + r.Height / 2));
                else dc.DrawLine(pen, new(r.Left + r.Width / 2, r.Top), new(r.Left + r.Width / 2, r.Bottom));
                return;
            case MockupKind.Image or MockupKind.Icon:
                // A picture Fuse describes instead of showing: a grey plate with a cross and what it is.
                dc.DrawRoundedRectangle(Brush(fill ?? System.Windows.Media.Color.FromRgb(0xD9, 0xD6, 0xCE)), null, r, radius, radius);
                var cross = new Pen(Brush(System.Windows.Media.Color.FromArgb(90, 0x25, 0x24, 0x21)), Math.Max(1, Math.Min(r.Width, r.Height) / 60));
                dc.DrawLine(cross, r.TopLeft, r.BottomRight);
                dc.DrawLine(cross, r.TopRight, r.BottomLeft);
                if (writeText && e.Text is { Length: > 0 } label) Write(dc, e, r, label, center: true, Math.Max(e.FontSize, 11), DefaultInk);
                return;
            case MockupKind.Input:
                dc.DrawRoundedRectangle(Brush(fill ?? Colors.White), new Pen(Brush(System.Windows.Media.Color.FromArgb(110, 0x25, 0x24, 0x21)), Math.Max(1, r.Height / 30)), r, radius, radius);
                if (writeText && e.Text is { Length: > 0 } hint) Write(dc, e, Rect.Inflate(r, -Math.Max(6, r.Height * .3), 0), hint, center: false, e.FontSize, Parse(e.TextHex) ?? System.Windows.Media.Color.FromRgb(0x77, 0x75, 0x6E), middle: true);
                return;
            case MockupKind.Box:
                if (fill is { } box) dc.DrawRoundedRectangle(Brush(box), null, r, radius, radius);
                break;
            case MockupKind.Button:
                dc.DrawRoundedRectangle(Brush(fill ?? DefaultInk), null, r, radius, radius);
                break;
            default:
                if (fill is { } back) dc.DrawRoundedRectangle(Brush(back), null, r, radius, radius);
                break;
        }
        if (!writeText || e.Text is not { Length: > 0 } text || e.Kind == MockupKind.Box && e.FontSize <= 0) return;
        var ink = Parse(e.TextHex) ?? Readable(e.Kind == MockupKind.Button ? fill ?? DefaultInk : fill);
        Write(dc, e, r, text, center: e.Kind == MockupKind.Button, e.FontSize, ink, middle: e.Kind == MockupKind.Button);
    }

    /// <summary>Dark words on light paper and light words on dark.</summary>
    internal static Color Readable(Color? under) => under is { } c && .2126 * c.R + .7152 * c.G + .0722 * c.B < 140 ? Colors.White : DefaultInk;

    /// <summary>The smallest a word is shrunk to so that it fits its box, as a share of the size asked for.</summary>
    internal const double SmallestShare = .55, SmallestSize = 8;

    /// <summary>
    /// The text in its box, never split inside a word: a word wider than the box makes the whole text smaller, down to
    /// <see cref="SmallestShare"/> of its size, and past that it runs over the box rather than breaking.
    /// </summary>
    public static FormattedText Text(MockupElement e, string text, double width, double size, Color ink)
    {
        var typeface = new Typeface(Ink.Body, FontStyles.Normal, e.Bold || !e.UsesSourcePixels && e.Kind is (MockupKind.Title or MockupKind.Button) ? FontWeights.Bold : FontWeights.Normal, FontStretches.Normal);
        var asked = size > 0 ? size : Math.Max(10, e.Bounds.Height * .5);
        var smallest = Math.Min(asked, Math.Max(SmallestSize, asked * SmallestShare));
        var words = text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
        double Widest(double at) => words.Length == 0 ? 0 : words.Max(w => new FormattedText(w, Words.Culture, FlowDirection.LeftToRight, typeface, at, Brushes.Black, 1).WidthIncludingTrailingWhitespace);
        var fits = asked;
        while (fits > smallest && Widest(fits) > width) fits = Math.Max(smallest, fits * .94);
        return new(text, Words.Culture, FlowDirection.LeftToRight, typeface, fits, Brush(ink), 1)
        {
            MaxTextWidth = Math.Max(1, Math.Max(width, Math.Ceiling(Widest(fits)))),
            Trimming = TextTrimming.None,
        };
    }

    internal static void Write(DrawingContext dc, MockupElement e, Rect r, string text, bool center, double size, Color ink, bool middle = false)
    {
        var formatted = Text(e, text, r.Width, size, ink);
        if (center) formatted.TextAlignment = TextAlignment.Center;
        var y = middle || center ? r.Top + (r.Height - formatted.Height) / 2 : r.Top;
        // A word still too wide runs over both sides of a centred box, and over the right of the rest.
        var over = formatted.MaxTextWidth - r.Width;
        var x = center ? r.Left - over / 2 : r.Left;
        // Words that do not fit a title or a paragraph show it, instead of being cut where nobody notices.
        if (middle) dc.PushClip(new RectangleGeometry(Rect.Inflate(new Rect(x, r.Top, r.Width + over, r.Height), 2, 2)));
        dc.DrawText(formatted, new Point(x, y));
        if (middle) dc.Pop();
    }

    private ImageSource? Crop(PixelRect home)
    {
        int left = Math.Clamp(home.X, 0, source.PixelWidth), top = Math.Clamp(home.Y, 0, source.PixelHeight);
        int right = Math.Clamp(home.X + home.Width, 0, source.PixelWidth), bottom = Math.Clamp(home.Y + home.Height, 0, source.PixelHeight);
        if (right <= left || bottom <= top) return null;
        var key = (home, new PixelRect(left, top, right - left, bottom - top));
        if (_crops.TryGetValue(key, out var crop)) return crop;
        var cut = new CroppedBitmap(source, new Int32Rect(left, top, right - left, bottom - top));
        cut.Freeze();
        return _crops[key] = cut;
    }

    private static SolidColorBrush Brush(Color color)
    {
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        return brush;
    }

    /// <summary>The mockup the size of its source picture, as the user sees it at rest.</summary>
    public BitmapSource Picture(Mockup mockup, IEnumerable<MockupElement> inOrder, IReadOnlyDictionary<string, PixelRect> homes)
    {
        var visual = new DrawingVisual();
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.HighQuality);
        using (var dc = visual.RenderOpen()) Draw(dc, mockup, inOrder, homes);
        var image = new RenderTargetBitmap(mockup.Source.Width, mockup.Source.Height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        image.Freeze();
        return image;
    }

    public static byte[] Encode(BitmapSource picture)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(picture));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return stream.ToArray();
    }
}

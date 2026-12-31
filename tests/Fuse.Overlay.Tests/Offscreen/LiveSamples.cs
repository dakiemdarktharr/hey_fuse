using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Overlay.Offscreen;

/// <summary>A small web page in a browser window at 100, 50 on the screen: the window's picture, and what Windows would say is on it.</summary>
internal static class LiveSamples
{
    public const int Bar = 60, Width = 1000, Height = 700;
    public static readonly Color Paper = Color.FromRgb(0xFA, 0xFA, 0xF7), Card = Color.FromRgb(0xE3, 0xEB, 0xDD), Green = Color.FromRgb(0x0B, 0x4A, 0x3A), Dark = Color.FromRgb(0x10, 0x18, 0x14);

    /// <param name="Kind">As Windows names it; "" for a panel it does not list, "Picture" for one the browser tells of but nobody named.</param>
    public sealed record Part(string Kind, string Name, Rect Place, Color? Fill = null, Color? Ink = null, double Size = 0);

    public static readonly Part[] Page =
    [
        new("Text", "Fix things together", new(60, 60, 460, 56), null, Dark, 44),
        .. new[] { ("Kettles", 60), ("Lamps", 360), ("Bikes", 660) }.SelectMany(c => new Part[]
        {
            new("", c.Item1, new(c.Item2, 180, 280, 220), Card),
            new("Image", c.Item1 + " photo", new(c.Item2 + 20, 200, 240, 90), Colors.OrangeRed),
            new("Text", c.Item1, new(c.Item2 + 20, 305, 120, 30), null, Dark, 22),
            new("Text", "Bring it on Saturday", new(c.Item2 + 20, 345, 200, 22), null, Dark, 16),
        }),
        new("Button", "Book a seat", new(60, 460, 180, 48), Green, Colors.White, 18),
        new("Link", "See the dates", new(280, 472, 120, 24), null, Green, 17),
    ];

    public static (Screenshot Shot, ForegroundApp App, IReadOnlyList<UiElement> Elements) Window(IEnumerable<Part>? parts = null, string title = "Repair café")
    {
        Part[] page = [.. parts ?? Page];
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(Brushes.Gray, null, new Rect(0, 0, Width, Bar));
            dc.DrawRectangle(new SolidColorBrush(Paper), null, new Rect(0, Bar, Width, Height));
            dc.PushTransform(new TranslateTransform(0, Bar));
            foreach (var p in page)
            {
                if (p.Fill is { } fill) dc.DrawRoundedRectangle(new SolidColorBrush(fill), null, p.Place, p.Kind is "Image" ? 0 : 10, p.Kind is "Image" ? 0 : 10);
                if (p.Ink is not { } ink) continue;
                var text = new FormattedText(p.Name, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface("Segoe UI"), p.Size, new SolidColorBrush(ink), 1);
                dc.DrawText(text, p.Fill is null ? p.Place.TopLeft : new(p.Place.X + (p.Place.Width - text.Width) / 2, p.Place.Y + (p.Place.Height - text.Height) / 2));
            }
        }
        var image = new RenderTargetBitmap(Width, Height + Bar, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var png = new MemoryStream();
        encoder.Save(png);
        PixelRect Screen(Rect r) => new(100 + (int)r.X, 50 + Bar + (int)r.Y, (int)r.Width, (int)r.Height);
        UiElement[] elements = [new(1, "Button", "Reload", new(110, 60, 30, 30)), .. page.Where(p => p.Kind is not ("" or "Picture")).Select((p, i) => new UiElement(i + 2, p.Kind, p.Name, Screen(p.Place)))];
        return (new(png.ToArray(), Width, Height + Bar, new(100, 50, Width, Height + Bar)), new(1, "chrome", title, DesignApp.Unknown, null) { Page = new(new(100, 50 + Bar, Width, Height), [.. page.Where(p => p.Kind == "Picture").Select(p => Screen(p.Place))]) }, elements);
    }
}

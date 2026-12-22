using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Xml.Linq;

namespace Fuse.Overlay.Drawing;

/// <summary>Draws a page that is an SVG, and gives Fuse's own artwork as plain SVG for a page.</summary>
public static partial class PagePicture
{
    private static readonly XNamespace Svg = "http://www.w3.org/2000/svg";

    /// <summary>A PNG one pixel per unit. Fonts this PC does not have are drawn with one it has.</summary>
    /// <exception cref="FormatException">The drawing cannot be read.</exception>
    public static byte[] Render(string svg)
    {
        var (drawing, box) = SvgDrawing.Parse(svg);
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.PushTransform(new TranslateTransform(-box.X, -box.Y));
            dc.DrawRectangle(Brushes.White, null, box);
            dc.PushClip(new RectangleGeometry(box));
            dc.DrawDrawing(drawing);
        }
        var bitmap = new RenderTargetBitmap((int)Math.Ceiling(box.Width), (int)Math.Ceiling(box.Height), 96, 96, PixelFormats.Pbgra32);
        bitmap.Render(visual);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var png = new MemoryStream();
        encoder.Save(png);
        return png.ToArray();
    }

    /// <summary>Tia at rest, in the approved colours, as shapes any design app opens.</summary>
    public static string Mascot { get; } = Plain("tia.idle.svg");

    /// <summary>Tia's head and the name, on one line. The letters are outlines, so no font is needed.</summary>
    public static string Logo { get; } = MakeLogo();

    internal static string Plain(string resource)
    {
        using var stream = typeof(PagePicture).Assembly.GetManifestResourceStream(resource) ?? throw new InvalidOperationException($"{resource} is missing from Fuse.Overlay.");
        var root = XElement.Load(stream);
        root.Elements().Where(e => e.Name.LocalName is "style" or "title").Remove();
        foreach (var e in root.DescendantsAndSelf())
        {
            // The dashes on her cord end square; that is the one thing said as a style.
            if (e.Attribute("style") is { } style) e.SetAttributeValue("stroke-linecap", style.Value.Split(':')[1]);
            foreach (var name in (string[])["style", "class", "role"]) e.SetAttributeValue(name, null);
            foreach (var name in (string[])["fill", "stroke"])
                if (e.Attribute(name) is { } ink) ink.Value = ink.Value switch { "#43160A" or "#B4552A" => "#000000", "#FF7417" => "#FF5C00", "#FFC93C" => Hex(Ink.FlameCoreColor), "#F3E9DC" => "#F4F0E6", var v => v };
        }
        return root.ToString(SaveOptions.DisableFormatting);
    }

    private static string MakeLogo()
    {
        var name = new FormattedText("Fuse", CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
            new Typeface(Ink.Display, FontStyles.Normal, FontWeights.Black, FontStretches.Normal), 62, Brushes.Black, 1).BuildGeometry(new(98, 8));
        var outline = PathGeometry.CreateFromGeometry(name).GetFlattenedPathGeometry(.05, ToleranceType.Absolute);
        var path = FillRule().Replace(outline.ToString(CultureInfo.InvariantCulture), "");
        // Whole hundredths are finer than any screen and keep the path short.
        path = LongNumber().Replace(path, m => double.Parse(m.Value, CultureInfo.InvariantCulture).ToString("0.##", CultureInfo.InvariantCulture)).Replace(',', ' ');
        return new XElement(Svg + "svg", new XAttribute("viewBox", string.Create(CultureInfo.InvariantCulture, $"0 0 {Math.Ceiling(name.Bounds.Right) + 2} 96")),
            XElement.Parse(Mascot).Nodes(), new XElement(Svg + "path", new XAttribute("d", path), new XAttribute("fill", "#000000"))).ToString(SaveOptions.DisableFormatting);
    }

    private static string Hex(Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    [GeneratedRegex(@"^F[01]\s*")] private static partial Regex FillRule();
    [GeneratedRegex(@"-?\d+\.\d+(E-?\d+)?")] private static partial Regex LongNumber();
}

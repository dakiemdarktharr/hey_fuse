using System.Globalization;
using System.Xml.Linq;

namespace Fuse.Design;

/// <summary>A whole page drawn as SVG, on its way from Claude to a design app.</summary>
public static class PageSvg
{
    public const string Logo = "fuse-logo", Mascot = "fuse-mascot";
    private static readonly XNamespace Svg = "http://www.w3.org/2000/svg";

    /// <exception cref="FormatException">It cannot be used.</exception>
    public static string Clean(string svg, Action<string> report) => SvgSanitizer.Clean(svg, report, SvgSanitizer.Page);

    /// <summary>Puts Fuse's own artwork where the page left room for it, as large as fits and centered. The page keeps its other elements.</summary>
    /// <param name="mascot">The mascot, already plain shapes.</param>
    /// <param name="logo">The logo, already plain shapes.</param>
    /// <returns>The page, and how many places were filled.</returns>
    public static (string Svg, int Filled) Fill(string page, string mascot, string logo)
    {
        // The space between two tspans is a space between two words.
        var root = XElement.Parse(page, LoadOptions.PreserveWhitespace);
        var places = root.Descendants().Where(e => e.Attribute("id") is not null).ToList();
        var filled = 0;
        foreach (var place in places)
        {
            var id = place.Attribute("id")!.Value;
            place.SetAttributeValue("id", null);
            double Of(string name)
            {
                var length = place.Attribute(name)?.Value;
                if (length?.EndsWith("px", StringComparison.Ordinal) == true) length = length[..^2];
                return double.TryParse(length, NumberStyles.Float, CultureInfo.InvariantCulture, out var v) ? v : 0;
            }
            double x = Of("x"), y = Of("y"), width = Of("width"), height = Of("height");
            if (place.Name.LocalName != "rect" || width <= 0 || height <= 0) continue;
            var art = XElement.Parse(id == Logo ? logo : mascot);
            var box = art.Attribute("viewBox")!.Value.Split(' ').Select(n => double.Parse(n, CultureInfo.InvariantCulture)).ToArray();
            var scale = Math.Min(width / box[2], height / box[3]);
            // The logo keeps to the left edge its column has.
            var left = id == Logo ? x : x + (width - box[2] * scale) / 2;
            var top = y + (height - box[3] * scale) / 2;
            var group = new XElement(Svg + "g",
                new XAttribute("transform", string.Create(CultureInfo.InvariantCulture, $"translate({left - box[0] * scale:0.###} {top - box[1] * scale:0.###}) scale({scale:0.####})")), art.Nodes());
            if (place.Attribute("transform") is { } transform)
                group = new XElement(Svg + "g", transform, group);
            place.ReplaceWith(group);
            filled++;
        }
        return (root.ToString(SaveOptions.DisableFormatting), filled);
    }
}

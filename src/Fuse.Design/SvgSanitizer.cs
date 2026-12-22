using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Fuse.Design;

/// <summary>
/// Rebuilds a model's SVG from an allow list. Only basic shapes, text and plain presentation attributes survive,
/// so scripts, event handlers, styles and references to anything outside the drawing cannot.
/// </summary>
internal static partial class SvgSanitizer
{
    private const int MaxDepth = 8;
    /// <summary>For a thumbnail, and for a whole page.</summary>
    public static readonly Limits Preview = new(20_000, 80), Page = new(200_000, 390);

    /// <summary>Places a page leaves for Fuse's own artwork.</summary>
    private static readonly HashSet<string> Places = [PageSvg.Logo, PageSvg.Mascot];

    internal sealed record Limits(int Chars, int Elements);
    private static readonly XNamespace Svg = "http://www.w3.org/2000/svg";

    private static readonly HashSet<string> Shapes = ["rect", "circle", "ellipse", "line", "path", "polygon", "polyline", "text"];
    private static readonly HashSet<string> Numeric =
        ["x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "dx", "dy", "width", "height", "font-size",
         "stroke-width", "opacity", "fill-opacity", "stroke-opacity", "letter-spacing"];

    public static string Clean(string svg, Action<string> report, Limits? limits = null)
    {
        var most = limits ?? Preview;
        if (string.IsNullOrWhiteSpace(svg)) throw new FormatException("The preview is empty.");
        if (svg.Length > most.Chars) throw new FormatException("The preview is too large.");
        var source = Load(svg, most.Chars);
        if (source.Name.LocalName != "svg" || (source.Name.Namespace != XNamespace.None && source.Name.Namespace != Svg))
            throw new FormatException("The preview is not an SVG.");

        var root = new XElement(Svg + "svg", new XAttribute("viewBox", ViewBox(source)));
        var count = 0;
        var removed = new SortedSet<string>(StringComparer.Ordinal);
        Copy(source, root, ref count, most.Elements, removed);
        if (removed.Count > 0) report($"Removed from a preview: {string.Join(", ", removed)}.");
        if (!root.Descendants().Any(e => Shapes.Contains(e.Name.LocalName))) throw new FormatException("The preview draws nothing.");
        return root.ToString(SaveOptions.DisableFormatting);
    }

    private static XElement Load(string svg, int maxChars)
    {
        // A bare "&" in a label is the model's most common XML mistake.
        var text = BareAmpersand().Replace(svg.Trim(), "&amp;");
        var settings = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, MaxCharactersInDocument = maxChars * 6 };
        try
        {
            // Depth is checked before building the tree, so deep nesting cannot exhaust the stack.
            using (var probe = XmlReader.Create(new StringReader(text), settings))
                while (probe.Read())
                    if (probe.Depth > MaxDepth) throw new FormatException("The preview is nested too deeply.");
            using var reader = XmlReader.Create(new StringReader(text), settings);
            return XElement.Load(reader);
        }
        catch (XmlException e)
        {
            throw new FormatException($"The preview is not valid XML: {e.Message}", e);
        }
    }

    private static string ViewBox(XElement svg)
    {
        var box = svg.Attribute("viewBox")?.Value;
        var parts = box is null
            ? ["0", "0", svg.Attribute("width")?.Value ?? "", svg.Attribute("height")?.Value ?? ""]
            : box.Split([' ', ',', '\t', '\r', '\n'], StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length != 4) throw new FormatException("The preview has no usable viewBox.");
        var n = new double[4];
        for (var i = 0; i < 4; i++)
            if (!double.TryParse(parts[i], NumberStyles.Float, CultureInfo.InvariantCulture, out n[i]) || !double.IsFinite(n[i]) || Math.Abs(n[i]) > 10_000)
                throw new FormatException("The preview has no usable viewBox.");
        if (n[2] <= 0 || n[3] <= 0) throw new FormatException("The preview has an empty viewBox.");
        return string.Join(' ', n.Select(v => v.ToString(CultureInfo.InvariantCulture)));
    }

    private static void Copy(XElement from, XElement to, ref int count, int maxElements, SortedSet<string> removed)
    {
        var inText = to.Name.LocalName is "text" or "tspan";
        foreach (var node in from.Nodes())
        {
            if (node is XText text)
            {
                if (inText) to.Add(new XText(text.Value));
                continue;
            }
            if (node is not XElement child) continue;
            var name = child.Name.LocalName;
            var allowed = (child.Name.Namespace == XNamespace.None || child.Name.Namespace == Svg)
                && (inText ? name == "tspan" : name == "g" || Shapes.Contains(name));
            if (!allowed)
            {
                removed.Add($"<{name}>");
                continue;
            }
            if (++count > maxElements) throw new FormatException("The preview has too many elements.");
            var copy = new XElement(Svg + name);
            Attributes(child, copy, removed);
            to.Add(copy);
            Copy(child, copy, ref count, maxElements, removed);
        }
    }

    private static void Attributes(XElement from, XElement to, SortedSet<string> removed)
    {
        foreach (var attribute in from.Attributes())
        {
            if (attribute.IsNamespaceDeclaration) continue;
            var name = attribute.Name.LocalName;
            if (attribute.Name.Namespace != XNamespace.None) removed.Add(name);
            else if (name == "style")
            {
                foreach (var declaration in attribute.Value.Split(';', StringSplitOptions.RemoveEmptyEntries))
                {
                    var colon = declaration.IndexOf(':');
                    if (colon > 0) Set(to, declaration[..colon].Trim(), declaration[(colon + 1)..].Trim(), removed);
                }
            }
            else Set(to, name, attribute.Value.Trim(), removed);
        }
    }

    private static void Set(XElement element, string name, string value, SortedSet<string> removed)
    {
        if (Allowed(name, value)) element.SetAttributeValue(name, value);
        else removed.Add(name);
    }

    private static bool Allowed(string name, string value) => value.Length <= 4_000 && name switch
    {
        _ when Numeric.Contains(name) => Number().IsMatch(value),
        "id" => Places.Contains(value),
        "fill" or "stroke" => Color().IsMatch(value),
        "d" => PathData().IsMatch(value),
        "points" or "stroke-dasharray" => NumberList().IsMatch(value) || value == "none",
        "transform" => Transform().IsMatch(value),
        "font-family" => FontFamily().IsMatch(value),
        "font-weight" or "font-style" or "text-anchor" or "dominant-baseline" or "stroke-linecap" or "stroke-linejoin" => Keyword().IsMatch(value),
        _ => false,
    };

    [GeneratedRegex(@"&(?!(amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);)")]
    private static partial Regex BareAmpersand();

    [GeneratedRegex(@"\A-?(\d{1,5}(\.\d{0,6})?|\.\d{1,6})(px|%|em)?\z", RegexOptions.NonBacktracking)]
    private static partial Regex Number();

    [GeneratedRegex(@"\A(#[0-9a-fA-F]{3,8}|[a-zA-Z]{3,20}|rgba?\([\d\s.,%]{5,30}\))\z", RegexOptions.NonBacktracking)]
    private static partial Regex Color();

    [GeneratedRegex(@"\A[MmZzLlHhVvCcSsQqTtAaEe\d\s,.+-]+\z", RegexOptions.NonBacktracking)]
    private static partial Regex PathData();

    [GeneratedRegex(@"\A[\d\s,.+-]+\z", RegexOptions.NonBacktracking)]
    private static partial Regex NumberList();

    [GeneratedRegex(@"\A(\s*(translate|scale|rotate|skewX|skewY|matrix)\([\d\s,.+-]+\)\s*,?)+\z", RegexOptions.NonBacktracking)]
    private static partial Regex Transform();

    [GeneratedRegex(@"\A[\p{L}\d ,'-]{1,100}\z", RegexOptions.NonBacktracking)]
    private static partial Regex FontFamily();

    [GeneratedRegex(@"\A[a-zA-Z\d-]{1,20}\z", RegexOptions.NonBacktracking)]
    private static partial Regex Keyword();
}

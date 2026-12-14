using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Fuse.Design;

/// <summary>
/// Builds a preview from the short line-per-shape notation the design guide asks for, which a model writes much faster
/// than SVG. Only parsed numbers, checked colors and escaped text reach the drawing; no part of a line is copied as markup.
/// </summary>
internal static partial class SketchNotation
{
    private const int MaxLines = 80;
    private const double Limit = 10_000;

    /// <returns>SVG that still has to pass <see cref="SvgSanitizer.Clean"/>.</returns>
    public static string ToSvg(JsonElement idea, Action<string> report)
    {
        if (!idea.TryGetProperty("size", out var size) || size.ValueKind != JsonValueKind.Array || size.GetArrayLength() != 2
            || Side(size[0]) is not { } width || Side(size[1]) is not { } height)
            throw new FormatException("The preview has no usable size.");
        if (!idea.TryGetProperty("sketch", out var lines) || lines.ValueKind != JsonValueKind.Array)
            throw new FormatException("The preview has no sketch.");
        if (lines.GetArrayLength() > MaxLines) throw new FormatException("The preview has too many elements.");

        var svg = new XElement("svg", new XAttribute("viewBox", $"0 0 {Write(width)} {Write(height)}"));
        foreach (var line in lines.EnumerateArray())
        {
            var text = line.ValueKind == JsonValueKind.String ? line.GetString()!.Trim() : null;
            if (text is not null && Shape(text) is { } shape) svg.Add(shape);
            else report($"Dropped an unreadable sketch line: {Short(text ?? line.GetRawText())}");
        }
        if (!svg.HasElements) throw new FormatException("The preview draws nothing.");
        return svg.ToString(SaveOptions.DisableFormatting);
    }

    private static double? Side(JsonElement value) =>
        value.ValueKind == JsonValueKind.Number && value.TryGetDouble(out var n) && n > 0 && n <= Limit ? n : null;

    private static string Short(string line) => line.Length <= 80 ? line : line[..80] + "…";

    private static string Write(double n) => n.ToString(CultureInfo.InvariantCulture);

    /// <summary>Null when any part of the line cannot be read.</summary>
    private static XElement? Shape(string line)
    {
        var rest = line;
        var kind = Take(ref rest);
        // A path has no number group: its color comes first.
        double[] n = [];
        var style = "";
        if (kind != "P")
        {
            var parts = Take(ref rest).Split(',');
            if (kind == "T")
            {
                if (parts.Length != 4) return null;
                style = parts[3];
                parts = parts[..3];
            }
            n = new double[parts.Length];
            for (var i = 0; i < parts.Length; i++)
            {
                if (Number(parts[i]) is not { } value) return null;
                n[i] = value;
            }
        }
        if (Color(Take(ref rest)) is not { } fill) return null;
        var outline = TakeOutline(ref rest);

        var shape = (kind, n.Length) switch
        {
            ("R", 4) when n[2] > 0 && n[3] > 0 => Element("rect", ("x", n[0]), ("y", n[1]), ("width", n[2]), ("height", n[3])),
            ("C", 3) when n[2] > 0 => Element("circle", ("cx", n[0]), ("cy", n[1]), ("r", n[2])),
            ("E", 4) when n[2] > 0 && n[3] > 0 => Element("ellipse", ("cx", n[0]), ("cy", n[1]), ("rx", n[2]), ("ry", n[3])),
            ("L", 4) => Element("line", ("x1", n[0]), ("y1", n[1]), ("x2", n[2]), ("y2", n[3])),
            ("T", 3) when n[2] > 0 => Text(n, style, ref rest),
            ("P", 0) => Path(ref rest),
            _ => null,
        };
        if (shape is null) return null;

        // Corners and an outline may follow in either order.
        while (rest.Length > 0)
        {
            var token = Take(ref rest);
            if (kind == "R" && token.StartsWith('r') && Number(token[1..]) is >= 0 and var radius) shape.SetAttributeValue("rx", Write(radius));
            else if (token.StartsWith('s') && Color(token[1..]) is { } color) outline = color;
            else return null;
        }

        if (kind == "L") shape.SetAttributeValue("stroke", outline ?? fill);
        else
        {
            shape.SetAttributeValue("fill", fill);
            if (outline is not null) shape.SetAttributeValue("stroke", outline);
        }
        return shape;
    }

    private static string Take(ref string rest)
    {
        var space = rest.IndexOf(' ');
        var token = space < 0 ? rest : rest[..space];
        rest = space < 0 ? "" : rest[(space + 1)..].TrimStart();
        return token;
    }

    /// <summary>An outline written straight after the fill, before any text or path data.</summary>
    private static string? TakeOutline(ref string rest)
    {
        var after = rest;
        var token = Take(ref after);
        if (!token.StartsWith('s') || Color(token[1..]) is not { } color) return null;
        rest = after;
        return color;
    }

    private static double? Number(string text) =>
        double.TryParse(text, NumberStyles.AllowLeadingSign | NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out var n)
        && Math.Abs(n) <= Limit ? n : null;

    private static string? Color(string text)
    {
        if (text == "none") return text;
        return HexColor().IsMatch(text) ? text.ToUpperInvariant() : null;
    }

    private static XElement Element(string name, params (string Name, double Value)[] attributes) =>
        new(name, attributes.Select(a => new XAttribute(a.Name, Write(a.Value))));

    private static XElement? Text(double[] n, string style, ref string rest)
    {
        var content = rest;
        rest = "";
        if (style is not ("n" or "b" or "nm" or "bm" or "ne" or "be") || content.Length == 0) return null;
        try
        {
            XmlConvert.VerifyXmlChars(content);
        }
        catch (XmlException)
        {
            return null;
        }
        var text = Element("text", ("x", n[0]), ("y", n[1]), ("font-size", n[2]));
        if (style[0] == 'b') text.SetAttributeValue("font-weight", "bold");
        if (style.Length == 2) text.SetAttributeValue("text-anchor", style[1] == 'm' ? "middle" : "end");
        text.Value = content;
        return text;
    }

    /// <summary>Path data is read command by command and written again, so a renderer never meets a broken one.</summary>
    private static XElement? Path(ref string rest)
    {
        var data = rest;
        rest = "";
        // Outlines may also trail the data.
        var space = data.LastIndexOf(' ');
        if (space >= 0 && data[(space + 1)..] is var last && last.StartsWith('s') && Color(last[1..]) is not null)
        {
            rest = last;
            data = data[..space];
        }
        if (!PathData().IsMatch(data)) return null;

        var written = new List<string>();
        foreach (Match command in PathCommand().Matches(data))
        {
            var letter = command.Groups[1].Value;
            var numbers = new List<double>();
            foreach (Match match in PathNumber().Matches(command.Groups[2].Value))
            {
                if (Number(match.Value) is not { } value) return null;
                numbers.Add(value);
            }
            var takes = char.ToUpperInvariant(letter[0]) switch { 'M' or 'L' or 'T' => 2, 'H' or 'V' => 1, 'C' => 6, 'S' or 'Q' => 4, 'A' => 7, _ => 0 };
            if (takes == 0 ? numbers.Count != 0 : numbers.Count == 0 || numbers.Count % takes != 0) return null;
            // The two switches of an arc can only be 0 or 1.
            if (takes == 7 && numbers.Where((_, i) => i % 7 is 3 or 4).Any(v => v is not (0 or 1))) return null;
            written.Add(letter + string.Join(' ', numbers.Select(Write)));
        }
        if (written.Count < 2 || written[0][0] is not ('M' or 'm')) return null;
        return new XElement("path", new XAttribute("d", string.Join(' ', written)));
    }

    [GeneratedRegex(@"\A#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})\z")]
    private static partial Regex HexColor();

    [GeneratedRegex(@"\A\s*([MmZzLlHhVvCcSsQqTtAa][\d\s,.+-]*)+\z", RegexOptions.NonBacktracking)]
    private static partial Regex PathData();

    [GeneratedRegex(@"([MmZzLlHhVvCcSsQqTtAa])([^MmZzLlHhVvCcSsQqTtAa]*)")]
    private static partial Regex PathCommand();

    [GeneratedRegex(@"[^\s,]+?(?=[\s,]|(?<=\d)[+-]|\z)")]
    private static partial Regex PathNumber();
}

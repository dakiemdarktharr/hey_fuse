using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Media;
using System.Xml;
using System.Xml.Linq;

namespace Fuse.Overlay.Drawing;

/// <summary>
/// Turns the small SVG subset Fuse uses into WPF shapes: g, rect, circle, ellipse, line, path, polygon, polyline, text and tspan,
/// with plain presentation attributes and transform. Nothing is loaded, run or looked up outside the text itself.
/// Throws <see cref="FormatException"/> when the drawing cannot be read.
/// </summary>
internal sealed partial class SvgDrawing
{
    private const int MaxElements = 400, MaxDepth = 24;
    private readonly Rect _viewBox;
    private readonly Func<Color, Brush>? _ink;
    private int _elements;

    private sealed record Style
    {
        public Color? Fill = Colors.Black, Stroke;
        public double FillOpacity = 1, StrokeOpacity = 1, StrokeWidth = 1, FontSize = 16, LetterSpacing;
        public PenLineCap Cap = PenLineCap.Flat;
        public PenLineJoin Join = PenLineJoin.Miter;
        public double[]? Dash;
        public FontFamily Family = Ink.Body;
        public FontWeight Weight = FontWeights.Normal;
        public FontStyle Slant = FontStyles.Normal;
        /// <summary>The font asked for is not on this PC.</summary>
        public bool IsStandIn;
        public string Anchor = "start", Baseline = "auto";
    }

    private SvgDrawing(Rect viewBox, Func<Color, Brush>? ink) => (_viewBox, _ink) = (viewBox, ink);

    /// <param name="ink">Replaces colors, so Tia follows the app palette.</param>
    /// <returns>One child per drawn element, in drawing order.</returns>
    public static (DrawingGroup Drawing, Rect ViewBox) Parse(string svg, Func<Color, Brush>? ink = null)
    {
        XElement root;
        try
        {
            var settings = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, MaxCharactersInDocument = 200_000 };
            // Depth is checked before building the tree, so deep nesting cannot exhaust the stack.
            using (var probe = XmlReader.Create(new StringReader(svg), settings))
                while (probe.Read())
                    if (probe.Depth > MaxDepth) throw new FormatException("The drawing is nested too deeply.");
            using var reader = XmlReader.Create(new StringReader(svg), settings);
            root = XElement.Load(reader);
        }
        catch (XmlException e)
        {
            throw new FormatException("The drawing is not valid XML.", e);
        }
        if (root.Name.LocalName != "svg") throw new FormatException("The drawing is not an SVG.");
        var box = Numbers(root.Attribute("viewBox")?.Value ?? $"0 0 {root.Attribute("width")?.Value} {root.Attribute("height")?.Value}");
        if (box.Length != 4 || box[2] <= 0 || box[3] <= 0) throw new FormatException("The drawing has no usable viewBox.");

        var viewBox = new Rect(box[0], box[1], box[2], box[3]);
        var self = new SvgDrawing(viewBox, ink);
        var group = new DrawingGroup();
        self.Children(root, self.Read(root, new Style()), group, Matrix.Identity);
        self.FitStandIns();
        return (group, viewBox);
    }

    /// <summary>Words in a font this PC does not have, and the filled shapes they must not run into, both where they are on the drawing.</summary>
    private readonly List<(DrawingGroup Group, Rect Place, double X)> _standIns = [];
    private readonly List<Rect> _filled = [];
    private static readonly Lazy<HashSet<string>> Installed = new(() => new(System.Windows.Media.Fonts.SystemFontFamilies.SelectMany(f => f.FamilyNames.Values.Append(f.Source)), StringComparer.OrdinalIgnoreCase));

    /// <summary>
    /// The face that stands in for a missing font is often wider, so words that fit in the real one would run under the picture beside them.
    /// They are narrowed to fit. Words that would need much more than that were meant to cross.
    /// </summary>
    private void FitStandIns()
    {
        const double gap = 6, narrowest = .7;
        foreach (var (group, place, x) in _standIns)
        {
            var middle = place.Y + place.Height / 2;
            var limit = _filled.Where(s => s.Top < middle && s.Bottom > middle && s.Height > place.Height * .8 && s.Width > place.Height * .5)
                .Select(s => s.Left > place.Left + 1 ? s.Left : s.Right > place.Left ? s.Right : double.MaxValue)
                .Append(_viewBox.Right).Min() - gap;
            var fit = (limit - place.Left) / place.Width;
            if (fit is >= 1 or < narrowest || double.IsNaN(fit)) continue;
            var narrowed = new Matrix();
            narrowed.ScaleAt(fit, 1, x, 0);
            if (group.Transform is { } own) narrowed.Append(own.Value);
            group.Transform = new MatrixTransform(narrowed);
        }
    }

    private void Children(XElement parent, Style style, DrawingGroup into, Matrix at)
    {
        foreach (var element in parent.Elements())
        {
            if (++_elements > MaxElements) throw new FormatException("The drawing has too many elements.");
            var own = Read(element, style);
            var group = new DrawingGroup();
            var here = at;
            if (element.Attribute("transform")?.Value is { } moved) here.Prepend(ReadTransform(moved));
            switch (element.Name.LocalName)
            {
                case "g": Children(element, own, group, here); break;
                case "text":
                    Text(element, own, group);
                    if (own.IsStandIn && own.Anchor == "start" && here is { M12: 0, M21: 0, M11: > 0 } && group.Bounds is { IsEmpty: false, Width: > 0 } words) _standIns.Add((group, Rect.Transform(words, here), words.X));
                    break;
                default:
                    if (Shape(element, own) is not { } geometry) continue;
                    group.Children.Add(new GeometryDrawing(Brush(own.Fill, own.FillOpacity), Pen(own), geometry));
                    if (own.Fill is not null && geometry.Bounds is { IsEmpty: false } bounds) _filled.Add(Rect.Transform(bounds, here));
                    break;
            }
            if (Attribute(element, "opacity") is { } opacity) group.Opacity = Math.Clamp(Number(opacity, 1, own.FontSize), 0, 1);
            if (element.Attribute("transform")?.Value is { } transform) group.Transform = new MatrixTransform(ReadTransform(transform));
            into.Children.Add(group);
        }
    }

    /// <summary>Null for anything that is not a shape or draws nothing.</summary>
    private Geometry? Shape(XElement e, Style style)
    {
        double X(string attribute, double fallback = 0) => Attribute(e, attribute) is { } v ? Number(v, _viewBox.Width, style.FontSize) : fallback;
        double Y(string attribute, double fallback = 0) => Attribute(e, attribute) is { } v ? Number(v, _viewBox.Height, style.FontSize) : fallback;
        switch (e.Name.LocalName)
        {
            case "rect":
                double width = X("width"), height = Y("height");
                if (width <= 0 || height <= 0) return null;
                double rx = X("rx", Y("ry")), ry = Y("ry", rx);
                return new RectangleGeometry(new Rect(X("x"), Y("y"), width, height), Math.Min(Math.Max(0, rx), width / 2), Math.Min(Math.Max(0, ry), height / 2));
            case "circle":
                return X("r") is var r && r > 0 ? new EllipseGeometry(new Point(X("cx"), Y("cy")), r, r) : null;
            case "ellipse":
                return X("rx") > 0 && Y("ry") > 0 ? new EllipseGeometry(new Point(X("cx"), Y("cy")), X("rx"), Y("ry")) : null;
            case "line":
                return new LineGeometry(new Point(X("x1"), Y("y1")), new Point(X("x2"), Y("y2")));
            case "polygon" or "polyline":
                var n = Numbers(e.Attribute("points")?.Value ?? "");
                if (n.Length < 4) return null;
                var segments = Enumerable.Range(1, n.Length / 2 - 1).Select(i => new LineSegment(new Point(n[i * 2], n[i * 2 + 1]), true));
                return new PathGeometry([new PathFigure(new Point(n[0], n[1]), segments, e.Name.LocalName == "polygon")]) { FillRule = FillRule.Nonzero };
            case "path":
                return e.Attribute("d")?.Value is { Length: > 0 } d ? SvgPath.Parse(d) : null;
            default:
                return null;
        }
    }

    private sealed class Run
    {
        public required string Text;
        public required Style Style;
        public double Dx, Dy, Width;
    }

    private void Text(XElement element, Style style, DrawingGroup into)
    {
        double x = 0, y = 0;
        var chunk = new List<Run>();
        var afterSpace = true;
        Visit(element, style);
        Flush();

        void Visit(XElement e, Style own)
        {
            double dx = 0, dy = 0;
            if (Attribute(e, "x") is not null || Attribute(e, "y") is not null)
            {
                // A new position starts a new line, which is aligned on its own.
                Flush();
                afterSpace = true;
            }
            if (Attribute(e, "x") is { } ax) x = Number(ax, _viewBox.Width, own.FontSize);
            if (Attribute(e, "y") is { } ay) y = Number(ay, _viewBox.Height, own.FontSize);
            if (Attribute(e, "dx") is { } adx) dx = Number(adx, _viewBox.Width, own.FontSize);
            if (Attribute(e, "dy") is { } ady) dy = Number(ady, _viewBox.Height, own.FontSize);
            foreach (var node in e.Nodes())
            {
                if (node is XText text)
                {
                    var value = Spaces().Replace(text.Value, " ");
                    if (afterSpace) value = value.TrimStart();
                    if (value.Length == 0) continue;
                    afterSpace = value.EndsWith(' ');
                    chunk.Add(new Run { Text = value, Style = own, Dx = dx, Dy = dy });
                    dx = dy = 0;
                }
                else if (node is XElement { Name.LocalName: "tspan" } child)
                {
                    if (++_elements > MaxElements) throw new FormatException("The drawing has too many elements.");
                    Visit(child, Read(child, own));
                }
            }
        }

        void Flush()
        {
            if (chunk.Count == 0) return;
            chunk[^1].Text = chunk[^1].Text.TrimEnd();
            foreach (var run in chunk) run.Width = Glyphs(run).Sum(g => g.Advance);
            var total = chunk.Sum(r => r.Width + r.Dx);
            x -= chunk[0].Style.Anchor switch { "middle" => total / 2, "end" => total, _ => 0 };
            foreach (var run in chunk)
            {
                x += run.Dx;
                y += run.Dy;
                var lift = run.Style.FontSize * run.Style.Baseline switch
                {
                    "middle" or "central" => .35,
                    "hanging" or "text-before-edge" or "text-top" => .78,
                    "text-after-edge" or "text-bottom" or "ideographic" => -.2,
                    _ => 0,
                };
                foreach (var (text, advance) in Glyphs(run))
                {
                    var geometry = text.BuildGeometry(new Point(x, y + lift - text.Baseline));
                    into.Children.Add(new GeometryDrawing(Brush(run.Style.Fill, run.Style.FillOpacity), Pen(run.Style), geometry));
                    x += advance;
                }
            }
            chunk.Clear();
        }
    }

    /// <summary>The whole run, or single letters when it is spaced out.</summary>
    private static IEnumerable<(FormattedText Text, double Advance)> Glyphs(Run run)
    {
        var s = run.Style;
        if (s.LetterSpacing == 0)
        {
            var whole = Format(run.Text);
            yield return (whole, whole.WidthIncludingTrailingWhitespace);
            yield break;
        }
        var letters = StringInfo.GetTextElementEnumerator(run.Text);
        while (letters.MoveNext())
        {
            var letter = Format(letters.GetTextElement());
            yield return (letter, letter.WidthIncludingTrailingWhitespace + s.LetterSpacing);
        }

        FormattedText Format(string text) => new(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
            new Typeface(s.Family, s.Slant, s.Weight, FontStretches.Normal), s.FontSize, Brushes.Black, 1);
    }

    private Style Read(XElement e, Style inherited)
    {
        var s = inherited with { };
        // Size first: the other values may be relative to it.
        if (Attribute(e, "font-size") is { } size) s.FontSize = Math.Clamp(Number(size, inherited.FontSize, inherited.FontSize), .1, 4000);
        if (Attribute(e, "fill") is { } fill) s.Fill = ReadColor(fill, s.Fill);
        if (Attribute(e, "stroke") is { } stroke) s.Stroke = ReadColor(stroke, s.Stroke);
        if (Attribute(e, "fill-opacity") is { } fo) s.FillOpacity = Math.Clamp(Number(fo, 1, s.FontSize), 0, 1);
        if (Attribute(e, "stroke-opacity") is { } so) s.StrokeOpacity = Math.Clamp(Number(so, 1, s.FontSize), 0, 1);
        if (Attribute(e, "stroke-width") is { } sw) s.StrokeWidth = Math.Max(0, Number(sw, _viewBox.Width, s.FontSize));
        if (Attribute(e, "letter-spacing") is { } ls) s.LetterSpacing = ls == "normal" ? 0 : Number(ls, s.FontSize, s.FontSize);
        if (Attribute(e, "stroke-linecap") is { } cap) s.Cap = cap switch { "round" => PenLineCap.Round, "square" => PenLineCap.Square, _ => PenLineCap.Flat };
        if (Attribute(e, "stroke-linejoin") is { } join) s.Join = join switch { "round" => PenLineJoin.Round, "bevel" => PenLineJoin.Bevel, _ => PenLineJoin.Miter };
        if (Attribute(e, "stroke-dasharray") is { } dash)
        {
            var d = Numbers(dash);
            s.Dash = d.Length == 0 || d.Any(v => v < 0) || d.Sum() == 0 ? null : d.Length % 2 == 0 ? d : [.. d, .. d];
        }
        if (Attribute(e, "font-family") is { } family)
        {
            s.Family = ReadFamily(family);
            s.IsStandIn = s.Family.Source.Split(',')[0].Trim() is var first && !Installed.Value.Contains(first);
        }
        if (Attribute(e, "font-style") is { } slant) s.Slant = slant switch { "italic" => FontStyles.Italic, "oblique" => FontStyles.Oblique, _ => FontStyles.Normal };
        if (Attribute(e, "font-weight") is { } weight)
            s.Weight = weight switch
            {
                "bold" or "bolder" => FontWeights.Bold,
                "normal" or "lighter" => FontWeights.Normal,
                _ => int.TryParse(weight, NumberStyles.None, CultureInfo.InvariantCulture, out var w) && w is >= 1 and <= 999 ? FontWeight.FromOpenTypeWeight(w) : s.Weight,
            };
        if (Attribute(e, "text-anchor") is { } anchor) s.Anchor = anchor;
        if (Attribute(e, "dominant-baseline") is { } baseline) s.Baseline = baseline;
        return s;
    }

    private static string? Attribute(XElement e, string name)
    {
        if (e.Attribute("style")?.Value is { } style)
            foreach (var declaration in style.Split(';'))
                if (declaration.Split(':', 2) is [var key, var value] && key.Trim() == name) return value.Trim();
        return e.Attribute(name)?.Value.Trim();
    }

    private Brush? Brush(Color? color, double opacity)
    {
        if (color is not { } c) return null;
        return _ink is not null ? _ink(c) : Ink.Solid(Color.FromArgb((byte)Math.Round(c.A * opacity), c.R, c.G, c.B));
    }

    private Pen? Pen(Style s)
    {
        if (s.StrokeWidth <= 0 || Brush(s.Stroke, s.StrokeOpacity) is not { } brush) return null;
        var pen = new Pen(brush, s.StrokeWidth) { StartLineCap = s.Cap, EndLineCap = s.Cap, DashCap = s.Cap, LineJoin = s.Join, MiterLimit = 4 };
        if (s.Dash is { } dash) pen.DashStyle = new DashStyle(dash.Select(v => v / s.StrokeWidth), 0);
        return pen;
    }

    /// <summary>As the SVG rules say, a color that cannot be read leaves the inherited one.</summary>
    private static Color? ReadColor(string value, Color? inherited)
    {
        if (value is "none" or "transparent") return null;
        if (value.StartsWith('#'))
        {
            var hex = value[1..];
            if (hex.Length is 3 or 4) hex = string.Concat(hex.Select(c => $"{c}{c}"));
            if (hex.Length is not (6 or 8) || !uint.TryParse(hex, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var v)) return inherited;
            if (hex.Length == 6) v = v << 8 | 0xff;
            return Color.FromArgb((byte)v, (byte)(v >> 24), (byte)(v >> 16), (byte)(v >> 8));
        }
        if (value.StartsWith("rgb", StringComparison.Ordinal) && value.EndsWith(')') && value.IndexOf('(') is > 0 and var open)
        {
            var parts = value[(open + 1)..^1].Split([' ', ',', '/'], StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length is not (3 or 4)) return inherited;
            var n = new double[] { 0, 0, 0, 255 };
            for (var i = 0; i < parts.Length; i++)
            {
                if (!double.TryParse(parts[i].TrimEnd('%'), NumberStyles.Float, CultureInfo.InvariantCulture, out var part)) return inherited;
                n[i] = Math.Clamp(part * (parts[i].EndsWith('%') ? 2.55 : i == 3 ? 255 : 1), 0, 255);
            }
            return Color.FromArgb((byte)Math.Round(n[3]), (byte)Math.Round(n[0]), (byte)Math.Round(n[1]), (byte)Math.Round(n[2]));
        }
        return Named.TryGetValue(value, out var named) ? named : inherited;
    }

    private static readonly Dictionary<string, Color> Named = ReadNames();

    private static Dictionary<string, Color> ReadNames()
    {
        var names = new Dictionary<string, Color>(StringComparer.OrdinalIgnoreCase) { ["currentColor"] = Colors.Black };
        foreach (var property in typeof(Colors).GetProperties(BindingFlags.Public | BindingFlags.Static))
        {
            var color = (Color)property.GetValue(null)!;
            names[property.Name] = color;
            names[property.Name.Replace("Gray", "Grey")] = color;
        }
        return names;
    }

    private static FontFamily ReadFamily(string value)
    {
        // A WPF font name may also be a path or address; only plain names are allowed through.
        if (!PlainNames().IsMatch(value)) return Ink.Body;
        var names = value.Split(',').Select(n => n.Trim(' ', '\'', '"')).Where(n => n.Length > 0)
            .Select(n => n switch { "sans-serif" or "system-ui" => "Segoe UI", "serif" => "Georgia", "monospace" => "Consolas", "cursive" => "Segoe Print", _ => n });
        return new FontFamily(string.Join(", ", names.Append("Segoe UI")));
    }

    private static Matrix ReadTransform(string value)
    {
        var result = Matrix.Identity;
        foreach (Match m in TransformStep().Matches(value))
        {
            var n = Numbers(m.Groups[2].Value);
            double At(int i, double fallback = 0) => i < n.Length ? n[i] : fallback;
            var step = Matrix.Identity;
            switch (m.Groups[1].Value)
            {
                case "translate": step.Translate(At(0), At(1)); break;
                case "scale": step.Scale(At(0, 1), At(1, At(0, 1))); break;
                case "rotate": step.RotateAt(At(0), At(1), At(2)); break;
                case "skewX": step.Skew(At(0), 0); break;
                case "skewY": step.Skew(0, At(0)); break;
                case "matrix" when n.Length == 6: step = new Matrix(n[0], n[1], n[2], n[3], n[4], n[5]); break;
            }
            // SVG applies the rightmost step first; WPF multiplies left to right.
            result = step * result;
        }
        return result;
    }

    private static double Number(string value, double whole, double em)
    {
        var (text, unit) = value.EndsWith('%') ? (value[..^1], whole / 100)
            : value.EndsWith("em", StringComparison.Ordinal) ? (value[..^2], em)
            : value.EndsWith("px", StringComparison.Ordinal) ? (value[..^2], 1)
            : (value, 1);
        if (!double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var n) || !double.IsFinite(n) || Math.Abs(n) > 1e6)
            throw new FormatException($"\"{value}\" is not a number.");
        return n * unit;
    }

    private static double[] Numbers(string value) => NumberInList().Matches(value).Select(m => Number(m.Value, 1, 1)).ToArray();

    [GeneratedRegex(@"\s+")]
    private static partial Regex Spaces();

    [GeneratedRegex(@"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?")]
    private static partial Regex NumberInList();

    [GeneratedRegex(@"(translate|scale|rotate|skewX|skewY|matrix)\s*\(([^)]*)\)")]
    private static partial Regex TransformStep();

    [GeneratedRegex(@"\A[\p{L}\d ,'""-]{1,200}\z")]
    private static partial Regex PlainNames();
}

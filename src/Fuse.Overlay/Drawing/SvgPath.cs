using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace Fuse.Overlay.Drawing;

/// <summary>SVG path data to a WPF geometry. WPF's own parser rejects valid SVG such as packed arc flags.</summary>
internal ref struct SvgPath
{
    private readonly ReadOnlySpan<char> _text;
    private int _at;

    private SvgPath(ReadOnlySpan<char> text) => _text = text;

    public static Geometry Parse(string data)
    {
        var geometry = new PathGeometry { FillRule = FillRule.Nonzero };
        new SvgPath(data).Read(geometry);
        geometry.Freeze();
        return geometry;
    }

    private void Read(PathGeometry geometry)
    {
        Point at = default, start = default, control = default;
        char command = '\0', previous = '\0';
        PathFigure? figure = null;
        while (SkipSeparators())
        {
            if (char.IsAsciiLetter(_text[_at])) command = _text[_at++];
            else if (command is '\0' or 'Z' or 'z') throw Bad();
            // Extra pairs after a move are lines.
            else if (command == 'M') command = 'L';
            else if (command == 'm') command = 'l';

            var kind = char.ToUpperInvariant(command);
            var relative = char.IsLower(command);
            if (previous == '\0' && kind != 'M') throw Bad();
            if (kind == 'M' || (kind != 'Z' && figure is null))
            {
                if (kind == 'M') start = at = Pair(relative, at);
                figure = new PathFigure { StartPoint = at };
                geometry.Figures.Add(figure);
            }
            PathSegment? segment = null;
            switch (kind)
            {
                case 'M': break;
                case 'Z':
                    if (figure is not null) figure.IsClosed = true;
                    figure = null;
                    at = start;
                    break;
                case 'L': segment = new LineSegment(at = Pair(relative, at), true); break;
                case 'H': segment = new LineSegment(at = new(Number() + (relative ? at.X : 0), at.Y), true); break;
                case 'V': segment = new LineSegment(at = new(at.X, Number() + (relative ? at.Y : 0)), true); break;
                case 'C' or 'S':
                    var first = kind == 'C' ? Pair(relative, at) : previous is 'C' or 'S' ? Mirror(control, at) : at;
                    control = Pair(relative, at);
                    segment = new BezierSegment(first, control, at = Pair(relative, at), true);
                    break;
                case 'Q' or 'T':
                    control = kind == 'Q' ? Pair(relative, at) : previous is 'Q' or 'T' ? Mirror(control, at) : at;
                    segment = new QuadraticBezierSegment(control, at = Pair(relative, at), true);
                    break;
                case 'A':
                    double rx = Math.Abs(Number()), ry = Math.Abs(Number()), angle = Number();
                    bool large = Flag(), sweep = Flag();
                    at = Pair(relative, at);
                    segment = rx == 0 || ry == 0
                        ? new LineSegment(at, true)
                        : new ArcSegment(at, new Size(rx, ry), angle, large, sweep ? SweepDirection.Clockwise : SweepDirection.Counterclockwise, true);
                    break;
                default: throw Bad();
            }
            if (segment is not null)
            {
                segment.IsSmoothJoin = false;
                figure!.Segments.Add(segment);
            }
            previous = kind;
        }
        if (previous == '\0') throw Bad();
    }

    private static Point Mirror(Point p, Point around) => new(2 * around.X - p.X, 2 * around.Y - p.Y);

    private Point Pair(bool relative, Point from)
    {
        double x = Number(), y = Number();
        return relative ? new(from.X + x, from.Y + y) : new(x, y);
    }

    private bool SkipSeparators()
    {
        while (_at < _text.Length && (char.IsWhiteSpace(_text[_at]) || _text[_at] == ',')) _at++;
        return _at < _text.Length;
    }

    private bool Flag() => SkipSeparators() && _text[_at] is '0' or '1' ? _text[_at++] == '1' : throw Bad();

    private double Number()
    {
        if (!SkipSeparators()) throw Bad();
        var from = _at;
        if (_text[_at] is '+' or '-') _at++;
        var dot = false;
        for (; _at < _text.Length; _at++)
        {
            var c = _text[_at];
            if (c == '.' && !dot) dot = true;
            else if (c is 'e' or 'E')
            {
                _at++;
                if (_at < _text.Length && _text[_at] is '+' or '-') _at++;
                while (_at < _text.Length && char.IsAsciiDigit(_text[_at])) _at++;
                break;
            }
            else if (!char.IsAsciiDigit(c)) break;
        }
        return double.TryParse(_text[from.._at], NumberStyles.Float, CultureInfo.InvariantCulture, out var n) && Math.Abs(n) < 1e6 ? n : throw Bad();
    }

    private static FormatException Bad() => new("The path cannot be read.");
}

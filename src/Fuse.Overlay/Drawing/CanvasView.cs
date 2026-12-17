using System.Globalization;
using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;

namespace Fuse.Overlay.Drawing;

/// <param name="Target">Screen pixels.</param>
internal sealed record CanvasMark(MarkKind Kind, PixelRect Target, string? Text, Color? Color);

/// <summary>
/// The click-through drawing over one monitor: the trail, marks and the thing being pointed at.
/// Everything here is exact. The hand-made look never applies, because it would move things away from what they refer to.
/// </summary>
internal sealed class CanvasView : FrameworkElement
{
    private const int ChunkSize = 48;
    private readonly ContainerVisual _root = new(), _border = new(), _ink = new(), _missed = new();
    private Rect _extent = Rect.Empty;

    /// <summary>How long a missed loop stays: the stroke goes first, its hint after it has been read.</summary>
    internal static readonly TimeSpan StrokeFade = TimeSpan.FromSeconds(.9), HintStays = TimeSpan.FromSeconds(2.4), HintFade = TimeSpan.FromSeconds(.5);
    private readonly DrawingVisual _view = new(), _marks = new(), _stroke = new(), _brush = new();
    private readonly List<Point> _chunk = [];
    private (DrawingVisual Border, DrawingVisual Ink)? _open;
    private bool _hasMarks, _hasTarget, _hasView;

    public CanvasView(MonitorArea monitor)
    {
        Monitor = monitor;
        // Drawn in physical pixels from the monitor's corner; WPF units come in only here.
        _root.Transform = new ScaleTransform(1 / monitor.Scale, 1 / monitor.Scale);
        foreach (var visual in new Visual[] { _view, _marks, _stroke, _brush, _border, _ink, _missed }) _root.Children.Add(visual);
        // Paint soaks in: its edges are soft, not cut.
        _stroke.Effect = new System.Windows.Media.Effects.BlurEffect { Radius = Px(1.8) };
        RenderOptions.SetBitmapScalingMode(_view, BitmapScalingMode.HighQuality);
        AddVisualChild(_root);
        IsHitTestVisible = false;
    }

    public MonitorArea Monitor { get; }
    public bool IsEmpty => !_hasMarks && !_hasTarget && !_hasView && _ink.Children.Count == 0 && _missed.Children.Count == 0;

    /// <summary>A missed loop has finished fading.</summary>
    public event Action? Faded;

    /// <summary>Missed loops still fading, each a stroke and its hint.</summary>
    internal IReadOnlyList<(ContainerVisual Stroke, DrawingVisual Hint)> Missed => [.. _missed.Children.Cast<ContainerVisual>().Select(m => ((ContainerVisual)m.Children[0], (DrawingVisual)m.Children[1]))];

    /// <summary>The trail drawn so far did not close: it fades away, and a line beside it says how to make it count.</summary>
    /// <returns>Where the hint is, in screen pixels.</returns>
    public PixelRect? MissTrail(string hint, IReadOnlyList<PixelRect> avoid)
    {
        if (_ink.Children.Count == 0) return null;
        var stroke = new ContainerVisual();
        foreach (var layer in new[] { _border, _ink })
            while (layer.Children.Count > 0)
            {
                var piece = layer.Children[0];
                layer.Children.RemoveAt(0);
                stroke.Children.Add(piece);
            }
        var label = new DrawingVisual();
        PixelRect place;
        using (var dc = label.RenderOpen()) place = DrawTag(dc, Format(hint, 12.5, Ink.Paper), Outer(_extent), avoid, Ink.Iron);
        var missed = new ContainerVisual { Children = { stroke, label } };
        _missed.Children.Add(missed);
        ClearTrail();

        var clock = System.Diagnostics.Stopwatch.StartNew();
        var timer = new System.Windows.Threading.DispatcherTimer(System.Windows.Threading.DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(33) };
        timer.Tick += (_, _) =>
        {
            var t = clock.Elapsed;
            stroke.Opacity = Math.Max(0, 1 - t / StrokeFade);
            label.Opacity = Math.Clamp(1 - (t - HintStays) / HintFade, 0, 1);
            if (t < HintStays + HintFade) return;
            timer.Stop();
            _missed.Children.Remove(missed);
            Faded?.Invoke();
        };
        timer.Start();
        return place;
    }

    /// <summary>The area seen another way, laid exactly over it. Null takes it away.</summary>
    public void ShowView(PixelRect area, ImageSource? picture)
    {
        _hasView = picture is not null;
        using var dc = _view.RenderOpen();
        if (picture is not null) dc.DrawImage(picture, Local(area));
    }
    /// <summary>Where the labels ended up, in screen pixels.</summary>
    public IReadOnlyList<PixelRect> Labels { get; private set; } = [];

    /// <summary>The whole stroke the brush lays over its target, in screen pixels, while one is shown.</summary>
    public PixelRect? Stroke { get; private set; }
    /// <summary>Where the brush's bristles touch, in screen pixels.</summary>
    public PixelPoint? BrushTip { get; private set; }
    /// <summary>How much of the stroke is painted, from 0 to 1.</summary>
    public double Painted { get; private set; }

    protected override int VisualChildrenCount => 1;
    protected override Visual GetVisualChild(int index) => _root;

    /// <summary>Only the newest stretch is redrawn, so a long trail costs no more than a short one.</summary>
    public void AddTrail(IReadOnlyList<PixelPoint> points)
    {
        foreach (var p in points)
        {
            var point = new Point(p.X - Monitor.Bounds.X, p.Y - Monitor.Bounds.Y);
            _extent.Union(point);
            if (_chunk.Count > 0 && _chunk[^1] == point) continue;
            _chunk.Add(point);
            if (_chunk.Count < ChunkSize) continue;
            DrawChunk();
            _open = null;
            _chunk.RemoveRange(0, _chunk.Count - 1);
        }
        if (_chunk.Count > 0) DrawChunk();
    }

    private void DrawChunk()
    {
        if (_open is null)
        {
            _open = (new DrawingVisual(), new DrawingVisual());
            _border.Children.Add(_open.Value.Border);
            _ink.Children.Add(_open.Value.Ink);
        }
        var line = new StreamGeometry();
        using (var g = line.Open())
        {
            g.BeginFigure(_chunk[0], false, false);
            // A dot still needs a length to get its round ends.
            g.PolyLineTo(_chunk.Count == 1 ? [_chunk[0] + new Vector(.01, 0)] : _chunk.Skip(1).ToList(), true, true);
        }
        line.Freeze();
        using (var dc = _open.Value.Border.RenderOpen()) dc.DrawGeometry(null, Ink.Pen(Ink.Iron, Px(6)), line);
        using (var dc = _open.Value.Ink.RenderOpen()) dc.DrawGeometry(null, Ink.Pen(Ink.Orange, Px(3)), line);
    }

    public void ClearTrail()
    {
        _chunk.Clear();
        _open = null;
        _extent = Rect.Empty;
        _border.Children.Clear();
        _ink.Children.Clear();
    }

    public void ShowMarks(IReadOnlyList<CanvasMark> marks)
    {
        _hasMarks = marks.Count > 0;
        var labels = new List<PixelRect>();
        using (var dc = _marks.RenderOpen())
        {
            foreach (var mark in marks) DrawShape(dc, mark);
            // Labels last, so no outline runs through a word.
            foreach (var mark in marks)
                if (!string.IsNullOrWhiteSpace(mark.Text)) labels.Add(DrawLabel(dc, mark, labels, [.. marks.Where(m => m != mark).Select(m => m.Target)]));
        }
        Labels = labels;
    }

    /// <summary>Padding the stroke leaves around what it is about, in WPF units.</summary>
    public const double StrokePad = 7;

    /// <summary>
    /// The end of Tia's cord holds a brush. The first half of <paramref name="progress"/> carries it from <paramref name="cordStart"/> to the target;
    /// the second paints an orange stroke over it, left to right. No ring, no arrow, no words. Null takes it all away.
    /// </summary>
    public void ShowBrush(PixelRect? target, PixelPoint cordStart, double progress)
    {
        _hasTarget = target is not null;
        using var stroke = _stroke.RenderOpen();
        using var brush = _brush.RenderOpen();
        if (target is not { } t)
        {
            (Stroke, BrushTip, Painted) = (null, null, 0);
            return;
        }
        var k = Math.Clamp(progress, 0, 1);
        var area = Inflate(Local(t), Px(StrokePad));
        Stroke = Outer(area);
        var from = new Point(cordStart.X - Monitor.Bounds.X, cordStart.Y - Monitor.Bounds.Y);
        double left = area.Left, right = area.Right, middle = area.Top + area.Height / 2;
        Point tip;
        double tilt;
        if (k < .5)
        {
            // Out along a little arc, slowing as it arrives.
            var q = 1 - Math.Pow(1 - k / .5, 3);
            tip = new(from.X + (left - from.X) * q, from.Y + (middle - from.Y) * q - Math.Sin(q * Math.PI) * Px(40));
            (tilt, Painted) = (-10, 0);
        }
        else
        {
            var q = (k - .5) / .5;
            tip = new(left + (right - left) * q, middle + Math.Sin(q * Math.PI * 3) * Px(3) * (1 - q));
            (tilt, Painted) = (Math.Sin(k * 30) * 6 * (1 - q), q);
        }
        BrushTip = new((int)Math.Round(tip.X) + Monitor.Bounds.X, (int)Math.Round(tip.Y) + Monitor.Bounds.Y);
        if (Painted > 0)
        {
            stroke.PushClip(new RectangleGeometry(new Rect(left - Px(12), area.Top - Px(12), Math.Max(0, tip.X - left + Px(12)), area.Height + Px(24))));
            Paint(stroke, area, t);
            stroke.Pop();
        }
        DrawBrush(brush, from, tip, tilt);
    }

    /// <summary>A loose, slightly uneven band of see-through orange, with a few darker drags of the bristles along it.</summary>
    private void Paint(DrawingContext dc, Rect area, PixelRect seedFrom)
    {
        var random = new Random(HashCode.Combine(seedFrom.X, seedFrom.Y, seedFrom.Width, seedFrom.Height));
        double Wobble(double by) => (random.NextDouble() * 2 - 1) * by;
        var rise = Math.Min(area.Height * .45, Px(14));
        int steps = Math.Max(3, (int)(area.Width / Px(18)));
        var outline = new List<Point> { new(area.Left - Px(2) + Wobble(Px(1.5)), area.Top + area.Height / 2 + Wobble(Px(2))) };
        for (var i = 0; i <= steps; i++) outline.Add(new(area.Left + rise * .6 + (area.Width - rise * 1.2) * i / steps, area.Top + Wobble(Px(2.2))));
        outline.Add(new(area.Right + Px(3) + Wobble(Px(2)), area.Top + area.Height / 2 + Wobble(Px(3))));
        for (var i = steps; i >= 0; i--) outline.Add(new(area.Left + rise * .6 + (area.Width - rise * 1.2) * i / steps, area.Bottom + Wobble(Px(2.2))));
        var band = new StreamGeometry();
        using (var g = band.Open())
        {
            // Through the middles, with the points as handles: a soft shape with no corners.
            Point Mid(int i) => new((outline[i % outline.Count].X + outline[(i + 1) % outline.Count].X) / 2, (outline[i % outline.Count].Y + outline[(i + 1) % outline.Count].Y) / 2);
            g.BeginFigure(Mid(0), true, true);
            for (var i = 1; i <= outline.Count; i++) g.QuadraticBezierTo(outline[i % outline.Count], Mid(i), true, true);
        }
        band.Freeze();
        dc.PushOpacity(.5);
        dc.DrawGeometry(Ink.Orange, null, band);
        dc.Pop();
        var drag = Ink.Pen(Ink.Solid(Color.FromRgb(0xE0, 0x46, 0x00)), Math.Max(Px(1.5), area.Height * .09));
        dc.PushOpacity(.22);
        foreach (var at in new[] { .28, .52, .76 })
        {
            var y = area.Top + area.Height * at + Wobble(Px(1.5));
            dc.DrawLine(drag, new(area.Left + rise * (.3 + random.NextDouble() * .4), y), new(area.Right - rise * (.2 + random.NextDouble() * .5), y + Wobble(Px(1.5))));
        }
        dc.Pop();
    }

    /// <summary>Tia's striped cord, ending in a small brush with orange bristles, its tip at <paramref name="tip"/>.</summary>
    private void DrawBrush(DrawingContext dc, Point from, Point tip, double tilt)
    {
        var turn = new RotateTransform(tilt, tip.X, tip.Y);
        Point At(double x, double y) => turn.Transform(new Point(tip.X + Px(x), tip.Y + Px(y)));
        var end = At(44, -44);
        // It hangs down out of the island before it reaches the handle, and never loops off the top of the screen.
        var pull = new Point(end.X + Px(60), Math.Max(Px(6), end.Y - Px(60)));
        var cord = new PathGeometry([new PathFigure(from, [new BezierSegment(new(from.X, from.Y + Px(70)), pull, end, true)], false)]);
        cord.Freeze();
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, Px(5.5)), cord);
        dc.DrawGeometry(null, Ink.Pen(Ink.Paper, Px(3.5)), cord);
        dc.DrawGeometry(null, Ink.Pen(Ink.Solid(Color.FromRgb(0xB4, 0x55, 0x2A)), Px(3.5), PenLineCap.Flat, new DashStyle([5 / 3.5, 7 / 3.5], 0)), cord);
        dc.PushTransform(turn);
        dc.PushTransform(new TranslateTransform(tip.X, tip.Y));
        dc.PushTransform(new ScaleTransform(Px(1), Px(1)));
        dc.DrawLine(Ink.Pen(Ink.Iron, 6), new(23, -23), new(44, -44));
        dc.DrawLine(Ink.Pen(Ink.Solid(Color.FromRgb(0x9A, 0x94, 0x8A)), 8, PenLineCap.Flat), new(15, -15), new(24, -24));
        var bristles = Geometry.Parse("M0,0 C2,-7 7,-13 12,-19 L19,-12 C13,-7 7,-2 0,0 Z");
        bristles.Freeze();
        dc.DrawGeometry(Ink.Orange, Ink.Pen(Ink.Iron, 1.8), bristles);
        dc.Pop();
        dc.Pop();
        dc.Pop();
    }

    private void DrawShape(DrawingContext dc, CanvasMark mark)
    {
        var bounds = Local(mark.Target);
        var ink = mark.Color is { } c ? Ink.Solid(c) : Ink.Orange;
        switch (mark.Kind)
        {
            case MarkKind.Circle:
                // A rounded loop, because an ellipse around a line of text cuts through its ends.
                var loop = Inflate(bounds, Px(8));
                var radius = Math.Min(Math.Min(loop.Width, loop.Height) / 2, Px(26));
                Cased(dc, new RectangleGeometry(loop, radius, radius), ink, 3);
                break;
            case MarkKind.Box:
                Cased(dc, new RectangleGeometry(Inflate(bounds, Px(5)), Px(3), Px(3)), ink, 2.5, dashed: true);
                break;
            case MarkKind.Underline:
                Cased(dc, new LineGeometry(new(bounds.Left, bounds.Bottom + Px(4)), new(bounds.Right, bounds.Bottom + Px(4))), ink, 3);
                break;
            case MarkKind.Highlight:
                var fill = ((SolidColorBrush)ink).Color;
                dc.DrawRectangle(Ink.Solid(Color.FromArgb(82, fill.R, fill.G, fill.B)), Ink.Pen(ink, Px(1.5)), bounds);
                break;
            case MarkKind.Arrow:
                DrawArrow(dc, bounds, ink);
                break;
            case MarkKind.Note:
                // Only its text, next to the thing.
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(mark), mark.Kind, "Unknown mark.");
        }
    }

    private PixelRect DrawLabel(DrawingContext dc, CanvasMark mark, List<PixelRect> taken, IReadOnlyList<PixelRect> others)
    {
        var bounds = Local(mark.Target);
        var isNote = mark.Kind == MarkKind.Note;
        var anchor = mark.Kind switch
        {
            // The whole arrow, so its name sits past the tail and not on the line.
            MarkKind.Arrow => Rect.Union(bounds, ArrowTail(bounds)),
            MarkKind.Circle => Inflate(bounds, Px(10)),
            MarkKind.Highlight or MarkKind.Note => bounds,
            _ => Inflate(bounds, Px(7)),
        };
        return DrawTag(dc, Format(mark.Text!, 12.5, isNote ? Ink.Iron : Ink.Paper), Outer(anchor), taken, isNote ? Ink.Paper : Ink.Iron, others);
    }

    private PixelRect DrawTag(DrawingContext dc, FormattedText text, PixelRect anchor, IReadOnlyList<PixelRect> taken, Brush fill, IReadOnlyList<PixelRect>? others = null)
    {
        double padX = Px(9), padY = Px(4), edge = fill == Ink.Paper ? Px(5) : 0;
        var place = Placement.Label(anchor, (int)Math.Ceiling(text.Width + padX * 2 + edge), (int)Math.Ceiling(text.Height + padY * 2), Monitor, taken, others);
        var box = Local(place);
        if (fill == Ink.Paper)
        {
            // The same pinned note as on the board: paper, an orange edge, a hard shadow.
            dc.DrawRectangle(Ink.Iron, null, Rect.Offset(box, Px(2), Px(3)));
            dc.DrawRectangle(Ink.Paper, Ink.Pen(Ink.Iron, Px(1)), box);
            dc.DrawRectangle(Ink.Orange, null, new Rect(box.X, box.Y, edge, box.Height));
        }
        else dc.DrawRoundedRectangle(fill, Ink.Pen(Ink.Paper, Px(1)), box, Px(5), Px(5));
        dc.DrawText(text, new Point(box.X + padX + edge, box.Y + padY));
        return place;
    }

    private void DrawArrow(DrawingContext dc, Rect bounds, Brush ink)
    {
        var tail = ArrowTail(bounds);
        var inset = Math.Min(Px(12), bounds.Width / 2);
        var tip = new Point(Math.Clamp(tail.X, bounds.Left + inset, bounds.Right - inset), tail.Y > bounds.Bottom ? bounds.Bottom + Px(4) : bounds.Top - Px(4));
        var bend = new Point(tip.X + (tail.X - tip.X) * .1, tip.Y + (tail.Y - tip.Y) * .75);
        var direction = tip - bend;
        direction.Normalize();
        Vector across = new Vector(-direction.Y, direction.X) * Px(7.5), back = direction * Px(11);
        Cased(dc, new PathGeometry(
        [
            new PathFigure(tail, [new QuadraticBezierSegment(bend, tip, true)], false) { IsFilled = false },
            new PathFigure(tip - back + across, [new LineSegment(tip, true), new LineSegment(tip - back - across, true)], false) { IsFilled = false },
        ]), ink, 3);
    }

    /// <summary>Where an arrow starts: below and to the left when there is room, otherwise on the roomier side.</summary>
    private Point ArrowTail(Rect bounds)
    {
        double reach = Px(64), margin = Px(40), middle = bounds.Left + bounds.Width / 2;
        var down = bounds.Bottom + reach + margin <= Monitor.Bounds.Height || bounds.Top - reach < margin;
        var left = middle - reach >= margin;
        return new(Math.Clamp(middle + (left ? -reach : reach), 0, Monitor.Bounds.Width), Math.Clamp(down ? bounds.Bottom + reach : bounds.Top - reach, 0, Monitor.Bounds.Height));
    }

    /// <summary>Iron under color, so a line shows on light, dark and busy backgrounds alike.</summary>
    private void Cased(DrawingContext dc, Geometry shape, Brush ink, double width, bool dashed = false)
    {
        var cap = dashed ? PenLineCap.Flat : PenLineCap.Round;
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, Px(width + 3), cap), shape);
        // Dash lengths count in line widths.
        dc.DrawGeometry(null, Ink.Pen(ink, Px(width), cap, dashed ? new DashStyle([9 / width, 6 / width], 0) : null), shape);
    }

    private FormattedText Format(string text, double size, Brush brush) => new(text.Trim(), CultureInfo.CurrentUICulture, FlowDirection.LeftToRight,
        new Typeface(Ink.Body, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), Px(size), brush, 1) { MaxTextWidth = Px(240), MaxLineCount = 6, Trimming = TextTrimming.WordEllipsis };

    private double Px(double units) => units * Monitor.Scale;
    private Rect Local(PixelRect r) => new(r.X - Monitor.Bounds.X, r.Y - Monitor.Bounds.Y, r.Width, r.Height);
    private PixelRect Outer(Rect r)
    {
        int x = (int)Math.Floor(r.X), y = (int)Math.Floor(r.Y);
        return new(x + Monitor.Bounds.X, y + Monitor.Bounds.Y, (int)Math.Ceiling(r.Right) - x, (int)Math.Ceiling(r.Bottom) - y);
    }
    private static Rect Inflate(Rect r, double by) => Rect.Inflate(r, by, by);
}

/// <summary>The soft orange ring that follows the cursor while the keys are held. One cached picture.</summary>
internal sealed class GlowView : FrameworkElement
{
    public const double Diameter = 76;

    public GlowView() => IsHitTestVisible = false;

    protected override void OnRender(DrawingContext dc) =>
        Smudge.Small.Draw(dc, "glow", new Rect(14, 14, 48, 48), VisualTreeHelper.GetDpi(this).DpiScaleX,
            d => d.DrawEllipse(null, new Pen(Ink.Orange, 6), new Point(Diameter / 2, Diameter / 2), 20, 20));
}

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
    private readonly DrawingVisual _view = new(), _marks = new(), _target = new();
    private readonly List<Point> _chunk = [];
    private (DrawingVisual Border, DrawingVisual Ink)? _open;
    private bool _hasMarks, _hasTarget, _hasView;

    public CanvasView(MonitorArea monitor)
    {
        Monitor = monitor;
        // Drawn in physical pixels from the monitor's corner; WPF units come in only here.
        _root.Transform = new ScaleTransform(1 / monitor.Scale, 1 / monitor.Scale);
        foreach (var visual in new Visual[] { _view, _marks, _target, _border, _ink, _missed }) _root.Children.Add(visual);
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
    public PixelRect? TargetLabel { get; private set; }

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

    /// <param name="avoid">Tia herself, so the label never lands on her.</param>
    public void ShowTarget(PixelRect? target, string? label, PixelRect avoid)
    {
        _hasTarget = target is not null;
        TargetLabel = null;
        using var dc = _target.RenderOpen();
        if (target is not { } t) return;
        var ring = Inflate(Local(t), Px(4));
        Cased(dc, new RectangleGeometry(ring, Px(6), Px(6)), Ink.Orange, 2.5);
        if (!string.IsNullOrWhiteSpace(label)) TargetLabel = DrawTag(dc, Format(label, 13, Ink.Paper), Outer(ring), [avoid], Ink.Iron);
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

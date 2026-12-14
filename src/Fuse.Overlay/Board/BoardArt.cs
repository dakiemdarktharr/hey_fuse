using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Board;

/// <summary>Draws the board in image pixels, the same on the screen and in the finished picture.</summary>
/// <param name="unit">Image pixels per WPF unit, so lines and notes have their normal size on the user's screen.</param>
internal sealed class BoardArt(BitmapSource picture, double unit)
{
    public const double NoteWidth = 220, NoteFont = 13;

    public int Width => picture.PixelWidth;
    public int Height => picture.PixelHeight;
    public double Unit => unit;

    /// <summary>The screenshot with the places of lifted pieces painted over.</summary>
    public void DrawBase(DrawingContext dc, BoardState state)
    {
        dc.DrawImage(picture, new Rect(0, 0, Width, Height));
        foreach (var patch in state.Patches) dc.DrawImage(patch.Fill, ToRect(patch.Area));
    }

    public void DrawItems(DrawingContext dc, IEnumerable<BoardItem> items)
    {
        foreach (var item in items)
            switch (item)
            {
                case Piece piece:
                    dc.PushTransform(new TranslateTransform(piece.Dx, piece.Dy));
                    DrawAtHome(dc, piece);
                    dc.Pop();
                    break;
                case PenLine line:
                    Cased(dc, Line(line.Points));
                    break;
                case ArrowLine arrow:
                    DrawArrow(dc, arrow);
                    break;
                case Note note:
                    DrawNote(dc, note);
                    break;
            }
    }

    private static void DrawAtHome(DrawingContext dc, Piece piece)
    {
        dc.DrawImage(piece.Picture, ToRect(piece.Home));
        foreach (var patch in piece.Patches) dc.DrawImage(patch.Fill, ToRect(patch.Area));
    }

    /// <summary>Part of one layer alone, at home. Transparent where the layer has nothing.</summary>
    public BitmapSource Crop(BoardState state, Piece? layer, PixelRect area, Size? size = null, Action<DrawingContext>? over = null)
    {
        var (w, h) = size is { } s ? ((int)s.Width, (int)s.Height) : (area.Width, area.Height);
        return Render(w, h, dc =>
        {
            dc.PushTransform(new MatrixTransform((double)w / area.Width, 0, 0, (double)h / area.Height, -area.X * (double)w / area.Width, -area.Y * (double)h / area.Height));
            if (layer is null) DrawBase(dc, state);
            else DrawAtHome(dc, layer);
            over?.Invoke(dc);
            dc.Pop();
        });
    }

    public BitmapSource Flatten(BoardState state) => Render(Width, Height, dc =>
    {
        DrawBase(dc, state);
        DrawItems(dc, state.Items);
    });

    private static BitmapSource Render(int width, int height, Action<DrawingContext> draw)
    {
        var visual = new DrawingVisual();
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.HighQuality);
        using (var dc = visual.RenderOpen()) draw(dc);
        var image = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        image.Freeze();
        return image;
    }

    /// <summary>Part of a generated picture that shows <paramref name="frame"/>, cut to the hole in it.</summary>
    public static BitmapSource CutFilling(BitmapSource generated, PixelRect frame, PixelRect hole) => Render(hole.Width, hole.Height, dc =>
        dc.DrawImage(generated, new Rect(frame.X - hole.X, frame.Y - hole.Y, frame.Width, frame.Height)));

    public static byte[] Encode(BitmapSource image)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return stream.ToArray();
    }

    // ---- Shapes

    public Rect Bounds(BoardItem item) => item switch
    {
        Piece piece => ToRect(piece.Bounds),
        PenLine line => Line(line.Points).Bounds,
        ArrowLine arrow => new Rect(ToPoint(arrow.From), ToPoint(arrow.To)),
        Note note => NoteBox(note).Box,
        _ => throw new InvalidOperationException($"Unknown item {item}."),
    };

    public bool Touches(BoardItem item, PixelPoint at)
    {
        var p = new Point(at.X + .5, at.Y + .5);
        return item switch
        {
            PenLine line => Line(line.Points).StrokeContains(new Pen(Brushes.Black, 16 * unit) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, LineJoin = PenLineJoin.Round }, p),
            ArrowLine arrow => new LineGeometry(ToPoint(arrow.From), ToPoint(arrow.To)).StrokeContains(new Pen(Brushes.Black, 16 * unit) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round }, p),
            _ => Bounds(item).Contains(p),
        };
    }

    private static StreamGeometry Line(IReadOnlyList<PixelPoint> points)
    {
        var line = new StreamGeometry();
        using (var g = line.Open())
        {
            g.BeginFigure(ToPoint(points[0]), false, false);
            // A dot still needs a length to get its round ends.
            g.PolyLineTo(points.Count == 1 ? [ToPoint(points[0]) + new Vector(.01, 0)] : [.. points.Skip(1).Select(ToPoint)], true, true);
        }
        line.Freeze();
        return line;
    }

    /// <summary>The same orange on iron as the loop the user draws with.</summary>
    private void Cased(DrawingContext dc, Geometry shape)
    {
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 6 * unit), shape);
        dc.DrawGeometry(null, Ink.Pen(Ink.Orange, 3 * unit), shape);
    }

    private void DrawArrow(DrawingContext dc, ArrowLine arrow)
    {
        Point from = ToPoint(arrow.From), to = ToPoint(arrow.To);
        var direction = to - from;
        if (direction.Length < 1) return;
        direction.Normalize();
        Vector across = new Vector(-direction.Y, direction.X) * 8 * unit, back = direction * 12 * unit;
        Cased(dc, new PathGeometry(
        [
            new PathFigure(from, [new LineSegment(to, true)], false) { IsFilled = false },
            new PathFigure(to - back + across, [new LineSegment(to, true), new LineSegment(to - back - across, true)], false) { IsFilled = false },
        ]));
    }

    /// <summary>The same pinned note as the marks on the screen: paper, an orange edge, a hard shadow.</summary>
    private void DrawNote(DrawingContext dc, Note note)
    {
        var (box, text) = NoteBox(note);
        DrawNotePaper(dc, box, unit);
        dc.DrawText(text, new Point(box.X + 14 * unit, box.Y + 6 * unit));
    }

    public static void DrawNotePaper(DrawingContext dc, Rect box, double unit)
    {
        dc.DrawRectangle(Ink.Iron, null, Rect.Offset(box, 2 * unit, 3 * unit));
        dc.DrawRectangle(Ink.Paper, Ink.Pen(Ink.Iron, unit), box);
        dc.DrawRectangle(Ink.Orange, null, new Rect(box.X, box.Y, 5 * unit, box.Height));
    }

    private (Rect Box, FormattedText Text) NoteBox(Note note)
    {
        var text = new FormattedText(note.Text, Words.Culture, FlowDirection.LeftToRight, new Typeface(Ink.Body, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), NoteFont * unit, Ink.Iron, 1) { MaxTextWidth = NoteWidth * unit };
        return (new Rect(note.At.X, note.At.Y, Math.Ceiling(text.Width + 24 * unit), Math.Ceiling(text.Height + 12 * unit)), text);
    }

    public static Rect ToRect(PixelRect r) => new(r.X, r.Y, r.Width, r.Height);
    private static Point ToPoint(PixelPoint p) => new(p.X, p.Y);
}

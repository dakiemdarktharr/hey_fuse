using System.Globalization;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// The copied page with everything the user said about it in the picture itself: their circles as they drew them, numbered, and beside
/// the page a column with each note's words and the changes. The page keeps its place and size, so pixel numbers still fit it.
/// </summary>
internal static class NoteSheet
{
    /// <summary>More changes than this would make the picture too tall to read; the rest are in the words.</summary>
    internal const int MostChanges = 30;

    /// <summary>The page alone when there is nothing to say about it.</summary>
    /// <param name="first">The number of the first note, as on its pin and in the brief.</param>
    public static BitmapSource Draw(BitmapSource page, IReadOnlyList<MockupNote> notes, IReadOnlyList<string> changes, int first = 1)
    {
        if (notes.Count + changes.Count == 0) return page;
        int column = Math.Clamp(page.PixelWidth * 3 / 10, 300, 620), width = page.PixelWidth + column;
        // Chats shrink a large picture, so the letters grow with it.
        var size = Math.Max(15, width / 95.0);
        double left = page.PixelWidth + size * 1.2, room = column - size * 2.4, y = size * 1.2;
        var words = new List<(FormattedText Text, Point At)>();
        var marks = new List<(int Number, Point At)>();

        void Say(string text, double indent = 0, bool strong = false, int? number = null)
        {
            var line = Text(text, size, strong ? FontWeights.Bold : FontWeights.Normal, Ink.Paper);
            line.MaxTextWidth = room - indent;
            if (number is { } n) marks.Add((n, new(left + size * .8, y + size * .7)));
            words.Add((line, new(left + indent, y)));
            y += line.Height + size * .55;
        }

        if (notes.Count > 0) Say(Words.Get("SheetNotes"), strong: true);
        foreach (var (index, note) in notes.Index())
        {
            var said = note.Text.Length > 0 ? note.Text : string.Join(", ", note.Pictures.Select(System.IO.Path.GetFileName));
            Say(said, size * 2.2, number: first + index);
        }
        if (changes.Count > 0)
        {
            if (notes.Count > 0) y += size;
            Say(Words.Get("SheetChanges"), strong: true);
        }
        foreach (var change in changes.Take(MostChanges)) Say("– " + change);
        if (changes.Count > MostChanges) Say(Words.Get("SheetMore", changes.Count - MostChanges));

        var height = Math.Max(page.PixelHeight, (int)Math.Ceiling(y + size * .6));
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(Ink.Iron, null, new(0, 0, width, height));
            dc.DrawImage(page, new(0, 0, page.PixelWidth, page.PixelHeight));
            foreach (var (index, note) in notes.Index())
            {
                if (note.Area is not { } a) continue;
                Around(dc, note, a, size);
                Number(dc, first + index, new(Math.Clamp(a.X, size, Math.Max(size, page.PixelWidth - size)), Math.Clamp(a.Y, size, Math.Max(size, page.PixelHeight - size))), size);
            }
            foreach (var (text, at) in words) dc.DrawText(text, at);
            foreach (var (number, at) in marks) Number(dc, number, at, size);
        }
        var picture = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        picture.Render(visual);
        picture.Freeze();
        return picture;
    }

    /// <summary>The line the user drew, closed; a box round the spot when there is none.</summary>
    private static void Around(DrawingContext dc, MockupNote note, PixelRect area, double size)
    {
        // A dark line under the orange one, so it shows on an orange page too.
        Pen under = Ink.Pen(Ink.Iron, size * .38), over = Ink.Pen(Ink.Orange, size * .22);
        if (note.Loop.Count < 3)
        {
            Rect box = new(area.X, area.Y, area.Width, area.Height);
            dc.DrawRectangle(null, under, box);
            dc.DrawRectangle(null, over, box);
            return;
        }
        var line = new StreamGeometry();
        using (var draw = line.Open())
        {
            draw.BeginFigure(new(note.Loop[0].X, note.Loop[0].Y), isFilled: false, isClosed: true);
            draw.PolyLineTo([.. note.Loop.Skip(1).Select(p => new Point(p.X, p.Y))], isStroked: true, isSmoothJoin: true);
        }
        line.Freeze();
        dc.DrawGeometry(null, under, line);
        dc.DrawGeometry(null, over, line);
    }

    private static void Number(DrawingContext dc, int number, Point at, double size)
    {
        dc.DrawEllipse(Ink.Orange, Ink.Pen(Ink.Iron, size * .13), at, size * .85, size * .85);
        var text = Text(number.ToString(CultureInfo.InvariantCulture), size, FontWeights.Bold, Ink.Iron);
        dc.DrawText(text, new(at.X - text.Width / 2, at.Y - text.Height / 2));
    }

    private static FormattedText Text(string text, double size, FontWeight weight, Brush ink)
        => new(text, Words.Culture, FlowDirection.LeftToRight, new(Ink.Body, FontStyles.Normal, weight, FontStretches.Normal), size, ink, 1);
}

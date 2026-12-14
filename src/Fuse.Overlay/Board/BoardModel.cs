using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Overlay.Board;

// Everything here is in image pixels of the frozen screenshot. A lifted piece also remembers where it came from ("home").

/// <summary>Paint over the place a piece was lifted from. <paramref name="Area"/> is at home, so it travels with its layer.</summary>
internal sealed record Patch(int Piece, PixelRect Area, BitmapSource Fill);

internal abstract record BoardItem(int Id);

/// <param name="Name">What Windows calls it. Null for a piece the user cut out.</param>
/// <param name="Layer">The piece it was lifted from, or null for the screenshot itself.</param>
internal sealed record Piece(int Id, string? Name, PixelRect Home, int? Layer, BitmapSource Picture, IReadOnlyList<Patch> Patches, PixelPoint At) : BoardItem(Id)
{
    public PixelRect Bounds => Home with { X = At.X, Y = At.Y };
    public int Dx => At.X - Home.X;
    public int Dy => At.Y - Home.Y;
}

internal sealed record PenLine(int Id, IReadOnlyList<PixelPoint> Points) : BoardItem(Id);
internal sealed record ArrowLine(int Id, PixelPoint From, PixelPoint To) : BoardItem(Id);
internal sealed record Note(int Id, PixelPoint At, string Text) : BoardItem(Id);

/// <summary>One moment of the board. Never changed, so undo is just going back to an earlier one.</summary>
/// <param name="Items">Back to front.</param>
/// <param name="Deleted">Pieces taken away; what was still on them went too.</param>
internal sealed record BoardState(IReadOnlyList<Patch> Patches, IReadOnlyList<BoardItem> Items, IReadOnlyList<Piece> Deleted)
{
    public static readonly BoardState Empty = new([], [], []);

    public BoardItem? Find(int id) => Items.FirstOrDefault(i => i.Id == id);
    public IEnumerable<Piece> Pieces => Items.OfType<Piece>();

    public BoardState With(BoardItem item) => Find(item.Id) is null ? this with { Items = [.. Items, item] } : this with { Items = [.. Items.Select(i => i.Id == item.Id ? item : i)] };

    /// <summary>A lifted piece keeps its depth: right on top of its layer, under whatever was already lifted over it.</summary>
    public BoardState Lift(Piece piece)
    {
        var at = Items.ToList().FindIndex(i => i.Id == piece.Layer) + 1;
        return this with { Items = [.. Items.Take(at), piece, .. Items.Skip(at)] };
    }

    public BoardState Without(int id) => Find(id) is not { } item ? this
        : this with { Items = [.. Items.Where(i => i.Id != id)], Deleted = item is Piece piece ? [.. Deleted, piece] : Deleted };

    public BoardState Move(int id, int dx, int dy) => dx == 0 && dy == 0 || Find(id) is not { } item ? this : With(item switch
    {
        Piece p => p with { At = Offset(p.At, dx, dy) },
        PenLine p => p with { Points = [.. p.Points.Select(q => Offset(q, dx, dy))] },
        ArrowLine a => a with { From = Offset(a.From, dx, dy), To = Offset(a.To, dx, dy) },
        Note n => n with { At = Offset(n.At, dx, dy) },
        _ => throw new InvalidOperationException($"Unknown item {item}."),
    });

    /// <summary>The paint on the layer a piece was lifted from, replaced by <paramref name="fill"/>. Null when the hole is not there any more.</summary>
    public BoardState? Repaint(int piece, BitmapSource fill)
    {
        IReadOnlyList<Patch>? Change(IReadOnlyList<Patch> patches) => patches.Any(p => p.Piece == piece) ? [.. patches.Select(p => p.Piece == piece ? p with { Fill = fill } : p)] : null;
        if (Change(Patches) is { } changed) return this with { Patches = changed };
        foreach (var layer in Pieces)
            if (Change(layer.Patches) is { } inside) return With(layer with { Patches = inside });
        return null;
    }

    private static PixelPoint Offset(PixelPoint p, int dx, int dy) => new(p.X + dx, p.Y + dy);
}

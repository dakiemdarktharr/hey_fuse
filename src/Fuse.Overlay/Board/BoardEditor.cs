using System.Windows;
using System.Windows.Media.Imaging;
using Fuse.Contracts;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Board;

internal enum BoardTool { Select, Pen, Arrow, Text }

/// <summary>Something Windows found in the screenshot that is still where it was. Lifted only when the user moves or deletes it.</summary>
internal sealed record BoardElement(string Name, PixelRect Bounds);

/// <summary>What the pointer is on: an item of the board, or an element still in the picture.</summary>
internal readonly record struct BoardTarget(int? Item, BoardElement? Element)
{
    public bool IsNone => Item is null && Element is null;
}

/// <summary>What the user does on the board, without any window. All points are image pixels.</summary>
internal sealed class BoardEditor
{
    private readonly BoardElement[] _elements;
    private readonly List<BoardState> _history = [BoardState.Empty];
    private int _now;
    private int _lastId;
    private string? _mergeKey;

    private BoardState? _draft;
    private PixelPoint? _press;
    private BoardTarget _pressed;
    private List<PixelPoint>? _stroke;

    /// <param name="region">What the user circled. Elements elsewhere, or as large as the region itself, are background.</param>
    public BoardEditor(BoardArt art, PixelRect region, IEnumerable<BoardElement> elements)
    {
        Art = art;
        Region = Intersect(region, Image);
        _elements = [.. elements.Select(e => e with { Bounds = Intersect(e.Bounds, Image) })
            .Where(e => e.Bounds is { Width: >= 6, Height: >= 6 } && Intersect(e.Bounds, Region).Area is > 0 and var shared && shared < Region.Area * .85)
            // A control and the text inside it often have the same bounds; the last one listed is the innermost.
            .Reverse().DistinctBy(e => e.Bounds)];
    }

    public BoardArt Art { get; }
    public PixelRect Region { get; }
    private PixelRect Image => new(0, 0, Art.Width, Art.Height);

    /// <summary>What is on the board now, including a drag that has not ended.</summary>
    public BoardState State => _draft ?? _history[_now];
    public bool CanUndo => _now > 0;
    public bool CanRedo => _now < _history.Count - 1;
    public BoardTool Tool { get; private set; }
    public BoardTarget Selected { get; private set; }
    public BoardTarget Hover { get; private set; }
    public PixelRect? Marquee { get; private set; }

    public event Action? Changed;

    public void Use(BoardTool tool)
    {
        Cancel();
        (Tool, Selected, Hover) = (tool, default, default);
        Changed?.Invoke();
    }

    // ---- History

    private void Commit(BoardState state, string? mergeKey = null)
    {
        _draft = null;
        if (state == _history[_now]) return;
        // Holding an arrow key is one move, not thirty.
        if (mergeKey is null || mergeKey != _mergeKey || CanRedo) _now++;
        _mergeKey = mergeKey;
        _history.RemoveRange(_now, _history.Count - _now);
        _history.Add(state);
    }

    /// <summary>Puts back a board the user closed earlier, as one step: Undo gives the clean board.</summary>
    public void Restore(BoardState state)
    {
        Cancel();
        Commit(state);
        _lastId = Math.Max(_lastId, state.Items.Concat(state.Deleted).Select(i => i.Id).DefaultIfEmpty(0).Max());
        Changed?.Invoke();
    }

    public void Undo() => Go(-1);
    public void Redo() => Go(1);

    private void Go(int step)
    {
        Cancel();
        if (_now + step < 0 || _now + step >= _history.Count) return;
        _now += step;
        _mergeKey = null;
        Hover = default;
        if (Selected.Item is { } id && State.Find(id) is null) Selected = default;
        Changed?.Invoke();
    }

    // ---- Finding things

    /// <summary>The piece an element is part of now: the smallest one lifted from around it. Deleted pieces count, because they took it along.</summary>
    private Piece? LayerOf(BoardState state, BoardElement element) => state.Pieces.Concat(state.Deleted)
        .Where(p => Intersect(p.Home, element.Bounds).Area >= element.Bounds.Area * .9).MinBy(p => p.Home.Area);

    private IEnumerable<BoardElement> ElementsOn(BoardState state, Piece? layer) => _elements.Where(e =>
        LayerOf(state, e) is var own && own?.Id == layer?.Id && (own is null || e.Bounds.Area < own.Home.Area * .95));

    public BoardTarget Hit(PixelPoint at)
    {
        var state = State;
        // What is selected stays in hand, even with something smaller on it.
        if (Selected.Item is { } selected && state.Find(selected) is { } held && Art.Touches(held, at)) return Selected;
        foreach (var item in state.Items.Reverse())
        {
            if (!Art.Touches(item, at)) continue;
            return item is Piece piece && Smallest(piece, new(at.X - piece.Dx, at.Y - piece.Dy)) is { } inside ? new(null, inside) : new(item.Id, null);
        }
        return new(null, Smallest(null, at));

        BoardElement? Smallest(Piece? layer, PixelPoint home) => ElementsOn(state, layer).Where(e => e.Bounds.Contains(home)).MinBy(e => e.Bounds.Area);
    }

    /// <summary>Where a target is on the board now.</summary>
    public Rect? BoundsOf(BoardTarget target)
    {
        if (target.Item is { } id) return State.Find(id) is { } item ? Art.Bounds(item) : null;
        if (target.Element is not { } element) return null;
        var layer = LayerOf(State, element);
        return Rect.Offset(BoardArt.ToRect(element.Bounds), layer?.Dx ?? 0, layer?.Dy ?? 0);
    }

    // ---- Lifting

    private (BoardState State, int Id)? Lift(BoardState state, BoardTarget target)
    {
        if (target.Item is { } id) return (state, id);
        return target.Element is { } element ? Lift(state, LayerOf(state, element), element.Bounds, element.Name) : null;
    }

    /// <summary>Null when nothing would be left around the piece.</summary>
    private (BoardState State, int Id)? Lift(BoardState state, Piece? layer, PixelRect home, string? name)
    {
        home = Intersect(home, layer?.Home ?? Image);
        if (home.Area == 0) return null;
        const int m = HoleFill.Margin;
        if (HoleFill.Render(Art.Crop(state, layer, new(home.X - m, home.Y - m, home.Width + m * 2, home.Height + m * 2))) is not { } fill) return null;
        var id = ++_lastId;
        var patches = layer?.Patches ?? state.Patches;
        // Holes inside the piece go with it.
        bool IsInside(Patch p) => Intersect(p.Area, home) == p.Area;
        var piece = new Piece(id, string.IsNullOrWhiteSpace(name) ? null : name, home, layer?.Id, Art.Crop(state, layer, home), [.. patches.Where(IsInside)], new(home.X + (layer?.Dx ?? 0), home.Y + (layer?.Dy ?? 0)));
        IReadOnlyList<Patch> left = [.. patches.Where(p => !IsInside(p)), new(id, home, fill)];
        state = layer is null ? state with { Patches = left } : state.With(layer with { Patches = left });
        return (state.Lift(piece), id);
    }

    // ---- Pointer

    public void Point(PixelPoint at)
    {
        var hover = Tool == BoardTool.Select ? Hit(at) : default;
        if (hover == Hover) return;
        Hover = hover;
        Changed?.Invoke();
    }

    public void Press(PixelPoint at)
    {
        Cancel();
        _press = at;
        if (Tool == BoardTool.Select) _pressed = Selected = Hit(at);
        else if (Tool == BoardTool.Pen)
        {
            _stroke = [at];
            _draft = State.With(new PenLine(++_lastId, [at]));
        }
        Changed?.Invoke();
    }

    public void Drag(PixelPoint at)
    {
        if (_press is not { } from) return;
        int dx = at.X - from.X, dy = at.Y - from.Y;
        var start = _history[_now];
        switch (Tool)
        {
            case BoardTool.Pen when _stroke![^1] != at:
                _stroke.Add(at);
                _draft = start.With(new PenLine(_lastId, [.. _stroke]));
                break;
            case BoardTool.Arrow:
                _draft = IsFar(dx, dy, 8) ? start.With(new ArrowLine(_lastId + 1, from, at)) : null;
                break;
            case BoardTool.Select when _pressed.IsNone:
                Marquee = Intersect(new(Math.Min(from.X, at.X), Math.Min(from.Y, at.Y), Math.Abs(dx), Math.Abs(dy)), Image);
                break;
            case BoardTool.Select when _draft is not null || IsFar(dx, dy, 3):
                if (_lifted is null)
                {
                    _lifted = Lift(start, _pressed);
                    if (_lifted is null) return;
                    Selected = new(_lifted.Value.Id, null);
                }
                _draft = Move(_lifted.Value.State, _lifted.Value.Id, dx, dy);
                break;
            default:
                return;
        }
        Changed?.Invoke();
    }

    private (BoardState State, int Id)? _lifted;

    public void Release()
    {
        if (_press is null) return;
        if (Marquee is { } cut)
        {
            var size = 8 * Art.Unit;
            if (cut.Width >= size && cut.Height >= size) CutOut(cut);
        }
        else if (_draft is { } draft)
        {
            if (Tool == BoardTool.Arrow) _lastId++;
            Commit(draft);
        }
        Cancel();
        Changed?.Invoke();
    }

    private void CutOut(PixelRect area)
    {
        var state = State;
        var layer = state.Pieces.LastOrDefault(p => p.Bounds.Contains(area.Center));
        if (Lift(state, layer, area with { X = area.X - (layer?.Dx ?? 0), Y = area.Y - (layer?.Dy ?? 0) }, null) is not { } lifted) return;
        Commit(lifted.State);
        Selected = new(lifted.Id, null);
    }

    /// <summary>Drops a gesture that has not ended.</summary>
    public void Cancel() => (_press, _draft, _stroke, _lifted, Marquee, _pressed) = (null, null, null, null, null, default);

    private bool IsFar(int dx, int dy, double units) => Math.Sqrt((double)dx * dx + (double)dy * dy) >= units * Art.Unit;

    /// <summary>The middle of an item always stays on the picture, so nothing can get lost.</summary>
    private BoardState Move(BoardState state, int id, int dx, int dy)
    {
        if (state.Find(id) is not { } item) return state;
        var bounds = Art.Bounds(item);
        int cx = (int)(bounds.X + bounds.Width / 2), cy = (int)(bounds.Y + bounds.Height / 2);
        return state.Move(id, Placement.Fit(dx, -cx, Art.Width - 1 - cx), Placement.Fit(dy, -cy, Art.Height - 1 - cy));
    }

    // ---- Keys and notes

    public void Nudge(int dx, int dy)
    {
        if (_press is not null || Lift(State, Selected) is not { } lifted) return;
        Selected = new(lifted.Id, null);
        Commit(Move(lifted.State, lifted.Id, dx, dy), "nudge " + lifted.Id);
        Changed?.Invoke();
    }

    public void Delete()
    {
        if (_press is not null || Lift(State, Selected) is not { } lifted) return;
        Commit(lifted.State.Without(lifted.Id));
        // Still known by its id, so its hole can be filled better.
        Selected = new(lifted.Id, null);
        Changed?.Invoke();
    }

    public Note? NoteAt(PixelPoint at) => State.Items.OfType<Note>().LastOrDefault(n => Art.Touches(n, at));

    /// <summary>Adds a note, changes one, or removes it when the text is empty.</summary>
    public void Write(Note? old, PixelPoint at, string text)
    {
        text = text.Trim();
        if (text.Length == 0)
        {
            if (old is not null) Commit(State.Without(old.Id));
        }
        else if (old?.Text != text) Commit(State.With(old is null ? new Note(++_lastId, at, text) : old with { Text = text }));
        Changed?.Invoke();
    }

    // ---- Holes

    /// <summary>The hole left by what is selected, or by what was just deleted.</summary>
    public (Piece? Layer, PixelRect Home, int Piece)? Hole
    {
        get
        {
            if (_press is not null || Selected.Item is not { } id) return null;
            if (State.Patches.FirstOrDefault(p => p.Piece == id) is { } patch) return (null, patch.Area, id);
            foreach (var layer in State.Pieces)
                if (layer.Patches.FirstOrDefault(p => p.Piece == id) is { } inside) return (layer, inside.Area, id);
            return null;
        }
    }

    /// <summary>False when the hole was undone in the meantime.</summary>
    public bool Fill(int piece, BitmapSource fill)
    {
        if (State.Repaint(piece, fill) is not { } painted) return false;
        Cancel();
        Commit(painted);
        Changed?.Invoke();
        return true;
    }

    // ---- The list for the model

    /// <summary>One plain sentence for each thing that is different, in the order it was first touched.</summary>
    public IReadOnlyList<string> Describe()
    {
        var sentences = new List<(int Id, string Text)>();
        foreach (var piece in State.Deleted) sentences.Add((piece.Id, Words.Get("ChangeDeleted", NameOf(piece))));
        foreach (var item in State.Items)
            switch (item)
            {
                case Piece { Dx: 0, Dy: 0 }:
                    break;
                case Piece p:
                    string? across = p.Dx == 0 ? null : Words.Get(p.Dx > 0 ? "ToRight" : "ToLeft", Math.Abs(p.Dx)), down = p.Dy == 0 ? null : Words.Get(p.Dy > 0 ? "ToDown" : "ToUp", Math.Abs(p.Dy));
                    sentences.Add((p.Id, Words.Get("ChangeMoved", NameOf(p), across is not null && down is not null ? Words.Get("And", across, down) : across ?? down!)));
                    break;
                case PenLine line:
                    var area = Art.Bounds(line);
                    sentences.Add((line.Id, Words.Get("ChangePen", (int)area.Left, (int)area.Top, (int)area.Right, (int)area.Bottom)));
                    break;
                case ArrowLine a:
                    sentences.Add((a.Id, Words.Get("ChangeArrow", a.From.X, a.From.Y, a.To.X, a.To.Y)));
                    break;
                case Note n:
                    sentences.Add((n.Id, Words.Get("ChangeNote", n.At.X, n.At.Y, n.Text.ReplaceLineEndings(" "))));
                    break;
            }
        return [.. sentences.OrderBy(s => s.Id).Select(s => s.Text)];

        static string NameOf(Piece piece)
        {
            if (piece.Name is not { } name) return Words.Get("CutPiece", piece.Home.X, piece.Home.Y);
            name = name.ReplaceLineEndings(" ").Trim();
            return "\"" + (name.Length > 60 ? name[..60].TrimEnd() + "…" : name) + "\"";
        }
    }

    private static PixelRect Intersect(PixelRect a, PixelRect b)
    {
        int left = Math.Max(a.X, b.X), top = Math.Max(a.Y, b.Y), right = Math.Min(a.X + a.Width, b.X + b.Width), bottom = Math.Min(a.Y + a.Height, b.Y + b.Height);
        return right <= left || bottom <= top ? new(left, top, 0, 0) : new(left, top, right - left, bottom - top);
    }
}

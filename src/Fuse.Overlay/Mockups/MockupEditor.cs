using Fuse.Contracts;

namespace Fuse.Overlay.Mockups;

/// <summary>A handle on the selected element's frame, named by the edges it moves.</summary>
[Flags]
internal enum Edges { None = 0, Left = 1, Top = 2, Right = 4, Bottom = 8 }

/// <summary>A line another element's edge or middle lies on, shown while something snaps to it. Image pixels.</summary>
internal readonly record struct Guide(bool IsVertical, int At);

/// <summary>What the user does to a rebuilt screen, without any window. Every point and size is in image pixels of the mockup's source picture.</summary>
internal sealed class MockupEditor
{
    /// <summary>Elements smaller than this cannot be made by resizing.</summary>
    public const int Smallest = 4;
    /// <summary>Elements covering this much of the picture are its background: the pointer goes through them, so a loop can start there.</summary>
    public const double BackgroundShare = .85;

    private readonly List<Mockup> _history;
    private readonly Dictionary<string, PixelRect> _homes = [];
    private int _now;
    private string? _mergeKey;
    private Mockup? _draft;

    private PixelPoint? _press;
    private Gesture _gesture;
    private MockupElement? _held;
    private Edges _edges;
    private List<PixelPoint>? _loop;

    private enum Gesture { None, Move, Resize, Loop }

    public MockupEditor(Mockup mockup)
    {
        _history = [mockup];
        Remember(mockup);
    }

    /// <summary>The mockup as it is now, including a drag that has not ended.</summary>
    public Mockup State => _draft ?? _history[_now];
    public int Width => State.Source.Width;
    public int Height => State.Source.Height;
    public bool CanUndo => _now > 0;
    public bool CanRedo => _now < _history.Count - 1;
    public string? Selected { get; private set; }
    public string? Hover { get; private set; }
    /// <summary>Lines being snapped to during a drag.</summary>
    public IReadOnlyList<Guide> Guides { get; private set; } = [];
    /// <summary>The loop being drawn, or the last one drawn while its note is open.</summary>
    public IReadOnlyList<PixelPoint>? Loop => _loop;
    /// <summary>Image pixels per unit on the screen, so a grab or a snap feels the same at any zoom.</summary>
    public double Unit { get; set; } = 1;

    public event Action? Changed;
    /// <summary>A loop was closed: the note box opens beside it.</summary>
    public event Action? Circled;

    public MockupElement? Find(string? id) => id is null ? null : State.Elements.FirstOrDefault(e => e.Id == id);

    /// <summary>
    /// Where the source pixels of an image element come from: where it was the first time it was seen,
    /// so a moved or resized picture still shows itself and not what is now under it.
    /// </summary>
    public IReadOnlyDictionary<string, PixelRect> Homes => _homes;

    private void Remember(Mockup mockup)
    {
        foreach (var e in mockup.Elements)
            if (e.UsesSourcePixels) _homes.TryAdd(e.Id, e.Bounds);
    }

    // ---- History

    /// <returns>A new step was made; false when nothing changed or it joined the step before, as a held arrow key does.</returns>
    private bool Commit(Mockup mockup, string? mergeKey = null)
    {
        _draft = null;
        if (Same(mockup, _history[_now])) return false;
        // Holding an arrow key is one move, not thirty.
        var isNew = mergeKey is null || mergeKey != _mergeKey || CanRedo;
        if (isNew) _now++;
        _mergeKey = mergeKey;
        _history.RemoveRange(_now, _history.Count - _now);
        _history.Add(mockup);
        return isNew;
    }

    // ---- What the user did, as counts for usage stats

    /// <summary>The user's own moves, each drag or held arrow key once; Fuse's changes, undo and redo do not count.</summary>
    public int Moves { get; private set; }
    public int Resizes { get; private set; }
    public int Retypes { get; private set; }
    public int MotionsSet { get; private set; }

    private static bool Same(Mockup a, Mockup b) => ReferenceEquals(a, b) || a.Source == b.Source && a.BackgroundHex == b.BackgroundHex && a.Elements.SequenceEqual(b.Elements) && a.Brand.SequenceEqual(b.Brand);

    /// <summary>Fuse's change, as one step: undo gives back what the user had.</summary>
    public void Replace(Mockup mockup)
    {
        Cancel();
        Remember(mockup);
        Commit(mockup);
        _mergeKey = null;
        if (Find(Selected) is null) Selected = null;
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
        if (Find(Selected) is null) Selected = null;
        Changed?.Invoke();
    }

    private Mockup With(Mockup mockup, MockupElement element) => mockup with { Elements = [.. mockup.Elements.Select(e => e.Id == element.Id ? element : e)] };

    // ---- Finding things

    public bool IsBackground(MockupElement element) => (double)element.Bounds.Width * element.Bounds.Height >= (double)Width * Height * BackgroundShare;

    /// <summary>Back to front, as they are drawn.</summary>
    public IEnumerable<MockupElement> InDrawingOrder => State.Elements.Select((e, i) => (e, i)).OrderBy(p => p.e.Z).ThenBy(p => p.i).Select(p => p.e);

    /// <summary>The topmost element under the point, never the background.</summary>
    public string? Hit(PixelPoint at) => InDrawingOrder.Reverse().FirstOrDefault(e => !IsBackground(e) && Contains(e.Bounds, at))?.Id;

    /// <summary>A handle of the selected element under the point.</summary>
    public Edges HandleAt(PixelPoint at)
    {
        if (Find(Selected) is not { } element) return Edges.None;
        var reach = 6 * Unit;
        foreach (var (edges, point) in Handles(element.Bounds))
            if (Math.Abs(point.X - at.X) <= reach && Math.Abs(point.Y - at.Y) <= reach) return edges;
        return Edges.None;
    }

    public static IEnumerable<(Edges Edges, PixelPoint At)> Handles(PixelRect b)
    {
        int l = b.X, t = b.Y, r = b.X + b.Width, d = b.Y + b.Height, cx = b.X + b.Width / 2, cy = b.Y + b.Height / 2;
        yield return (Edges.Left | Edges.Top, new(l, t));
        yield return (Edges.Right | Edges.Top, new(r, t));
        yield return (Edges.Left | Edges.Bottom, new(l, d));
        yield return (Edges.Right | Edges.Bottom, new(r, d));
        yield return (Edges.Top, new(cx, t));
        yield return (Edges.Bottom, new(cx, d));
        yield return (Edges.Left, new(l, cy));
        yield return (Edges.Right, new(r, cy));
    }

    private static bool Contains(PixelRect r, PixelPoint p) => p.X >= r.X && p.Y >= r.Y && p.X < r.X + r.Width && p.Y < r.Y + r.Height;

    // ---- Pointer

    public void Point(PixelPoint at)
    {
        var hover = _press is null ? Hit(at) : Hover;
        if (hover == Hover) return;
        Hover = hover;
        Changed?.Invoke();
    }

    /// <param name="loop">Draw a loop even when the press is on an element: with the right button, or with Alt held.</param>
    public void Press(PixelPoint at, bool loop = false)
    {
        Cancel();
        _press = at;
        _edges = loop ? Edges.None : HandleAt(at);
        if (_edges != Edges.None) (_gesture, _held) = (Gesture.Resize, Find(Selected));
        else if (!loop && Hit(at) is { } id)
        {
            Selected = id;
            (_gesture, _held) = (Gesture.Move, Find(id));
        }
        else
        {
            // Empty paper, the background, the desk around the page, or asked for: a loop starts here.
            Selected = null;
            _gesture = Gesture.Loop;
            _loop = [Clamp(at)];
        }
        Changed?.Invoke();
    }

    public void Drag(PixelPoint at)
    {
        if (_press is not { } from) return;
        int dx = at.X - from.X, dy = at.Y - from.Y;
        switch (_gesture)
        {
            case Gesture.Move when _held is { } held && (_draft is not null || Math.Abs(dx) + Math.Abs(dy) >= 3 * Unit):
                _draft = With(_history[_now], held with { Bounds = Moved(held, dx, dy) });
                break;
            case Gesture.Resize when _held is { } held:
                _draft = With(_history[_now], held with { Bounds = Resized(held, dx, dy) });
                break;
            case Gesture.Loop when _loop![^1] != at:
                _loop.Add(Clamp(at));
                break;
            default:
                return;
        }
        Changed?.Invoke();
    }

    public void Release()
    {
        if (_press is null) return;
        var closed = false;
        if (_gesture == Gesture.Loop)
        {
            // A click on empty paper only puts the selection down.
            if (_loop is { } loop && IsLoop(loop)) closed = true;
            else _loop = null;
        }
        else if (_draft is { } draft && Commit(draft))
        {
            if (_gesture == Gesture.Move) Moves++;
            else Resizes++;
        }
        (_press, _draft, _held, _gesture, Guides) = (null, null, null, Gesture.None, []);
        Changed?.Invoke();
        if (closed) Circled?.Invoke();
    }

    /// <summary>Drops a gesture that has not ended. A loop already closed stays.</summary>
    public void Cancel()
    {
        if (_gesture == Gesture.Loop) _loop = null;
        (_press, _draft, _held, _gesture, Guides) = (null, null, null, Gesture.None, []);
    }

    /// <summary>The note it belonged to was closed or sent.</summary>
    public void ForgetLoop()
    {
        _loop = null;
        Changed?.Invoke();
    }

    private PixelPoint Clamp(PixelPoint at) => new(Math.Clamp(at.X, 0, Width - 1), Math.Clamp(at.Y, 0, Height - 1));

    private bool IsLoop(IReadOnlyList<PixelPoint> loop)
    {
        var area = BoundsOf(loop);
        return area.Width >= 12 * Unit && area.Height >= 12 * Unit;
    }

    // ---- Moving and resizing

    private PixelRect Moved(MockupElement held, int dx, int dy)
    {
        var b = held.Bounds;
        var moved = b with { X = b.X + dx, Y = b.Y + dy };
        var (snapX, guideX) = Snap([moved.X, moved.X + moved.Width / 2, moved.X + moved.Width], held.Id, vertical: true);
        var (snapY, guideY) = Snap([moved.Y, moved.Y + moved.Height / 2, moved.Y + moved.Height], held.Id, vertical: false);
        Guides = [.. new[] { guideX, guideY }.OfType<Guide>()];
        moved = moved with { X = moved.X + snapX, Y = moved.Y + snapY };
        // Its middle always stays on the picture, so nothing can get lost.
        return moved with
        {
            X = Math.Clamp(moved.X, -moved.Width / 2, Width - 1 - moved.Width / 2),
            Y = Math.Clamp(moved.Y, -moved.Height / 2, Height - 1 - moved.Height / 2),
        };
    }

    private PixelRect Resized(MockupElement held, int dx, int dy)
    {
        var b = held.Bounds;
        int left = b.X, top = b.Y, right = b.X + b.Width, bottom = b.Y + b.Height;
        var guides = new List<Guide>();
        if (_edges.HasFlag(Edges.Left)) left = Edge(left + dx, true, l => Math.Min(l, right - Smallest));
        if (_edges.HasFlag(Edges.Right)) right = Edge(right + dx, true, r => Math.Max(r, left + Smallest));
        if (_edges.HasFlag(Edges.Top)) top = Edge(top + dy, false, t => Math.Min(t, bottom - Smallest));
        if (_edges.HasFlag(Edges.Bottom)) bottom = Edge(bottom + dy, false, d => Math.Max(d, top + Smallest));
        Guides = guides;
        return new(left, top, right - left, bottom - top);

        int Edge(int at, bool vertical, Func<int, int> limit)
        {
            var (shift, guide) = Snap([at], held.Id, vertical);
            if (guide is { } g) guides.Add(g);
            return limit(at + shift);
        }
    }

    /// <summary>The smallest shift that puts one of <paramref name="lines"/> on an edge or middle of another element, within a few units.</summary>
    private (int Shift, Guide? Guide) Snap(int[] lines, string except, bool vertical)
    {
        var reach = 6 * Unit;
        (int Shift, Guide? Guide) best = (0, null);
        var bestDistance = double.MaxValue;
        foreach (var other in State.Elements)
        {
            if (other.Id == except || IsBackground(other)) continue;
            var o = other.Bounds;
            int[] targets = vertical ? [o.X, o.X + o.Width / 2, o.X + o.Width] : [o.Y, o.Y + o.Height / 2, o.Y + o.Height];
            foreach (var line in lines)
                foreach (var target in targets)
                    if (Math.Abs(target - line) is var distance && distance <= reach && distance < bestDistance)
                        (best, bestDistance) = ((target - line, new Guide(vertical, target)), distance);
        }
        return best;
    }

    /// <summary>Moves the selected element a few pixels, as one step however long the key is held.</summary>
    public void Nudge(int dx, int dy)
    {
        if (_press is not null || Find(Selected) is not { } element) return;
        var b = element.Bounds;
        if (Commit(With(State, element with { Bounds = b with { X = b.X + dx, Y = b.Y + dy } }), "nudge " + element.Id)) Moves++;
        Changed?.Invoke();
    }

    public void Select(string? id)
    {
        Selected = Find(id)?.Id;
        Changed?.Invoke();
    }

    public void Retype(string id, string text)
    {
        if (Find(id) is not { } element || element.Text == text) return;
        if (Commit(With(State, element with { Text = text }))) Retypes++;
        Changed?.Invoke();
    }

    public void SetMotion(string id, MockupMotion motion)
    {
        if (Find(id) is not { } element || element.Motion == motion) return;
        if (Commit(With(State, element with { Motion = motion }))) MotionsSet++;
        Changed?.Invoke();
    }

    // ---- The loop

    /// <summary>The circled area, clamped to the picture.</summary>
    public PixelRect? Focus => _loop is { } loop ? BoundsOf(loop) : null;

    /// <summary>
    /// Elements inside or touching the loop: one with a corner or its middle inside it, or one the line passes over.
    /// An element much larger than the loop holds it rather than being circled, so it is left out.
    /// </summary>
    public IReadOnlyList<string> FocusIds()
    {
        if (_loop is not { Count: >= 3 } loop) return [];
        var area = BoundsOf(loop);
        var most = 4.0 * Math.Max(1, area.Width) * Math.Max(1, area.Height);
        return [.. InDrawingOrder.Where(e => (double)e.Bounds.Width * e.Bounds.Height <= most && Touches(e.Bounds, loop)).Select(e => e.Id)];
    }

    private static bool Touches(PixelRect r, IReadOnlyList<PixelPoint> loop)
    {
        PixelPoint[] marks = [new(r.X, r.Y), new(r.X + r.Width, r.Y), new(r.X, r.Y + r.Height), new(r.X + r.Width, r.Y + r.Height), new(r.X + r.Width / 2, r.Y + r.Height / 2)];
        return marks.Any(m => Inside(m, loop)) || loop.Any(p => Contains(r, p));
    }

    /// <summary>Even-odd rule; the loop is closed from its last point back to its first.</summary>
    private static bool Inside(PixelPoint p, IReadOnlyList<PixelPoint> loop)
    {
        var inside = false;
        for (int i = 0, j = loop.Count - 1; i < loop.Count; j = i++)
        {
            var (a, b) = (loop[i], loop[j]);
            if (a.Y > p.Y != b.Y > p.Y && p.X < (double)(b.X - a.X) * (p.Y - a.Y) / (b.Y - a.Y) + a.X) inside = !inside;
        }
        return inside;
    }

    private static PixelRect BoundsOf(IReadOnlyList<PixelPoint> points)
    {
        int left = points.Min(p => p.X), top = points.Min(p => p.Y), right = points.Max(p => p.X), bottom = points.Max(p => p.Y);
        return new(left, top, right - left, bottom - top);
    }
}

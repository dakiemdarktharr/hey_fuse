using Fuse.Contracts;

namespace Fuse.Overlay.Mockups;

/// <summary>A handle on the selected element's frame, named by the edges it moves.</summary>
[Flags]
internal enum Edges { None = 0, Left = 1, Top = 2, Right = 4, Bottom = 8, Turn = 16 }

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
    /// <summary>The loop there was before the one being drawn.</summary>
    private List<PixelPoint>? _earlier;

    private enum Gesture { None, Move, Resize, Loop, Turn }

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
    /// <summary>What was added to <see cref="Selected"/> with Shift.</summary>
    private readonly List<string> _also = [];
    /// <summary>Everything selected, the first one first.</summary>
    public IReadOnlyList<string> Selection => Selected is { } first ? [first, .. _also.Where(i => i != first && Find(i) is not null)] : [];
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
    public int Turns { get; private set; }
    public int Recolours { get; private set; }
    public int Arranges { get; private set; }
    public int Removals { get; private set; }

    private static bool Same(Mockup a, Mockup b) => ReferenceEquals(a, b) || ReferenceEquals(a.Arranged, b.Arranged) && ReferenceEquals(a.Notes, b.Notes) && a.Source == b.Source && a.BackgroundHex == b.BackgroundHex && a.Elements.SequenceEqual(b.Elements) && a.Brand.SequenceEqual(b.Brand);

    /// <summary>Fuse's change, as one step: undo gives back what the user had.</summary>
    public void Replace(Mockup mockup)
    {
        Cancel();
        Remember(mockup);
        Commit(mockup);
        _mergeKey = null;
        DropGone();
        Changed?.Invoke();
    }

    /// <summary>What is no longer on the page is no longer selected; without its first, nothing is, or the rest would come back with the next click.</summary>
    private void DropGone()
    {
        if (Find(Selected) is null) Selected = null;
        _also.RemoveAll(id => Selected is null || Find(id) is null);
    }

    public void Undo() => Go(-1);
    public void Redo() => Go(1);

    private void Go(int step)
    {
        Cancel();
        if (_now + step < 0 || _now + step >= _history.Count) return;
        _now += step;
        _mergeKey = null;
        DropGone();
        Changed?.Invoke();
    }

    private static Mockup With(Mockup mockup, IReadOnlyDictionary<string, MockupElement> changed) => mockup with { Elements = [.. mockup.Elements.Select(e => changed.GetValueOrDefault(e.Id, e))] };
    private static Mockup With(Mockup mockup, MockupElement element) => mockup with { Elements = [.. mockup.Elements.Select(e => e.Id == element.Id ? element : e)] };

    // ---- Finding things

    public bool IsBackground(MockupElement element) => (double)element.Bounds.Width * element.Bounds.Height >= (double)Width * Height * BackgroundShare;

    /// <summary>Back to front, as they are drawn.</summary>
    public IEnumerable<MockupElement> InDrawingOrder => State.Elements.Select((e, i) => (e, i)).OrderBy(p => p.e.Z).ThenBy(p => p.i).Select(p => p.e);

    /// <summary>The topmost element under the point, never the background.</summary>
    public string? Hit(PixelPoint at) => InDrawingOrder.Reverse().FirstOrDefault(e => !IsBackground(e) && Contains(e.Bounds, Level(e, at)) && !IsTurnedAlong(e))?.Id;

    /// <summary>The point as the element sees it when it is not turned.</summary>
    private static PixelPoint Level(MockupElement e, PixelPoint at) => e.Angle == 0 ? at : Turned(at, Middle(e.Bounds), -e.Angle);

    private static (double X, double Y) Middle(PixelRect r) => (r.X + r.Width / 2.0, r.Y + r.Height / 2.0);

    private static PixelPoint Turned(PixelPoint at, (double X, double Y) around, double degrees)
    {
        double a = degrees * Math.PI / 180, x = at.X - around.X, y = at.Y - around.Y;
        return new((int)Math.Round(around.X + x * Math.Cos(a) - y * Math.Sin(a)), (int)Math.Round(around.Y + x * Math.Sin(a) + y * Math.Cos(a)));
    }

    /// <summary>What lies on something turned is part of its picture, and no longer where its own box says.</summary>
    private bool IsTurnedAlong(MockupElement e) => State.IsLive && e.Angle == 0 && State.Elements.Any(p => p.Angle != 0 && LiveTree.Holds(p.Bounds, e.Bounds) && Tree.Around(e.Id).Contains(p.Id));

    private LiveTree? _tree;
    private LiveTree Tree => _tree ??= new(_history[0]);
    /// <summary>What goes along with the drag, and with the arrow keys: settled when the move begins, so what it passes over on the way stays.</summary>
    private HashSet<string> _dragged = [], _nudged = [];

    private IEnumerable<MockupElement> On(MockupElement top) =>
        State.Elements.Where(e => LiveTree.Holds(top.Bounds, e.Bounds) && (Tree.Around(e.Id).Contains(top.Id) || IsPutOn(e.Id, top.Id)));

    /// <summary>It came to lie there by being moved itself, and not by the other being moved or pulled over it.</summary>
    private bool IsPutOn(string id, string top)
    {
        static MockupElement? In(Mockup page, string id) => page.Elements.FirstOrDefault(e => e.Id == id);
        for (var i = _now; i > 0; i--)
        {
            if (In(_history[i - 1], id) is not { } was || In(_history[i], id) is not { } now) return false;
            if (In(_history[i - 1], top) is { } under && LiveTree.Holds(under.Bounds, was.Bounds)) continue;
            return now.Bounds != was.Bounds;
        }
        return false;
    }

    /// <summary>
    /// In a live page what lies on a thing goes with it, all the way down: what lay on it from the start, and what the user put there.
    /// Something it was only moved over stays where it is.
    /// </summary>
    private HashSet<string> Family(IEnumerable<string> ids)
    {
        var family = ids.ToHashSet();
        if (State.IsLive)
            foreach (var top in family.Select(Find).OfType<MockupElement>().ToArray())
                family.UnionWith(On(top).Select(e => e.Id));
        return family;
    }

    /// <summary>A handle of the selected element under the point.</summary>
    public Edges HandleAt(PixelPoint at)
    {
        if (Find(Selected) is not { } element) return Edges.None;
        if (Selection.Count > 1) return Edges.None;
        var reach = 6 * Unit;
        at = Level(element, at);
        if (State.IsLive && Knob(element) is var knob && Math.Abs(knob.X - at.X) <= reach + Unit && Math.Abs(knob.Y - at.Y) <= reach + Unit) return Edges.Turn;
        foreach (var (edges, point) in Handles(element.Bounds))
            if (Math.Abs(point.X - at.X) <= reach && Math.Abs(point.Y - at.Y) <= reach) return edges;
        return Edges.None;
    }

    /// <summary>
    /// Turns the selected element: over the middle of its top edge, or inside it when there is no room above, or under it when its middle
    /// would then be covered. Before turning.
    /// </summary>
    public PixelPoint Knob(MockupElement e)
    {
        var (top, height) = (e.Bounds.Y, e.Bounds.Height);
        var y = top - 26 * Unit >= 0 || e.Angle != 0 ? top - 26 * Unit : height >= 48 * Unit ? top + 14 * Unit : top + height + 26 * Unit;
        return new(e.Bounds.X + e.Bounds.Width / 2, (int)y);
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
    /// <param name="add">With Shift held: puts the element into the selection, or takes it out.</param>
    public void Press(PixelPoint at, bool loop = false, bool add = false)
    {
        Cancel();
        _press = at;
        _edges = loop ? Edges.None : HandleAt(at);
        if (add && !loop && Hit(at) is { } other)
        {
            Toggle(other);
            _press = null;
        }
        else if (_edges == Edges.Turn) (_gesture, _held) = (Gesture.Turn, Find(Selected));
        else if (_edges != Edges.None) (_gesture, _held) = (Gesture.Resize, Find(Selected));
        else if (!loop && Hit(at) is { } id)
        {
            // Taking hold of one of several moves them all.
            if (!Selection.Contains(id)) _also.Clear();
            if (_also.Count == 0) Selected = id;
            (_gesture, _held, _dragged) = (Gesture.Move, Find(id), Family(Selection));
        }
        else
        {
            // Empty paper, the background, the desk around the page, or asked for: a loop starts here.
            Selected = null;
            _also.Clear();
            _gesture = Gesture.Loop;
            (_earlier, _loop) = (_loop, [Clamp(at)]);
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
                var to = Moved(held, dx, dy);
                _draft = Shift(_dragged, to.X - held.Bounds.X, to.Y - held.Bounds.Y);
                break;
            case Gesture.Turn when _held is { } held && (_draft is not null || Math.Abs(dx) + Math.Abs(dy) >= 3 * Unit):
                var (mx, my) = Middle(held.Bounds);
                // From where the knob is, which may be under it.
                double Way(PixelPoint p) => Math.Atan2(p.Y - my, p.X - mx) * 180 / Math.PI;
                var angle = held.Angle + Way(at) - Way(from);
                // Catches on straight and on the half corners.
                var near = Math.Round(angle / 45) * 45;
                if (Math.Abs(angle - near) <= 3) angle = near;
                _draft = With(_history[_now], held with { Angle = Math.Round((angle % 360 + 540) % 360 - 180) is var turned && turned == -180 ? 180 : turned });
                break;
            case Gesture.Resize when _held is { } held:
                _draft = With(_history[_now], held with { Bounds = Resized(held, dx, dy) });
                break;
            // Its note may have been closed or answered since the press.
            case Gesture.Loop when _loop is { } loop && loop[^1] != at:
                loop.Add(Clamp(at));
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
            // A click on empty paper only puts the selection down. A note still open keeps its circle.
            if (_loop is { } loop && IsLoop(loop)) closed = true;
            else _loop = _earlier;
        }
        else if (_draft is { } draft && Commit(draft))
        {
            if (_gesture == Gesture.Turn) Turns++;
            else if (_gesture == Gesture.Move) Moves++;
            else Resizes++;
        }
        (_press, _draft, _held, _gesture, Guides) = (null, null, null, Gesture.None, []);
        Changed?.Invoke();
        if (closed) Circled?.Invoke();
    }

    /// <summary>Drops a gesture that has not ended. A loop already closed stays.</summary>
    public void Cancel()
    {
        if (_gesture == Gesture.Loop) _loop = _earlier;
        (_press, _draft, _held, _gesture, Guides) = (null, null, null, Gesture.None, []);
    }

    /// <summary>Back to the circle of a note that stays open.</summary>
    public void Circle(IReadOnlyList<PixelPoint> loop)
    {
        _loop = loop.Count > 0 ? [.. loop] : null;
        Changed?.Invoke();
    }

    /// <summary>The note it belonged to was closed or sent.</summary>
    public void ForgetLoop()
    {
        (_loop, _earlier) = (null, null);
        Changed?.Invoke();
    }

    private PixelPoint Clamp(PixelPoint at) => new(Math.Clamp(at.X, 0, Width - 1), Math.Clamp(at.Y, 0, Height - 1));

    private bool IsLoop(IReadOnlyList<PixelPoint> loop)
    {
        var area = BoundsOf(loop);
        return area.Width >= 12 * Unit && area.Height >= 12 * Unit;
    }

    // ---- Moving and resizing

    /// <summary>The page at the last step with these moved.</summary>
    private Mockup Shift(IReadOnlySet<string> ids, int dx, int dy)
    {
        var page = _history[_now];
        var moving = page.Elements.Where(e => ids.Contains(e.Id)).ToArray();
        // Use one displacement for the whole group, always measured from the start of the drag.
        foreach (var e in moving)
        {
            var center = e.Bounds.Center;
            dx = Math.Clamp(dx, Math.Min(0, -center.X), Math.Max(0, Width - 1 - center.X));
            dy = Math.Clamp(dy, Math.Min(0, -center.Y), Math.Max(0, Height - 1 - center.Y));
        }
        return With(page, moving.ToDictionary(e => e.Id, e => e with { Bounds = e.Bounds with { X = e.Bounds.X + dx, Y = e.Bounds.Y + dy } }));
    }

    private PixelRect Moved(MockupElement held, int dx, int dy)
    {
        var b = held.Bounds;
        var moved = b with { X = b.X + dx, Y = b.Y + dy };
        var (snapX, guideX) = Snap([moved.X, moved.X + moved.Width / 2, moved.X + moved.Width], held.Id, vertical: true);
        var (snapY, guideY) = Snap([moved.Y, moved.Y + moved.Height / 2, moved.Y + moved.Height], held.Id, vertical: false);
        Guides = [.. new[] { guideX, guideY }.OfType<Guide>()];
        return OnPicture(moved with { X = moved.X + snapX, Y = moved.Y + snapY });
    }

    // Its middle always stays on the picture, so nothing can get lost.
    private PixelRect OnPicture(PixelRect moved) => moved with
    {
        X = Math.Clamp(moved.X, -moved.Width / 2, Width - 1 - moved.Width / 2),
        Y = Math.Clamp(moved.Y, -moved.Height / 2, Height - 1 - moved.Height / 2),
    };

    private PixelRect Resized(MockupElement held, int dx, int dy)
    {
        var b = held.Bounds;
        if (held.Angle != 0) return ResizedTurned(held, dx, dy);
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

    /// <summary>A turned element grows along its own sides, and the side across from the one held stays where it is on the page.</summary>
    private PixelRect ResizedTurned(MockupElement held, int dx, int dy)
    {
        var b = held.Bounds;
        double a = held.Angle * Math.PI / 180, x = dx * Math.Cos(a) + dy * Math.Sin(a), y = -dx * Math.Sin(a) + dy * Math.Cos(a);
        double left = b.X, top = b.Y, right = b.X + b.Width, bottom = b.Y + b.Height;
        if (_edges.HasFlag(Edges.Left)) left = Math.Min(left + x, right - Smallest);
        if (_edges.HasFlag(Edges.Right)) right = Math.Max(right + x, left + Smallest);
        if (_edges.HasFlag(Edges.Top)) top = Math.Min(top + y, bottom - Smallest);
        if (_edges.HasFlag(Edges.Bottom)) bottom = Math.Max(bottom + y, top + Smallest);
        Guides = [];
        var (mx, my) = Middle(b);
        double ox = (left + right) / 2 - mx, oy = (top + bottom) / 2 - my;
        double cx = mx + ox * Math.Cos(a) - oy * Math.Sin(a), cy = my + ox * Math.Sin(a) + oy * Math.Cos(a);
        return new((int)Math.Round(cx - (right - left) / 2), (int)Math.Round(cy - (bottom - top) / 2), (int)Math.Round(right - left), (int)Math.Round(bottom - top));
    }

    /// <summary>The smallest shift that puts one of <paramref name="lines"/> on an edge or middle of another element, within a few units.</summary>
    private (int Shift, Guide? Guide) Snap(int[] lines, string except, bool vertical)
    {
        var reach = 6 * Unit;
        (int Shift, Guide? Guide) best = (0, null);
        var bestDistance = double.MaxValue;
        // What moves along is no line to snap to.
        var along = _gesture == Gesture.Move && State.IsLive ? _dragged : [];
        foreach (var other in State.Elements)
        {
            if (other.Id == except || along.Contains(other.Id) || IsBackground(other)) continue;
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
        var key = "nudge " + string.Join(' ', Selection);
        if (key != _mergeKey || CanRedo) _nudged = Family(Selection);
        var b = element.Bounds;
        var to = OnPicture(b with { X = b.X + dx, Y = b.Y + dy });
        if (Commit(Shift(_nudged, to.X - b.X, to.Y - b.Y), key)) Moves++;
        Changed?.Invoke();
    }

    public void Select(string? id)
    {
        _also.Clear();
        Selected = Find(id)?.Id;
        Changed?.Invoke();
    }

    /// <summary>Puts one more into the selection, or takes it out of it.</summary>
    public void Toggle(string id)
    {
        if (Find(id) is null) return;
        if (Selected is null) Selected = id;
        else if (Selected == id)
        {
            Selected = _also.FirstOrDefault();
            if (_also.Count > 0) _also.RemoveAt(0);
        }
        else if (!_also.Remove(id)) _also.Add(id);
        Changed?.Invoke();
    }

    // ---- A live page

    /// <summary>What a colour goes to: the ground of a box or button, the letters of words. Pictures have none.</summary>
    public static bool IsInk(MockupElement e) => e.Kind is MockupKind.Text or MockupKind.Title or MockupKind.Icon or MockupKind.Line;

    public void Recolour(string hex)
    {
        if (_press is not null || MockupArt.Parse(hex) is not { } colour) return;
        var changed = new Dictionary<string, MockupElement>();
        foreach (var e in Selection.Select(Find).OfType<MockupElement>().Where(e => e.Kind != MockupKind.Image))
        {
            if (IsInk(e)) changed[e.Id] = e with { TextHex = hex };
            // Words that would drown in the new ground turn dark or light with it.
            else
            {
                changed[e.Id] = e with { FillHex = hex, TextHex = Seen(e.TextHex) };
                foreach (var on in State.Elements.Where(o => IsInk(o) && !changed.ContainsKey(o.Id)))
                    if (State.Elements.Where(p => p.Kind != MockupKind.Image && LiveTree.Holds(p.Bounds, on.Bounds)).MinBy(p => LivePage.Area(p.Bounds))?.Id == e.Id && Seen(on.TextHex) != on.TextHex)
                        changed[on.Id] = on with { TextHex = Seen(on.TextHex) };
            }
        }
        string? Seen(string? ink) => MockupArt.Parse(ink) is { } c && Contrast(c, colour) < 3 ? Pixels.Hex(MockupArt.Readable(colour)) : ink;
        if (changed.Count == 0) return;
        if (Commit(With(State, changed))) Recolours++;
        Changed?.Invoke();
    }

    private static double Contrast(System.Windows.Media.Color a, System.Windows.Media.Color b)
    {
        static double Light(System.Windows.Media.Color c)
        {
            static double Linear(byte v) => v / 255.0 <= .04045 ? v / 255.0 / 12.92 : Math.Pow((v / 255.0 + .055) / 1.055, 2.4);
            return .2126 * Linear(c.R) + .7152 * Linear(c.G) + .0722 * Linear(c.B);
        }
        double x = Light(a), y = Light(b);
        return (Math.Max(x, y) + .05) / (Math.Min(x, y) + .05);
    }

    /// <summary>Takes the selection, and what lies on it, off the page.</summary>
    public void Remove()
    {
        if (_press is not null || Selected is null) return;
        var gone = Family(Selection);
        // With only one group left, its new position is a move in its own right.
        MockupArrangement? Remaining(MockupArrangement a)
        {
            if (!a.Ids.Any(gone.Contains)) return a;
            var groups = a.Groups.Select(g => g.Where(id => !gone.Contains(id)).ToArray()).Where(g => g.Length > 0).ToArray();
            if (groups.Length < 2) return null;
            var keep = Enumerable.Range(0, a.Ids.Count).Where(i => !gone.Contains(a.Ids[i])).ToArray();
            return a with
            {
                Groups = groups,
                Ids = [.. keep.Select(i => a.Ids[i])],
                Was = [.. keep.Where(i => i < a.Was.Count).Select(i => a.Was[i])],
                Put = [.. keep.Where(i => i < a.Put.Count).Select(i => a.Put[i])],
            };
        }
        var arranged = State.Arranged.Select(Remaining).OfType<MockupArrangement>().ToArray();
        if (Commit(State with { Elements = [.. State.Elements.Where(e => !gone.Contains(e.Id))], Arranged = arranged })) Removals++;
        Select(null);
    }

    /// <summary>What a switch between a row and a column would arrange: the things selected, or those lying directly on the one selected.</summary>
    private (IReadOnlyList<IReadOnlyList<MockupElement>> Things, bool IsRow)? Group()
    {
        if (!State.IsLive || Selected is null) return null;
        var chosen = Selection.Select(Find).OfType<MockupElement>().ToList();
        // One thing selected twice over: a card and something on it.
        chosen = [.. chosen.Where(e => !chosen.Any(p => LiveTree.Holds(p.Bounds, e.Bounds)))];
        if (chosen.Count == 1)
        {
            var on = On(chosen[0]).ToList();
            chosen = [.. on.Where(e => !on.Any(p => LiveTree.Holds(p.Bounds, e.Bounds)))];
        }
        if (chosen.Count < 2) return null;
        if (Switched(chosen) is { } switched) return ([.. chosen.Select(e => new[] { e })], !switched.IsColumn);
        var across = Clumps(chosen, e => (e.Bounds.X, e.Bounds.X + e.Bounds.Width));
        if (across.Count > 1) return (across, true);
        var down = Clumps(chosen, e => (e.Bounds.Y, e.Bounds.Y + e.Bounds.Height));
        return down.Count > 1 ? (down, false) : null;
    }

    private MockupArrangement? Switched(IEnumerable<MockupElement> things) => State.Arranged.FirstOrDefault(a => a.Ids.ToHashSet().SetEquals(things.Select(e => e.Id)));

    /// <summary>Things that overlap along one direction belong together, such as a picture with its words under it.</summary>
    private static List<IReadOnlyList<MockupElement>> Clumps(IEnumerable<MockupElement> things, Func<MockupElement, (int From, int To)> span)
    {
        var clumps = new List<IReadOnlyList<MockupElement>>();
        var end = int.MinValue;
        foreach (var e in things.OrderBy(e => span(e).From))
        {
            if (span(e).From >= end) clumps.Add([e]);
            else clumps[^1] = [.. clumps[^1], e];
            end = Math.Max(end, span(e).To);
        }
        return clumps;
    }

    /// <summary>True when the selection is a row that can become a column, false for a column that can become a row, null for neither.</summary>
    public bool? IsRow => Group()?.IsRow;

    /// <summary>Puts a row one under another, or a column side by side, with the same space between as before.</summary>
    public void Arrange()
    {
        if (_press is not null || Group() is not { } group) return;
        var (things, isRow) = group;
        var boxes = things.Select(t => Union(t.Select(e => e.Bounds))).ToArray();
        var before = Union(boxes);
        int[] gaps = [.. boxes.Skip(1).Zip(boxes, (b, a) => isRow ? b.X - a.X - a.Width : b.Y - a.Y - a.Height).Order()];
        var gap = Math.Max(0, gaps[gaps.Length / 2]);
        var back = Switched(things.SelectMany(t => t));
        var was = back is null ? default : Union(back.Was);
        var moved = new Dictionary<string, MockupElement>();
        int x = before.X, y = before.Y;
        for (var i = 0; i < things.Count; i++)
        {
            if (back is not null)
            {
                var old = back.Was[back.Ids.ToList().IndexOf(things[i][0].Id)];
                (x, y) = (before.X + old.X - was.X, before.Y + old.Y - was.Y);
            }
            int dx = x - boxes[i].X, dy = y - boxes[i].Y;
            foreach (var id in Family(things[i].Select(e => e.Id)))
                if (Find(id) is { } e) moved[id] = e with { Bounds = e.Bounds with { X = e.Bounds.X + dx, Y = e.Bounds.Y + dy } };
            boxes[i] = boxes[i] with { X = x, Y = y };
            if (isRow) y += boxes[i].Height + gap;
            else x += boxes[i].Width + gap;
        }
        var after = Union(boxes);
        // The panel they lie on keeps the same room around them.
        if (Selection.Count == 1 && Find(Selected) is { } panel)
            moved[panel.Id] = panel with { Bounds = panel.Bounds with { Width = Math.Max(Smallest, panel.Bounds.Width + after.Width - before.Width), Height = Math.Max(Smallest, panel.Bounds.Height + after.Height - before.Height) } };
        MockupElement[] all = [.. things.SelectMany(t => t)];
        var arranged = With(State, moved);
        // One switched again no longer stands as it was told before. Switched back is as if never switched, also when only some of them are.
        var ids = all.Select(e => e.Id).ToHashSet();
        MockupArrangement[] others = [.. State.Arranged.Where(a => !a.Ids.Any(ids.Contains))];
        var isBack = back is not null || others.Length < State.Arranged.Count && LiveCheck.IsArranged([.. things.Select(t => Union(t.Select(e => Tree.Before(e.Id)!.Bounds)))], isRow);
        if (Commit(arranged with { Arranged = isBack ? others : [.. others, new([.. all.Select(e => e.Id)], isRow, [.. all.Select(e => e.Bounds)]) { Groups = [.. things.Select(t => t.Select(e => e.Id).ToArray())], Put = Homes() }] })) Arranges++;
        Changed?.Invoke();

        PixelPoint[] Homes()
        {
            var now = arranged.Elements.ToDictionary(e => e.Id);
            return [.. all.Select(e => Tree.Along(e.Id, now) is var (dx, dy) && now[e.Id].Bounds is var b ? new PixelPoint(b.X - dx, b.Y - dy) : default)];
        }
    }

    internal static PixelRect Union(IEnumerable<PixelRect> boxes)
    {
        int left = boxes.Min(b => b.X), top = boxes.Min(b => b.Y);
        return new(left, top, boxes.Max(b => b.X + b.Width) - left, boxes.Max(b => b.Y + b.Height) - top);
    }

    public void AddNote(MockupNote note)
    {
        Commit(State with { Notes = [.. State.Notes, note] });
        _mergeKey = null;
        Changed?.Invoke();
    }

    public void RemoveNote(MockupNote note)
    {
        Commit(State with { Notes = [.. State.Notes.Where(n => !ReferenceEquals(n, note))] });
        _mergeKey = null;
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
    public IReadOnlyList<string> FocusIds() => FocusIds(_loop ?? []);

    public IReadOnlyList<string> FocusIds(IReadOnlyList<PixelPoint> loop)
    {
        if (loop.Count < 3) return [];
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

using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Island;
using Fuse.Overlay.Sounds;
using Fuse.Overlay.Windows;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The one window that holds whichever panel is open. It covers all the room on its side of Tia and the paper sits against her,
/// so text can grow without the window moving. The empty part is fully transparent and lets clicks through.
/// </summary>
internal sealed class PanelHost : IDisposable
{
    /// <summary>For shadows, tails, tape and slips that stick out of the paper.</summary>
    public const double Margin = 24;

    private readonly IStage _stage;
    private readonly ScreenLayer _layer;
    private readonly ISurface _surface;
    private readonly Grid _root = new();
    private readonly IslandBacking _backing = new();
    private PixelRect? _keepClear;
    private IDisposable? _keys, _clicks;
    private CordEnd? _ending;

    public PanelHost(IStage stage, ScreenLayer layer)
    {
        (_stage, _layer) = (stage, layer);
        _surface = stage.Create(_root, SurfaceLayer.Panel);
        _surface.Deactivated += () => _root.Dispatcher.BeginInvoke(() =>
        {
            // Files are dragged in from Explorer, so going there must not close the box they are meant for.
            if (Current is { ClosesOnOutsideClick: true } panel && !_surface.IsActive && !(panel.AllowDrop && _stage.IsExplorerInFront)) panel.Closed?.Invoke();
        });
        // With Alt+F4 the window is gone already; the panel in it ends as with Esc, or the island would go on holding its shape.
        _surface.PutAway += () =>
        {
            if (Current is not { } panel) return;
            panel.Escape();
            // One that Esc does not close, such as an installation under way, comes back.
            if (Current == panel) Place();
        };
        layer.TiaMoved += Follow;
        stage.DisplayChanged += Place;
    }

    public PanelView? Current { get; private set; }
    /// <summary>A panel is about to show: whatever else hangs on the island, such as the menu, makes way for it.</summary>
    public event Action? PanelShowing;
    /// <summary>Holds every panel, for whoever listens to what happens in them.</summary>
    internal UIElement Root => _root;
    public PanelPlace Placed { get; private set; }

    /// <summary>What the panel should not cover: the circled region or the thing being pointed at. Screen pixels.</summary>
    public PixelRect? KeepClear
    {
        get => _keepClear;
        set
        {
            if (value == _keepClear) return;
            _keepClear = value;
            Follow();
        }
    }

    /// <summary>The wait on the open panel ends this way when the next panel takes its place.</summary>
    public void EndCord(CordEnd end) => _ending = end;

    /// <summary>The last moment of the wait, laid over the panel that replaced it while it plays.</summary>
    public CordEnding? Ending { get; private set; }

    public void Show(PanelView? panel, bool takeFocus = false)
    {
        var ending = _ending;
        _ending = null;
        if (panel == Current) return;
        if (panel is not null) PanelShowing?.Invoke();
        var lastBurn = ending is { } end && panel is not null && _stage.MotionEnabled && Current?.Cord is { } cord ? Where(cord, end) : null;
        Ending = null;
        var isSameKind = panel is not null && Current?.Kind == panel.Kind;
        var hadFocus = _root.IsKeyboardFocusWithin;
        Current = panel;
        _root.Children.Clear();
        _keys?.Dispose();
        _clicks?.Dispose();
        (_keys, _clicks) = (null, null);
        _layer.HasPanel = panel is not null;
        if (panel?.Kind != PanelKind.Island) _layer.Island.Show(_layer.IsGlowing ? IslandState.Menu : IslandState.Idle, quiet: _layer.IsGlowing);
        if (panel is null)
        {
            _surface.Hide();
            return;
        }
        if (panel.Kind == PanelKind.Island) _root.Children.Add(_backing);
        _root.Children.Add(panel);
        _opening = panel.Kind == PanelKind.Island;
        // Shown again later, it must not be told twice.
        panel.SizeChanged -= Resized;
        if (panel.Kind == PanelKind.Island) panel.SizeChanged += Resized;
        _surface.KeepsAppInFront = panel.BorrowedKeys is not null;
        if (panel.BorrowedKeys is { } keys)
        {
            _surface.ReleaseFocus();
            _keys = _stage.WatchKeys([.. keys.Keys], key => keys[key]());
            if (panel.ClosesOnOutsideClick) _clicks = _stage.WatchClicksElsewhere(() => panel.Closed?.Invoke());
        }
        Follow();
        if (lastBurn is { } last) Explode(last);
        if (takeFocus) _surface.Activate();
        if (takeFocus || hadFocus) FocusFor(panel, takeFocus).Focus();
        // On the island every new panel waits for the shape, even after another island panel.
        if (_stage.MotionEnabled && (!isSameKind || panel.Kind == PanelKind.Island)) panel.PlayOpening(panel.Kind == PanelKind.Island ? _layer.Island.ContentDelay : default);
        panel.Opened?.Invoke(_stage.MotionEnabled);
    }

    /// <summary>Where the bomb is on the screen, before its panel goes.</summary>
    private (CordEnd End, Point Bomb, double Burnt)? Where(FuseCord cord, CordEnd end)
    {
        // On the island the cord is a fuse along the bottom edge, and it ends where its spark is.
        var edge = Current?.Children.OfType<EdgeFuse>().FirstOrDefault(e => e.Cord == cord);
        if (edge is null && !cord.IsDescendantOf(_root)) return null;
        var scale = _layer.Monitor.Scale;
        var local = edge is not null ? edge.TransformToAncestor(_root).Transform(edge.SparkPoint) : cord.TransformToAncestor(_root).Transform(FuseCord.BombCenter);
        var at = _surface.Bounds;
        return (end, new(at.X + local.X * scale, at.Y + local.Y * scale), cord.Burnt());
    }

    /// <summary>Over the new panel, at the bomb's place on the screen, kept inside the window so it is seen.</summary>
    private void Explode((CordEnd End, Point Bomb, double Burnt) last)
    {
        var scale = _layer.Monitor.Scale;
        var at = _surface.Bounds;
        var ending = new CordEnding(last.End, last.Burnt) { HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top };
        double x = (last.Bomb.X - at.X) / scale - CordEnding.Bomb.X, y = (last.Bomb.Y - at.Y) / scale - CordEnding.Bomb.Y;
        x = Math.Clamp(x, 0, Math.Max(0, at.Width / scale - ending.Width));
        y = Math.Clamp(y, 0, Math.Max(0, at.Height / scale - ending.Height));
        ending.Margin = new(x, y, 0, 0);
        ending.Ended += () =>
        {
            if (Ending == ending) Ending = null;
        };
        _root.Children.Add(ending);
        Ending = ending;
    }

    /// <summary>Keys still being typed for the old panel must not press a button on the new one, so then the paper itself gets them.</summary>
    internal static UIElement FocusFor(PanelView panel, bool openedOnPurpose) => openedOnPurpose ? panel.FirstFocus ?? panel : panel;

    /// <summary>The user is done here; the app they came from gets the keyboard back.</summary>
    public void ReleaseFocus() => _surface.ReleaseFocus();

    private void Follow()
    {
        // Out of the way while she flies or is dragged, then beside her again.
        _root.Visibility = _layer.IsTravelling ? Visibility.Hidden : Visibility.Visible;
        if (!_layer.IsTravelling) Place();
    }

    /// <summary>The island under a panel keeps its shape; a panel that gets wider is centred again.</summary>
    private void Resized(object sender, SizeChangedEventArgs e)
    {
        if (sender != Current || Current is not { } panel) return;
        // On a side edge the shape is centred along the way it grows, so its place changes with its height too.
        if (e.WidthChanged || _layer.Island.Edge.IsSide()) Place();
        else Hold(panel.Held?.Invoke(e.NewSize) ?? e.NewSize);
    }

    private void Place()
    {
        if (Current is not { } panel) return;
        var monitor = _layer.Monitor;
        panel.MaxHeight = double.PositiveInfinity;
        panel.MinHeight = panel.LeastHeight;
        panel.Margin = default;
        panel.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var size = new Size(panel.DesiredSize.Width, Math.Max(panel.DesiredSize.Height, panel.ExpectedHeight));
        if (panel.Kind == PanelKind.Island)
        {
            PlaceOnIsland(panel, panel.DesiredSize, monitor);
            return;
        }
        Placed = Placement.Panel(_layer.TiaBody, size, monitor, KeepClear, centred: true);
        var (bounds, side, tiaOnLeft, room) = Placed;
        // Beside her the paper hangs from its top edge and may grow to the bottom of the screen.
        if (side == PanelSide.Beside) room = monitor.Work.Y + monitor.Work.Height - bounds.Y;
        var top = side == PanelSide.Above ? bounds.Y + bounds.Height - room : bounds.Y;
        panel.SetSide(side, tiaOnLeft);
        panel.MaxHeight = Math.Max(1, room / monitor.Scale);
        // Hung from Tia, a paper that shrinks would drop its top, and the tab the pointer was going to with it.
        if (panel.KeepsTop && side == PanelSide.Above) panel.MinHeight = panel.MaxHeight = Math.Max(1, bounds.Height / monitor.Scale);
        panel.VerticalAlignment = side == PanelSide.Above ? VerticalAlignment.Bottom : VerticalAlignment.Top;
        panel.HorizontalAlignment = tiaOnLeft == (side != PanelSide.Beside) || side == PanelSide.Beside && tiaOnLeft ? HorizontalAlignment.Left : HorizontalAlignment.Right;
        panel.Margin = new(Margin);
        var pad = Placement.Px(Margin, monitor);
        _surface.Show(new(bounds.X - pad, top - pad, bounds.Width + pad * 2, room + pad * 2));
    }

    /// <summary>Lies over the island, which takes its shape: out of the island's edge, centred on it as far as the screen goes.</summary>
    private void PlaceOnIsland(PanelView panel, Size size, MonitorArea monitor)
    {
        var edge = _layer.Island.Edge;
        var island = _layer.TiaBody;
        int pad = Placement.Px(Margin, monitor), end = Placement.Px(IslandView.EdgeEnd, monitor);
        var work = monitor.Work;
        var room = edge switch
        {
            ScreenEdge.Bottom => island.Y + island.Height - work.Y - pad,
            ScreenEdge.Left or ScreenEdge.Right => work.Height - 2 * end,
            _ => work.Y + work.Height - island.Y - pad,
        };
        panel.MaxHeight = Math.Max(1, room / monitor.Scale);
        var whole = new Size(size.Width, Math.Min(size.Height, panel.MaxHeight));
        var shape = panel.Held?.Invoke(whole) ?? whole;
        var tail = Tail(whole, shape);
        var held = _layer.RectFor(shape, tail);
        // The part the island does not take hangs below it, or on the bottom edge stands on it.
        var height = Math.Min((int)Math.Ceiling(size.Height * monitor.Scale), room);
        var top = edge == ScreenEdge.Bottom ? held.Y + held.Height - height : held.Y;
        Placed = new(new(held.X, top, held.Width, height), edge == ScreenEdge.Bottom ? PanelSide.Above : PanelSide.Below, true, room);
        panel.SetSide(PanelSide.Beside, true);
        panel.HorizontalAlignment = HorizontalAlignment.Left;
        panel.VerticalAlignment = edge == ScreenEdge.Bottom ? VerticalAlignment.Bottom : VerticalAlignment.Top;
        var start = edge.IsSide() ? work.Y : top;
        panel.Margin = edge.IsSide() ? new(Margin, Margin + (top - start) / monitor.Scale, Margin, 0) : new(Margin);
        (_backing.Edge, _backing.Margin, _backing.VerticalAlignment) = (edge, panel.Margin, panel.VerticalAlignment);
        _surface.Show(edge switch
        {
            ScreenEdge.Bottom => new(held.X - pad, held.Y + held.Height - room - pad, held.Width + pad * 2, room + pad * 2),
            ScreenEdge.Left or ScreenEdge.Right => new(held.X - pad, start - pad, held.Width + pad * 2, work.Height + pad * 2),
            _ => new(held.X - pad, top - pad, held.Width + pad * 2, room + pad * 2),
        });
        // Only a panel just shown is an opening; placed again, it is the same panel moving or growing.
        var moment = _opening ? panel.Opening : (UiMoment?)null;
        _opening = false;
        Hold(panel.Held?.Invoke(whole) ?? whole, moment, tail);
    }

    private double Tail(Size whole, Size held) => _layer.Island.Edge.IsSide() ? Math.Max(0, whole.Height - held.Height) : 0;

    /// <summary>The island takes this shape, and the panel's window backs all of it.</summary>
    private void Hold(Size shape, UiMoment? moment = null, double tail = 0)
    {
        (_backing.Width, _backing.Height) = (shape.Width, shape.Height);
        _layer.Island.Hold(shape, moment, tail);
    }

    private bool _opening;

    public void Dispose()
    {
        _layer.TiaMoved -= Follow;
        _stage.DisplayChanged -= Place;
        _keys?.Dispose();
        _clicks?.Dispose();
        _surface.Dispose();
    }
}

/// <summary>
/// The island's shape under a panel, in the panel's own window. The black the user sees is the island's, in the window below, and
/// Windows gives a click to the first window that is not fully see-through at that point: without this, only the letters would be the
/// panel's, and a click between them the island's. It stays out of the panel's fade, so clicks are the panel's from the start.
/// </summary>
internal sealed class IslandBacking : FrameworkElement
{
    /// <summary>The least that Windows takes for something there; nobody can see it.</summary>
    private static readonly Brush Barely = Ink.Solid(Color.FromArgb(1, 0, 0, 0));
    /// <summary>A little wider all round, for the island's own smoothed edge.</summary>
    private static readonly Pen Around = Ink.Pen(Barely, 3);

    public ScreenEdge Edge
    {
        get;
        set
        {
            if (value == field) return;
            field = value;
            InvalidateVisual();
        }
    }

    public IslandBacking()
    {
        Margin = new(PanelHost.Margin);
        HorizontalAlignment = HorizontalAlignment.Left;
        VerticalAlignment = VerticalAlignment.Top;
    }

    protected override void OnRender(DrawingContext dc) => dc.DrawGeometry(Barely, Around, Notch.Outline(ActualWidth, ActualHeight, Edge));
}

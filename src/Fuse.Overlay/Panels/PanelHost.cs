using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Fuse.Contracts;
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
        layer.TiaMoved += Follow;
        stage.DisplayChanged += Place;
    }

    public PanelView? Current { get; private set; }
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
        if (panel is null)
        {
            _surface.Hide();
            return;
        }
        _root.Children.Add(panel);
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
        if (_stage.MotionEnabled && !isSameKind) panel.PlayOpening();
    }

    /// <summary>Where the bomb is on the screen, before its panel goes.</summary>
    private (CordEnd End, Point Bomb, double Burnt)? Where(FuseCord cord, CordEnd end)
    {
        if (!cord.IsDescendantOf(_root)) return null;
        var scale = _layer.Monitor.Scale;
        var local = cord.TransformToAncestor(_root).Transform(FuseCord.BombCenter);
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

    private void Place()
    {
        if (Current is not { } panel) return;
        var monitor = _layer.Monitor;
        panel.MaxHeight = double.PositiveInfinity;
        panel.MinHeight = 0;
        panel.Margin = default;
        panel.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var size = new Size(panel.DesiredSize.Width, Math.Max(panel.DesiredSize.Height, panel.ExpectedHeight));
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

    public void Dispose()
    {
        _layer.TiaMoved -= Follow;
        _stage.DisplayChanged -= Place;
        _keys?.Dispose();
        _clicks?.Dispose();
        _surface.Dispose();
    }
}

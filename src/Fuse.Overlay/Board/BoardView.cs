using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Board;

/// <summary>The frozen screenshot over the whole monitor, and the pointer and keys on it.</summary>
internal sealed class BoardView : Canvas
{
    private readonly BoardEditor _editor;
    private readonly Screenshot _screenshot;
    private readonly Layers _layers = new();
    private readonly MatrixTransform _toUnits = new();
    private readonly Action<int, PixelRect> _fill;
    private readonly Border? _fillBox;
    private readonly PaperButton? _fillButton;
    private MonitorArea _monitor;
    private IReadOnlyList<Patch>? _drawnPatches;
    private (TextBox Box, Border Paper, Note? Old, PixelPoint At)? _writing;

    /// <param name="fill">Asks for a generated filling of a hole, given as its piece and its place on the board. Null when that is not possible.</param>
    public BoardView(BoardEditor editor, Screenshot screenshot, MonitorArea monitor, Action<int, PixelRect>? fill)
    {
        (_editor, _screenshot, _monitor, _fill) = (editor, screenshot, monitor, fill ?? ((_, _) => { }));
        Background = Ink.Iron;
        Focusable = true;
        FocusVisualStyle = null;
        Resources = Paper.NewTheme();
        System.Windows.Documents.TextElement.SetFontFamily(this, Ink.Body);
        System.Windows.Documents.TextElement.SetForeground(this, Ink.Iron);
        System.Windows.Automation.AutomationProperties.SetName(this, Words.Get("BoardHint"));
        _layers.Root.Transform = _toUnits;
        Children.Add(_layers);
        if (fill is not null)
        {
            _fillButton = new PaperButton(ButtonLook.Quiet, Words.Get("BoardFill"), () =>
            {
                if (_editor.Hole is { } hole) _fill(hole.Piece, OnBoard(hole.Layer, hole.Home));
            }).Id("BoardFill");
            Paper.SetSlip(_fillButton, SlipKind.None);
            _fillBox = new Border { Child = _fillButton, Background = Ink.Paper, BorderBrush = Ink.Iron, BorderThickness = new(2), CornerRadius = new(9), Padding = new(6, 0, 6, 0), Cursor = Cursors.Hand };
            // A press here is not a press on the picture.
            _fillBox.MouseLeftButtonDown += (_, e) => e.Handled = true;
            Children.Add(_fillBox);
        }
        _editor.Changed += Draw;
        Place(monitor);
    }

    internal BoardEditor Editor => _editor;

    /// <summary>How the board is being looked at. Anything but normal covers the work, so a press there goes back to normal.</summary>
    public FreshView FreshView { get; private set; }

    /// <summary>A press on the board ended a fresh view.</summary>
    public event Action? FreshViewEnded;

    public void ShowFreshView(FreshView view)
    {
        FreshView = view;
        DrawView();
        // The selection frame belongs to the work, not to a picture of it.
        _layers.Over.Opacity = view == FreshView.Normal ? 1 : 0;
        PlaceFill();
    }

    /// <summary>The area with everything on it, made into a picture and shown the chosen way, exactly over the area.</summary>
    private void DrawView()
    {
        using var dc = _layers.View.RenderOpen();
        if (FreshView == FreshView.Normal) return;
        var (state, art, area) = (_editor.State, _editor.Art, _editor.Region);
        var visual = new DrawingVisual();
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.HighQuality);
        using (var picture = visual.RenderOpen())
        {
            picture.PushTransform(new TranslateTransform(-area.X, -area.Y));
            art.DrawBase(picture, state);
            art.DrawItems(picture, state.Items);
        }
        var image = new System.Windows.Media.Imaging.RenderTargetBitmap(Math.Max(1, area.Width), Math.Max(1, area.Height), 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        dc.DrawImage(FreshEyes.Apply(image, FreshView), BoardArt.ToRect(area));
    }

    /// <summary>The window has moved to, or is now drawn at, another scale.</summary>
    public void Place(MonitorArea monitor)
    {
        _monitor = monitor;
        var bounds = _screenshot.ScreenBounds;
        double sx = (double)bounds.Width / _screenshot.Width / monitor.Scale, sy = (double)bounds.Height / _screenshot.Height / monitor.Scale;
        _toUnits.Matrix = new(sx, 0, 0, sy, (bounds.X - monitor.Bounds.X) / monitor.Scale, (bounds.Y - monitor.Bounds.Y) / monitor.Scale);
        Draw();
    }

    internal PixelPoint ToImage(Point units)
    {
        var inverse = _toUnits.Matrix;
        inverse.Invert();
        var p = inverse.Transform(units);
        return new(Math.Clamp((int)Math.Floor(p.X), 0, _screenshot.Width - 1), Math.Clamp((int)Math.Floor(p.Y), 0, _screenshot.Height - 1));
    }

    private static PixelRect OnBoard(Piece? layer, PixelRect home) => home with { X = home.X + (layer?.Dx ?? 0), Y = home.Y + (layer?.Dy ?? 0) };

    // ---- Drawing

    private void Draw()
    {
        var state = _editor.State;
        var art = _editor.Art;
        // The picture is by far the largest thing here, so it is drawn again only when a hole changes.
        if (!ReferenceEquals(_drawnPatches, state.Patches))
        {
            _drawnPatches = state.Patches;
            using var dc = _layers.Base.RenderOpen();
            art.DrawBase(dc, state);
            dc.DrawGeometry(Ink.Shade, null, new CombinedGeometry(GeometryCombineMode.Exclude, new RectangleGeometry(new Rect(0, 0, art.Width, art.Height)), new RectangleGeometry(BoardArt.ToRect(_editor.Region))));
        }
        using (var dc = _layers.Items.RenderOpen()) art.DrawItems(dc, state.Items.Where(i => i.Id != _writing?.Old?.Id));
        // Undo and the keys still change the work under a fresh view.
        if (FreshView != FreshView.Normal) DrawView();
        using (var dc = _layers.Over.RenderOpen())
        {
            if (_editor.Hover != _editor.Selected && _editor.BoundsOf(_editor.Hover) is { } hover) Frame(dc, hover, dashed: false);
            if (_editor.BoundsOf(_editor.Selected) is { } selected) Frame(dc, selected, dashed: true);
            if (_editor.Marquee is { } marquee) Frame(dc, BoardArt.ToRect(marquee), dashed: true);
        }
        Cursor = _editor.Tool switch
        {
            BoardTool.Text => Cursors.IBeam,
            BoardTool.Select when !_editor.Hover.IsNone => Cursors.SizeAll,
            _ => Cursors.Cross,
        };
        PlaceFill();
    }

    private void Frame(DrawingContext dc, Rect place, bool dashed)
    {
        var u = _editor.Art.Unit;
        place.Inflate(3 * u, 3 * u);
        dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Iron, (dashed ? 5 : 3.5) * u), place, 4 * u, 4 * u);
        dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, (dashed ? 2.5 : 1.5) * u, PenLineCap.Flat, dashed ? new DashStyle([3, 2], 0) : null), place, 4 * u, 4 * u);
    }

    private void PlaceFill()
    {
        if (_fillBox is null) return;
        // A fresh view covers the hole it belongs to.
        if (_editor.Hole is not { } hole || FreshView != FreshView.Normal)
        {
            _fillBox.Visibility = Visibility.Collapsed;
            return;
        }
        _fillBox.Visibility = Visibility.Visible;
        _fillBox.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var size = _fillBox.DesiredSize;
        var place = Rect.Transform(BoardArt.ToRect(OnBoard(hole.Layer, hole.Home)), _toUnits.Value);
        double width = _monitor.Bounds.Width / _monitor.Scale, height = _monitor.Bounds.Height / _monitor.Scale;
        // Under the hole, or above it at the bottom of the screen.
        var y = place.Bottom + 10 + size.Height <= height - 60 ? place.Bottom + 10 : Math.Max(10, place.Top - 10 - size.Height);
        SetLeft(_fillBox, Math.Clamp(place.Left, 10, Math.Max(10, width - size.Width - 10)));
        SetTop(_fillBox, y);
    }

    public void ShowFilling(bool busy)
    {
        if (_fillButton is null) return;
        _fillButton.Text = Words.Get(busy ? "BoardFilling" : "BoardFill");
        _fillButton.IsEnabled = !busy;
        PlaceFill();
    }

    // ---- Pointer

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonDown(e);
        if (FreshView != FreshView.Normal)
        {
            e.Handled = true;
            ShowFreshView(FreshView.Normal);
            FreshViewEnded?.Invoke();
            return;
        }
        var at = ToImage(e.GetPosition(this));
        FinishWriting();
        Focus();
        e.Handled = true;
        if (_editor.Tool == BoardTool.Text || _editor.Tool == BoardTool.Select && e.ClickCount == 2 && _editor.NoteAt(at) is not null)
        {
            StartWriting(at);
            return;
        }
        CaptureMouse();
        _editor.Press(at);
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        var at = ToImage(e.GetPosition(this));
        if (IsMouseCaptured) _editor.Drag(at);
        else _editor.Point(at);
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonUp(e);
        if (!IsMouseCaptured) return;
        _editor.Release();
        ReleaseMouseCapture();
    }

    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        base.OnLostMouseCapture(e);
        // Taken away, for example by Alt+Tab in the middle of a drag: what is done so far counts. After an ordinary release nothing is left to do.
        _editor.Release();
    }

    // ---- Notes

    internal void StartWriting(PixelPoint at)
    {
        var old = _editor.NoteAt(at);
        at = old?.At ?? at;
        // Typed in units at the size it will have on the picture.
        var box = new TextBox { Text = old?.Text ?? "", MaxLength = 300, AcceptsReturn = true, Width = BoardArt.NoteWidth, FontWeight = FontWeights.SemiBold }.Id("BoardNote");
        var paper = new Border { Child = Paper.Input(box, Words.Get("BoardNote"), BoardArt.NoteFont), Background = Ink.Paper, BorderBrush = Ink.Iron, BorderThickness = new(2), Padding = new(8, 0, 8, 4) };
        paper.MouseLeftButtonDown += (_, e) => e.Handled = true;
        var place = _toUnits.Value.Transform(new Point(at.X, at.Y));
        double width = _monitor.Bounds.Width / _monitor.Scale, height = _monitor.Bounds.Height / _monitor.Scale;
        SetLeft(paper, Math.Clamp(place.X, 0, Math.Max(0, width - BoardArt.NoteWidth - 20)));
        SetTop(paper, Math.Clamp(place.Y, 0, Math.Max(0, height - 60)));
        box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter && !Keyboard.Modifiers.HasFlag(ModifierKeys.Shift)) FinishWriting();
            else if (e.Key == Key.Escape) StopWriting();
            else return;
            e.Handled = true;
            Focus();
        };
        Children.Add(paper);
        _writing = (box, paper, old, at);
        Draw();
        box.Focus();
        box.SelectAll();
    }

    internal TextBox? Writing => _writing?.Box;

    /// <summary>Keeps what has been typed.</summary>
    public void FinishWriting()
    {
        if (_writing is not { } w) return;
        StopWriting();
        _editor.Write(w.Old, w.At, w.Box.Text);
    }

    private void StopWriting()
    {
        if (_writing is not { } w) return;
        _writing = null;
        Children.Remove(w.Paper);
        Draw();
    }

    /// <summary>Keys that work wherever the focus is, on the picture or in the panel.</summary>
    public bool OnSharedKey(Key key, ModifierKeys modifiers)
    {
        if (_writing is not null) return false;
        switch (key)
        {
            case Key.Z when modifiers == ModifierKeys.Control:
                _editor.Undo();
                return true;
            case Key.Y when modifiers == ModifierKeys.Control:
            case Key.Z when modifiers == (ModifierKeys.Control | ModifierKeys.Shift):
                _editor.Redo();
                return true;
            case Key.Delete:
                _editor.Delete();
                return true;
            default:
                return false;
        }
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        if (e.Handled || _writing is not null || _fillButton is { IsKeyboardFocused: true }) return;
        var step = Keyboard.Modifiers.HasFlag(ModifierKeys.Shift) ? 10 : 2;
        (int X, int Y)? move = e.Key switch { Key.Left => (-step, 0), Key.Right => (step, 0), Key.Up => (0, -step), Key.Down => (0, step), _ => null };
        if (move is { } m)
        {
            _editor.Nudge(m.X, m.Y);
            e.Handled = true;
        }
        else e.Handled = OnSharedKey(e.Key, Keyboard.Modifiers);
    }

    /// <summary>Three drawings on top of each other, so a drag does not redraw the screenshot.</summary>
    private sealed class Layers : FrameworkElement
    {
        public readonly ContainerVisual Root = new();
        public readonly DrawingVisual Base = new(), Items = new(), View = new(), Over = new();

        public Layers()
        {
            foreach (var visual in new[] { Base, Items, View, Over }) Root.Children.Add(visual);
            RenderOptions.SetBitmapScalingMode(Root, BitmapScalingMode.HighQuality);
            AddVisualChild(Root);
            IsHitTestVisible = false;
        }

        protected override int VisualChildrenCount => 1;
        protected override Visual GetVisualChild(int index) => Root;
    }
}

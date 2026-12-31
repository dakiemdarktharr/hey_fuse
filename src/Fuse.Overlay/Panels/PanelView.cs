using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>Each job has its own piece of paper. <see cref="Island"/> has none: the island takes its shape underneath.</summary>
internal enum PanelKind { Scrap, Bubble, Sheet, Notebook, Ticket, Tray, Slab, Island }

/// <summary>One piece of paper with its content. It has no title; the name is only for screen readers.</summary>
internal sealed class PanelView : Grid
{
    private readonly PaperShape? _shape;
    private readonly Vector _cast;
    private readonly ScrollViewer _scroll;
    private Tail? _tail;

    /// <param name="closed">Adds a close button. Also what Esc does.</param>
    /// <param name="islandPadding">On the island, room around the content other than the usual: Tia's column on the left and the close button's on the right.</param>
    public PanelView(PanelKind kind, string name, UIElement content, Action? closed = null, bool showClose = true, Thickness? islandPadding = null)
    {
        Kind = kind;
        Closed = closed;
        (_shape, _cast, var padding, var width) = kind switch
        {
            PanelKind.Scrap => ((PaperShape?)PaperShape.Scrap, new Vector(3, 5), new Thickness(18, 16, 18, 16), 300.0),
            PanelKind.Bubble => (PaperShape.Bubble, new(3, 4), new(20, 8, 16, 8), double.NaN),
            PanelKind.Sheet => (PaperShape.Sheet, new(2, 4), new(20, 30, 20, 16), 300),
            PanelKind.Notebook => (PaperShape.Card, new(4, 6), new(16, 24, 16, 18), 300),
            PanelKind.Ticket => (PaperShape.Ticket, new(4, 5), new(18, 20, 18, 30), 280),
            PanelKind.Tray => (PaperShape.Tray, new(4, 6), new(16, 18, 16, 18), 290),
            PanelKind.Slab => (PaperShape.Slab, new(5, 6), new(20, 20, 20, 18), 270),
            PanelKind.Island => (null, default, new(Island.IslandView.TiaRoom, 6, closed is not null && showClose ? 42 : 16, 6), double.NaN),
            _ => (null, default, default, double.NaN),
        };
        if (kind == PanelKind.Island && islandPadding is { } room) padding = room;
        Width = width;
        MaxWidth = kind == PanelKind.Island ? 450 : 340;
        // Clicks between the words stay with the panel instead of falling through to the island.
        if (kind == PanelKind.Island) Background = Brushes.Transparent;
        var light = kind is PanelKind.Slab or PanelKind.Island;
        Resources = Paper.NewTheme();
        AutomationProperties.SetName(this, name);
        Focusable = true;
        FocusVisualStyle = null;
        KeyboardNavigation.SetIsTabStop(this, false);
        KeyboardNavigation.SetTabNavigation(this, KeyboardNavigationMode.Cycle);
        TextElement.SetForeground(this, Ink.Iron);
        TextElement.SetFontFamily(this, Ink.Body);
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Ideal);

        var hasClose = closed is not null && showClose;
        _scroll = new ScrollViewer
        {
            // Room for a crooked piece, a shadow or a focus ring, which the scroll area would otherwise cut off.
            Content = new Border { Child = content, Padding = new(8) }, Margin = new(padding.Left - 8, padding.Top - 8, padding.Right - 8, padding.Bottom - 8),
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false,
        };
        TextElement.SetForeground(_scroll, light ? Ink.Paper : Ink.Iron);
        Children.Add(_scroll);
        if (hasClose)
        {
            // Same center as the rounded corner.
            var close = new PaperButton(ButtonLook.Close, Words.Get("Close"), closed!) { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = kind == PanelKind.Island ? new(0, 9, 10, 0) : new(0, 11, 11, 0) }.Id("Close");
            TextElement.SetForeground(close, light ? Ink.Paper : Ink.Iron);
            Children.Add(close);
        }
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Key.Escape || closed is null) return;
            e.Handled = true;
            Escape();
        };
    }

    /// <summary>What Esc does on it.</summary>
    public void Escape()
    {
        if (Closed is null) return;
        BeforeEscape?.Invoke();
        (Escaped ?? Closed)();
    }

    /// <summary>Never lower than this, however little is on it.</summary>
    public double LeastHeight { get; init; }

    public PanelKind Kind { get; }
    public Action? Closed { get; }
    /// <summary>Receives the keyboard when the panel opens on purpose, such as the text box.</summary>
    public UIElement? FirstFocus { get; init; }
    /// <summary>Opening it and clicking in it leave the user's app in front. Its keys are borrowed while it is open.</summary>
    public IReadOnlyDictionary<Key, Action>? BorrowedKeys { get; init; }
    /// <summary>It says Esc stops the wait, so while it is on the screen Esc does that from any app, as its Stop button does.</summary>
    public bool StopsOnEscape { get; init; }
    /// <summary>Clicking anywhere else closes it.</summary>
    public bool ClosesOnOutsideClick { get; init; }
    /// <summary>The wait burning on this panel, if it shows one.</summary>
    public FuseCord? Cord { get; init; }
    /// <summary>Esc does this instead of closing. A click on Tia then leaves the panel open too, because closing would lose work.</summary>
    public Action? Escaped { get; init; }
    /// <summary>Runs when Esc closes the panel, before it closes, so Esc can mean more than any other way of closing.</summary>
    public Action? BeforeEscape { get; init; }
    /// <summary>Text still to come; room is kept for it so the panel does not change sides while it grows.</summary>
    public double ExpectedHeight { get; init; }

    /// <summary>On the island: the moment the island takes this panel's shape, for its sound.</summary>
    public Fuse.Overlay.Sounds.UiMoment Opening { get; init; } = Fuse.Overlay.Sounds.UiMoment.PanelOpened;
    /// <summary>On the island, the part of the panel's size the island takes; what hangs below draws itself. Null: all of it.</summary>
    public Func<Size, Size>? Held { get; init; }
    /// <summary>Shown on the screen, with motion or without.</summary>
    public Action<bool>? Opened { get; init; }

    /// <summary>Its top stays where it opened while its content changes, as tabs do: above Tia the paper keeps its height and scrolls.</summary>
    public bool KeepsTop { get; init; }

    public IReadOnlyList<Slip> Slips { get; private set; } = [];
    private Dictionary<FrameworkElement, Slip> _placed = [], _kept = [];

    /// <summary>The pieces now on the paper stay as they lie while others are added.</summary>
    public void KeepSlips()
    {
        _kept = _placed;
        // A piece added where there already was room changes no size, so nothing else would ask for it to be put down.
        InvalidateArrange();
    }

    /// <summary>Other content: every piece is put down anew.</summary>
    public void NewSlips() => _kept = [];

    public void SetSide(PanelSide side, bool tiaOnLeft)
    {
        Tail? tail = side == PanelSide.Beside ? null : new Tail(side == PanelSide.Above, tiaOnLeft);
        if (tail == _tail) return;
        _tail = tail;
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (_shape is not { } shape) return;
        double w = ActualWidth, h = ActualHeight;
        var isBubble = shape is PaperShape.Bubble or PaperShape.Scrap;
        var paper = Hand.CutGeometry(shape, w, h, Kind.ToString(), isBubble ? _tail : null);
        dc.PushTransform(new TranslateTransform(_cast.X, _cast.Y));
        dc.DrawGeometry(Kind == PanelKind.Slab ? Ink.Orange : Ink.Iron, null, paper);
        dc.Pop();
        dc.DrawGeometry(Kind switch { PanelKind.Slab => Ink.Iron, PanelKind.Tray => Ink.Tray, _ => Ink.Paper }, Ink.Pen(Ink.Iron, Kind == PanelKind.Sheet ? 1.5 : 2), paper);
        if (Kind == PanelKind.Sheet)
            Smudge.Large.Draw(dc, "tape", new Rect(w * .33, -13, 90, 28), VisualTreeHelper.GetDpi(this).DpiScaleX, d =>
            {
                d.PushTransform(new RotateTransform(-3.4, w * .33 + 43, 0));
                d.DrawRectangle(Ink.Orange, null, new Rect(w * .33, -11, 86, 23));
            });
        if (Kind == PanelKind.Notebook)
            for (var i = 0; i < 7; i++)
            {
                var (angle, x, y) = i switch { 2 => (-12.0, 0.0, 1.0), 5 => (-4, 2, -1), _ => (-8, 0, 0) };
                var left = 42 + x + i * (w - 42 - 46 - 7) / 6;
                dc.PushTransform(new RotateTransform(angle, left + 3.5, y - .5));
                dc.DrawRoundedRectangle(Ink.Ring, Ink.Pen(Ink.Iron, 2), new Rect(left + 1, y - 9, 5, 17), 2.5, 2.5);
                dc.Pop();
            }
    }

    protected override Size ArrangeOverride(Size size)
    {
        var pieces = new List<FrameworkElement>();
        Collect(this);
        // How crooked a piece lies depends on its size, so everything above a new one has to be laid out now and not after this.
        foreach (var piece in pieces.Where(p => !p.IsArrangeValid))
            for (var above = VisualTreeHelper.GetParent(piece); above is not null && above != this; above = VisualTreeHelper.GetParent(above))
                (above as UIElement)?.InvalidateArrange();
        var arranged = base.ArrangeOverride(size);
        var loose = pieces.Where(p => !_kept.ContainsKey(p)).ToArray();
        _placed = loose.Zip(Hand.Slips(Kind.ToString(), [.. loose.Select(p => (Paper.GetSlip(p), p.RenderSize))])).ToDictionary(p => p.First, p => p.Second);
        foreach (var piece in pieces) _placed.TryAdd(piece, _kept.GetValueOrDefault(piece));
        Slips = [.. pieces.Select(p => _placed[p])];
        for (var i = 0; i < pieces.Count; i++)
        {
            var matrix = Slips[i].Around(pieces[i].RenderSize.Width / 2, pieces[i].RenderSize.Height / 2);
            if (pieces[i].RenderTransform.Value != matrix) pieces[i].RenderTransform = new MatrixTransform(matrix);
        }
        return arranged;

        void Collect(DependencyObject from)
        {
            for (var i = 0; i < VisualTreeHelper.GetChildrenCount(from); i++)
            {
                var child = VisualTreeHelper.GetChild(from, i);
                if (child is FrameworkElement { Visibility: Visibility.Visible } e && Paper.GetSlip(e) != SlipKind.None) pieces.Add(e);
                else Collect(child);
            }
        }
    }

    /// <summary>
    /// Unfolds from Tia's side. On the island nothing shows while the shape moves: after <paramref name="islandMoving"/> the words
    /// come in from a blur.
    /// </summary>
    public void PlayOpening(TimeSpan islandMoving = default)
    {
        if (Kind == PanelKind.Island)
        {
            RenderTransform = null;
            var fade = Island.IslandMove.FadeIn;
            var whole = islandMoving + fade;
            BeginAnimation(OpacityProperty, new DoubleAnimationUsingKeyFrames
            {
                Duration = whole,
                KeyFrames =
                {
                    new DiscreteDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.Zero)),
                    new DiscreteDoubleKeyFrame(0, KeyTime.FromTimeSpan(islandMoving)),
                    new SplineDoubleKeyFrame(1, KeyTime.FromTimeSpan(whole), Island.IslandView.Rest),
                },
            });
            var blur = new System.Windows.Media.Effects.BlurEffect { Radius = 0, RenderingBias = System.Windows.Media.Effects.RenderingBias.Performance };
            Effect = blur;
            var sharpen = new DoubleAnimationUsingKeyFrames
            {
                Duration = whole,
                KeyFrames =
                {
                    new DiscreteDoubleKeyFrame(Island.IslandMove.Blur, KeyTime.FromTimeSpan(TimeSpan.Zero)),
                    new DiscreteDoubleKeyFrame(Island.IslandMove.Blur, KeyTime.FromTimeSpan(islandMoving)),
                    new LinearDoubleKeyFrame(0, KeyTime.FromTimeSpan(whole)),
                },
            };
            // Sharp again, the blur is taken off so it costs nothing while the panel stays.
            sharpen.Completed += (_, _) => Effect = null;
            blur.BeginAnimation(System.Windows.Media.Effects.BlurEffect.RadiusProperty, sharpen);
            return;
        }
        RenderTransformOrigin = new(_tail is { Left: true } ? .08 : .92, _tail is { Below: false } ? 0 : 1);
        var scale = new ScaleTransform();
        var turn = new RotateTransform();
        RenderTransform = new TransformGroup { Children = { scale, turn } };
        var spring = new BackEase { Amplitude = .4, EasingMode = EasingMode.EaseOut };
        DoubleAnimation From(double from, double to) => new(from, to, TimeSpan.FromMilliseconds(300)) { EasingFunction = spring };
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, From(.92, 1));
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, From(.92, 1));
        turn.BeginAnimation(RotateTransform.AngleProperty, From(4, 0));
        BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(140)));
    }

    public void ScrollToEnd()
    {
        // Follows new text only for someone who is already at the end.
        if (_scroll.VerticalOffset >= _scroll.ScrollableHeight - 2) _scroll.ScrollToEnd();
    }
}

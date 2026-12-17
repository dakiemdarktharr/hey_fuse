using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>An eye. Each press shows the work another way, and names the way while it is not the normal one.</summary>
internal sealed class FreshEyesButton : Button
{
    private static readonly Geometry Eye = Geometry.Parse("M2,12C5,6.5 19,6.5 22,12C19,17.5 5,17.5 2,12ZM12,9A3,3 0 1 1 12,15A3,3 0 1 1 12,9");
    private FreshView _view;

    public FreshEyesButton()
    {
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        VerticalAlignment = VerticalAlignment.Center;
        Name();
        Click += (_, _) => View = FreshEyes.Next(_view);
    }

    public FreshView View
    {
        get => _view;
        set
        {
            if (value == _view) return;
            _view = value;
            Name();
            InvalidateMeasure();
            InvalidateVisual();
            Changed?.Invoke(value);
        }
    }

    public event Action<FreshView>? Changed;

    private new void Name()
    {
        AutomationProperties.SetName(this, Words.Get("FreshEyes"));
        AutomationProperties.SetItemStatus(this, Words.Get("View" + _view));
        ToolTip = Words.Get("FreshEyes");
    }

    private FormattedText? Label => _view == FreshView.Normal ? null : Paper.Format(this, Words.Get("View" + _view), 12, Ink.Iron, FontWeights.Bold);

    protected override Size MeasureOverride(Size constraint) => new(30 + (Label is { } l ? l.Width + 6 : 0), 30);

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        if (_view != FreshView.Normal || IsMouseOver)
            dc.DrawGeometry(_view == FreshView.Normal ? null : Ink.Orange, Ink.Pen(_view == FreshView.Normal ? Foreground : Ink.Iron, 1.6), Hand.CutGeometry(PaperShape.Pill, w, h, "eyes"));
        else dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, w, h));
        dc.PushTransform(new TranslateTransform(4, 3));
        dc.DrawGeometry(null, Ink.Pen(_view == FreshView.Normal ? Foreground : Ink.Iron, 2), Eye);
        dc.Pop();
        if (Label is { } label) dc.DrawText(label, new Point(30, (h - label.Height) / 2));
        if (IsKeyboardFocused) dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, 2), new Rect(-3, -3, w + 6, h + 6), 9, 9);
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsMouseOverProperty || e.Property == IsKeyboardFocusedProperty || e.Property == ForegroundProperty) InvalidateVisual();
    }
}

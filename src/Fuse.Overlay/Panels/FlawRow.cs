using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// One flaw: its number shows how bad it is, pointing at it or tapping it shows only its place on the screen and why it matters,
/// and the mark on the right keeps it out of the fix.
/// </summary>
internal sealed class FlawRow : Grid
{
    private readonly SeverityDab _dab;
    private readonly TextBlock _text, _why;
    private readonly IncludeMark _include;
    private bool _isPointedAt, _isPinned;

    public FlawRow(int number, DesignFlaw flaw)
    {
        (Number, Flaw) = (number, flaw);
        Background = Brushes.Transparent;
        ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        ColumnDefinitions.Add(new());
        ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        _dab = new(number, flaw.Severity) { VerticalAlignment = VerticalAlignment.Top };
        _text = Paper.Text(Sentence(flaw.Title) + " " + Sentence(flaw.Fix), SlipKind.None);
        _why = Paper.Text(Sentence(flaw.Why), SlipKind.None, 12.5);
        _why.Foreground = Ink.Solid(Ink.Mix(Ink.IronColor, Ink.PaperColor, .78));
        _why.Margin = new(0, 2, 0, 0);
        _why.Visibility = Visibility.Collapsed;
        var words = new StackPanel { Margin = new(12, 3, 6, 0), Children = { _text, _why } };
        _include = new(number) { VerticalAlignment = VerticalAlignment.Top, Margin = new(0, 4, 0, 0) };
        _include.Checked += (_, _) => Skip();
        _include.Unchecked += (_, _) => Skip();
        // Pointing at the mark is pointing at its flaw.
        _include.IsKeyboardFocusedChanged += (_, _) => Refresh();
        SetColumn(words, 1);
        SetColumn(_include, 2);
        Children.Add(_dab);
        Children.Add(words);
        Children.Add(_include);
        AutomationProperties.SetName(this, flaw.Title);
        this.Id("Flaw" + number);
        AutomationProperties.SetItemStatus(this, Words.Get("Severity" + flaw.Severity));
        Paper.SetSlip(this, SlipKind.Any);
    }

    public int Number { get; }
    public DesignFlaw Flaw { get; private set; }

    /// <summary>The flaw without its explanation, which may arrive later.</summary>
    public static DesignFlaw Bare(DesignFlaw flaw) => flaw with { Why = "", Principle = "" };

    /// <summary>The same flaw, explained now: only the why line changes, the mark and the pointer stay.</summary>
    public void Explain(DesignFlaw flaw)
    {
        if (Bare(flaw) != Bare(Flaw)) throw new ArgumentException("Only the explanation of a flaw can change in place.", nameof(flaw));
        if (flaw == Flaw) return;
        Flaw = flaw;
        Paper.SetText(_why, Sentence(flaw.Why));
        Refresh();
    }
    public bool IsSkipped => _include.IsChecked != true;

    /// <summary>Pointed at, tapped, or its mark has the keyboard: only this flaw is marked on the screen.</summary>
    public bool IsActive => _isPointedAt || _isPinned || _include.IsKeyboardFocused;

    public event Action? SkipChanged;
    public event Action? ActiveChanged;
    /// <summary>Tapped to stay marked while the pointer goes elsewhere.</summary>
    public event Action? Pinned;

    /// <summary>A tap on another row moves the pin there.</summary>
    public void Unpin()
    {
        if (!_isPinned) return;
        _isPinned = false;
        Refresh();
    }

    protected override void OnMouseEnter(MouseEventArgs e)
    {
        base.OnMouseEnter(e);
        _isPointedAt = true;
        Refresh();
    }

    protected override void OnMouseLeave(MouseEventArgs e)
    {
        base.OnMouseLeave(e);
        _isPointedAt = false;
        Refresh();
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonUp(e);
        if (e.Handled) return;
        _isPinned = !_isPinned;
        Refresh();
        if (_isPinned) Pinned?.Invoke();
    }

    private bool _wasActive;

    private void Skip()
    {
        Refresh();
        SkipChanged?.Invoke();
    }

    private void Refresh()
    {
        _why.Visibility = IsActive && Flaw.Why.Trim().Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        var opacity = IsSkipped ? .4 : 1;
        _dab.Opacity = _text.Opacity = opacity;
        _text.TextDecorations = IsSkipped ? TextDecorations.Strikethrough : null;
        if (IsActive == _wasActive) return;
        _wasActive = IsActive;
        ActiveChanged?.Invoke();
    }

    private static string Sentence(string text) => text.Trim() is var t && t.Length > 0 && !".!?…".Contains(t[^1]) ? t + "." : t;

    /// <summary>Ticked: this flaw is fixed with the others. Not ticked: it is left as it is.</summary>
    private sealed class IncludeMark : CheckBox
    {
        public IncludeMark(int number)
        {
            OverridesDefaultStyle = true;
            FocusVisualStyle = null;
            Cursor = Cursors.Hand;
            IsChecked = true;
            AutomationProperties.SetName(this, Words.Get("IncludeFlaw", number));
            this.Id("Flaw" + number + "Include");
        }

        protected override Size MeasureOverride(Size constraint) => new(26, 26);

        protected override void OnRender(DrawingContext dc)
        {
            dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
            dc.PushTransform(new TranslateTransform(3, 3));
            dc.DrawGeometry(null, Ink.Pen(Ink.Iron, IsMouseOver ? 2.4 : 1.8), Hand.CutGeometry(PaperShape.Square, 20, 20, "include"));
            if (IsChecked == true) dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 2.6), Paper.Tick);
            dc.Pop();
            if (IsKeyboardFocused) dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, 2), new Rect(-1, -1, 28, 28), 6, 6);
        }

        protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
        {
            base.OnPropertyChanged(e);
            if (e.Property == IsCheckedProperty || e.Property == IsKeyboardFocusedProperty || e.Property == IsMouseOverProperty) InvalidateVisual();
        }

        // Its own click, so the row under it does not take it as a tap.
        protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
        {
            base.OnMouseLeftButtonUp(e);
            e.Handled = true;
        }
    }
}

/// <summary>
/// The flaw's number, painted by how bad it is: critical is a solid dab with a heavy rim, major a solid dab, minor only an outline.
/// Fill and rim both change, so it reads without color too.
/// </summary>
internal sealed class SeverityDab(int number, FlawSeverity severity) : FrameworkElement
{
    protected override Size MeasureOverride(Size availableSize) => new(30, 30);

    protected override void OnRender(DrawingContext dc)
    {
        var dpi = VisualTreeHelper.GetDpi(this).DpiScaleX;
        var shape = number % 2 == 0 ? Hand.CutGeometry(PaperShape.Round, 28, 28, "dab") : new EllipseGeometry(new Rect(1, 1, 28, 28));
        switch (severity)
        {
            case FlawSeverity.Critical:
                Smudge.Large.Draw(dc, "dab " + number % 2, new Rect(1, 1, 28, 28), dpi, d => d.DrawGeometry(Ink.Orange, null, shape));
                dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 2.6), shape);
                break;
            case FlawSeverity.Major:
                Smudge.Large.Draw(dc, "dab " + number % 2, new Rect(1, 1, 28, 28), dpi, d => d.DrawGeometry(Ink.Orange, null, shape));
                break;
            default:
                dc.DrawGeometry(null, Ink.Pen(Ink.Orange, 2.4), new EllipseGeometry(new Point(15, 15), 11, 11));
                break;
        }
        var text = Paper.Format(this, number.ToString(CultureInfo.InvariantCulture), severity == FlawSeverity.Minor ? 12.5 : 14, Ink.Iron, FontWeights.Black, Ink.Display);
        dc.DrawText(text, new Point((30 - text.Width) / 2, (30 - text.Height) / 2));
    }
}

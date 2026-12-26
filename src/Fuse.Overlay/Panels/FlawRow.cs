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
/// One flaw on the island: its number shows how bad it is, pointing at it or tapping it shows only its place on the screen and why it matters,
/// and the mark on the right keeps it out of the fix. A flaw the user may keep, after arguing for it, is dimmed and tagged instead.
/// </summary>
internal sealed class FlawRow : Grid
{
    private readonly SeverityDab _dab;
    private readonly TextBlock _text, _why;
    private readonly IncludeMark _include;
    private readonly Border _kept;
    private bool _isPointedAt, _isPinned, _isKept;

    public FlawRow(int number, DesignFlaw flaw)
    {
        (Number, Flaw) = (number, flaw);
        Background = Brushes.Transparent;
        ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        ColumnDefinitions.Add(new());
        ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        _dab = new(number, flaw.Severity);
        _text = Paper.Text(Sentence(flaw.Title) + " " + Sentence(flaw.Fix), SlipKind.None, 13);
        _why = Paper.Text(Sentence(flaw.Why), SlipKind.None, 12);
        _why.Foreground = Ink.Soft;
        _why.Margin = new(0, 2, 0, 0);
        _why.Visibility = Visibility.Collapsed;
        var words = new StackPanel { Margin = new(10, 10, 6, 9), Children = { _text, _why } };
        _include = new(number) { VerticalAlignment = VerticalAlignment.Top, Margin = new(0, 9, 0, 0) };
        _kept = new Border
        {
            BorderBrush = Ink.Soft, BorderThickness = new(1.5), CornerRadius = new(6), Padding = new(7, 1, 7, 2), VerticalAlignment = VerticalAlignment.Top, Margin = new(0, 11, 2, 0),
            Child = new TextBlock { Text = Words.Get("FlawKept"), FontSize = 11, FontWeight = FontWeights.Bold, Foreground = Ink.Soft },
            Visibility = Visibility.Collapsed,
        }.Id("Flaw" + number + "Kept");
        SetColumn(_kept, 2);
        Children.Add(_kept);
        _include.Checked += (_, _) => Skip();
        _include.Unchecked += (_, _) => Skip();
        // Pointing at the mark is pointing at its flaw.
        _include.IsKeyboardFocusedChanged += (_, _) => Refresh();
        SetColumn(words, 1);
        SetColumn(_include, 2);
        Children.Add(new Border { Child = _dab, VerticalAlignment = VerticalAlignment.Top, Margin = new(0, 7, 0, 0) });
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

    /// <summary>The user argued for it and Fuse agreed: it stays as it is, out of the fix, dimmed and tagged.</summary>
    public bool IsKept
    {
        get => _isKept;
        set
        {
            if (value == _isKept) return;
            _isKept = value;
            _dab.IsKept = value;
            _kept.Visibility = value ? Visibility.Visible : Visibility.Collapsed;
            _include.Visibility = value ? Visibility.Collapsed : Visibility.Visible;
            AutomationProperties.SetItemStatus(this, value ? Words.Get("FlawKept") : Words.Get("Severity" + Flaw.Severity));
            Skip();
        }
    }

    /// <summary>Goes into the fix: ticked and not kept.</summary>
    public bool IsIncluded => !IsSkipped && !IsKept;

    // The seam above each row, as in the prototype.
    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);
        dc.DrawRectangle(Ink.Seam, null, new Rect(0, 0, ActualWidth, 1));
    }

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
        _dab.Opacity = _text.Opacity = IsKept ? .45 : IsSkipped ? .4 : 1;
        _why.Opacity = IsKept ? .45 : 1;
        _text.TextDecorations = IsSkipped && !IsKept ? TextDecorations.Strikethrough : null;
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
            dc.DrawGeometry(null, Ink.Pen(Foreground, IsMouseOver ? 2.4 : 1.8), Hand.CutGeometry(PaperShape.Square, 20, 20, "include"));
            if (IsChecked == true) dc.DrawGeometry(null, Ink.Pen(Foreground, 2.6), Paper.Tick);
            dc.Pop();
            if (IsKeyboardFocused) dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, 2), new Rect(-1, -1, 28, 28), 6, 6);
        }

        protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
        {
            base.OnPropertyChanged(e);
            if (e.Property == IsCheckedProperty || e.Property == IsKeyboardFocusedProperty || e.Property == IsMouseOverProperty || e.Property == ForegroundProperty) InvalidateVisual();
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
    private bool _isKept;

    /// <summary>Kept as it is: a grey dab with a paper number, whatever its severity.</summary>
    public bool IsKept
    {
        get => _isKept;
        set
        {
            _isKept = value;
            InvalidateVisual();
        }
    }

    /// <summary>Dark on its orange dab. A minor flaw has only an outline, so its number takes the ink of the place it stands on: iron on the black island cannot be read.</summary>
    internal Brush NumberInk => severity == FlawSeverity.Minor ? System.Windows.Documents.TextElement.GetForeground(this) : Ink.Iron;

    protected override Size MeasureOverride(Size availableSize) => new(30, 30);

    protected override void OnRender(DrawingContext dc)
    {
        var dpi = VisualTreeHelper.GetDpi(this).DpiScaleX;
        var shape = number % 2 == 0 ? Hand.CutGeometry(PaperShape.Round, 28, 28, "dab") : new EllipseGeometry(new Rect(1, 1, 28, 28));
        if (IsKept)
        {
            dc.DrawGeometry(Ink.Edge, null, shape);
            var kept = Paper.Format(this, number.ToString(CultureInfo.InvariantCulture), 14, Ink.Paper, FontWeights.Black, Ink.Display);
            dc.DrawText(kept, new Point((30 - kept.Width) / 2, (30 - kept.Height) / 2));
            return;
        }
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
        var text = Paper.Format(this, number.ToString(CultureInfo.InvariantCulture), severity == FlawSeverity.Minor ? 12.5 : 14, NumberInk, FontWeights.Black, Ink.Display);
        dc.DrawText(text, new Point((30 - text.Width) / 2, (30 - text.Height) / 2));
    }
}

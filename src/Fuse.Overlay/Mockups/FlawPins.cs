using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>
/// A flaw from the review, pinned where it was found: its number in the same dab as in the review's list.
/// Pointing at it or clicking it opens its note; a flaw ticked done fades and shows a tick instead.
/// Pins are notes on the editor only, never part of the page or of its picture.
/// </summary>
internal sealed class FlawPin : ButtonBase
{
    public const double Size = 30;
    private readonly Grid _face;
    private readonly TextBlock _tick;

    /// <param name="note">The user's own note, which the pin then stands for instead of a flaw.</param>
    public FlawPin(int number, DesignFlaw flaw, MockupNote? note = null)
    {
        Note = note;
        (Number, Flaw) = (number, flaw);
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Background = Brushes.Transparent;
        Template = new ControlTemplate(typeof(FlawPin)) { VisualTree = new FrameworkElementFactory(typeof(ContentPresenter)) };
        Cursor = Cursors.Hand;
        _tick = new TextBlock { Text = "✓", FontSize = 17, FontWeight = FontWeights.Black, Foreground = Ink.Iron, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Visibility = Visibility.Collapsed };
        _face = new Grid { Width = Size, Height = Size, Children = { new SeverityDab(number, flaw.Severity), _tick } };
        System.Windows.Documents.TextElement.SetForeground(_face, Ink.Iron);
        Content = _face;
        AutomationProperties.SetName(this, flaw.Title);
        AutomationProperties.SetItemStatus(this, Words.Get("Severity" + flaw.Severity));
        this.Id("Pin" + number);
    }

    public int Number { get; }
    public DesignFlaw Flaw { get; }
    public MockupNote? Note { get; }

    /// <summary>The user says this one is fixed.</summary>
    public bool IsDone
    {
        get => _tick.Visibility == Visibility.Visible;
        set
        {
            _tick.Visibility = value ? Visibility.Visible : Visibility.Collapsed;
            // The number stays readable under the tick, faded.
            _face.Children[0].Opacity = value ? .35 : 1;
            AutomationProperties.SetItemStatus(this, value ? Words.Get("PinDone") : Words.Get("Severity" + Flaw.Severity));
        }
    }

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);
        // A ring while it has the keyboard, so Tab through the pins shows where it is.
        if (IsKeyboardFocused) dc.DrawEllipse(null, Ink.Pen(Ink.Iron, 2, PenLineCap.Flat, new DashStyle([2, 2], 0)), new Point(Size / 2, Size / 2), Size / 2 + 3, Size / 2 + 3);
    }

    protected override void OnIsKeyboardFocusedChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnIsKeyboardFocusedChanged(e);
        InvalidateVisual();
    }
}

/// <summary>What a pin says: the flaw, what to do, why, and a tick for done.</summary>
internal sealed class PinNote : Border
{
    public const double NoteWidth = 280;
    private readonly TextBlock _title, _fix, _why;
    private readonly PaperButton _remove;

    /// <param name="remove">Takes the user's own note away.</param>
    public PinNote(Action<bool> done, Action<MockupNote> remove)
    {
        _remove = new PaperButton(ButtonLook.Quiet, Words.Get("LiveRemove"), () =>
        {
            if (Pin?.Note is { } note) remove(note);
        }) { Margin = new(0, 4, 0, 0), Visibility = Visibility.Collapsed }.Id("RemoveNote");
        Background = Ink.Paper;
        BorderBrush = Ink.Iron;
        BorderThickness = new(2);
        CornerRadius = new(10, 4, 12, 6);
        Padding = new(12, 8, 12, 10);
        Width = NoteWidth;
        _title = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 14, FontWeight = FontWeights.Bold };
        // New words of the user's can be long, and the brief has them whole.
        _fix = new TextBlock { TextWrapping = TextWrapping.Wrap, TextTrimming = TextTrimming.CharacterEllipsis, MaxHeight = 180, FontSize = 13, Margin = new(0, 4, 0, 0) };
        _why = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 12.5, Margin = new(0, 4, 0, 0), Foreground = Ink.Solid(Ink.Mix(Ink.IronColor, Ink.PaperColor, .78)) };
        Done = new CheckBox { Content = Words.Get("PinDone"), Margin = new(0, 8, 0, 0) }.Id("PinDone");
        Done.Checked += (_, _) => done(true);
        Done.Unchecked += (_, _) => done(false);
        Child = new StackPanel { Children = { _title, _fix, _why, Done, _remove } };
        Visibility = Visibility.Collapsed;
        // A press here is not a press on the page.
        MouseLeftButtonDown += (_, e) => e.Handled = true;
        this.Id("PinNote");
    }

    public CheckBox Done { get; }
    public FlawPin? Pin { get; private set; }

    public void Show(FlawPin pin)
    {
        Pin = pin;
        _title.Text = pin.Number + ". " + pin.Flaw.Title.Trim();
        _fix.Text = pin.Flaw.Fix.Trim();
        _why.Text = pin.Flaw.Why.Trim();
        _why.Visibility = _why.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        Done.IsChecked = pin.IsDone;
        _fix.Visibility = _fix.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        (Done.Visibility, _remove.Visibility) = pin.Note is null ? (Visibility.Visible, Visibility.Collapsed) : (Visibility.Collapsed, Visibility.Visible);
        Visibility = Visibility.Visible;
    }

    public void Hide()
    {
        Pin = null;
        Visibility = Visibility.Collapsed;
    }

    internal IEnumerable<string> Lines => new[] { _title, _fix, _why }.Where(t => t.Visibility == Visibility.Visible).Select(t => t.Text);
}

using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The area after the change, in the same place as before it, so the eye sees only what moved.
/// Held down with the pointer or Space, it shows the area before; let go, after again.
/// </summary>
internal sealed class FlipPicture : FrameworkElement
{
    public const double MostWidth = 440, MostHeight = 300;
    private readonly ImageSource _before, _after;
    private readonly Size _size;

    public FlipPicture(ImageSource before, ImageSource after)
    {
        (_before, _after) = (before, after);
        // Both drawn in the same box, so a crop of another size cannot shift what is compared.
        var scale = Math.Min(1, Math.Min(MostWidth / after.Width, MostHeight / after.Height));
        _size = new(after.Width * scale, after.Height * scale);
        Focusable = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        HorizontalAlignment = HorizontalAlignment.Left;
        AutomationProperties.SetName(this, Words.Get("CompareHint"));
        Paper.SetSlip(this, SlipKind.Tilt);
    }

    public Size Size => _size;

    public bool IsShowingBefore { get; private set; }

    private void Show(bool before)
    {
        if (IsShowingBefore == before) return;
        IsShowingBefore = before;
        AutomationProperties.SetItemStatus(this, Words.Get(before ? "Before" : "After"));
        InvalidateVisual();
    }

    protected override Size MeasureOverride(Size availableSize) => _size;

    protected override void OnRender(DrawingContext dc)
    {
        var box = new Rect(_size);
        dc.DrawRectangle(Ink.Iron, null, Rect.Offset(box, 3, 4));
        dc.DrawImage(IsShowingBefore ? _before : _after, box);
        dc.DrawRectangle(null, Ink.Pen(Ink.Iron, 2), box);
        // Which one is showing, pinned in the corner like a note.
        var tag = Paper.Format(this, Words.Get(IsShowingBefore ? "Before" : "After"), 12, Ink.Iron, FontWeights.Bold);
        var note = new Rect(8, 8, tag.Width + 18, tag.Height + 8);
        dc.DrawRectangle(Ink.Iron, null, Rect.Offset(note, 2, 2));
        dc.DrawRectangle(IsShowingBefore ? Ink.Paper : Ink.Orange, Ink.Pen(Ink.Iron, 1.2), note);
        dc.DrawText(tag, new Point(note.X + 9, note.Y + 4));
        if (IsKeyboardFocused) dc.DrawRectangle(null, Ink.Pen(Ink.Orange, 2.5), Rect.Inflate(box, 4, 4));
    }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonDown(e);
        CaptureMouse();
        Show(true);
        e.Handled = true;
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonUp(e);
        ReleaseMouseCapture();
        Show(false);
    }

    // Also when Windows takes the pointer away mid-press.
    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        base.OnLostMouseCapture(e);
        Show(false);
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        base.OnKeyDown(e);
        if (e.Key != Key.Space) return;
        Show(true);
        e.Handled = true;
    }

    protected override void OnKeyUp(KeyEventArgs e)
    {
        base.OnKeyUp(e);
        if (e.Key != Key.Space) return;
        Show(false);
        e.Handled = true;
    }

    protected override void OnLostKeyboardFocus(KeyboardFocusChangedEventArgs e)
    {
        base.OnLostKeyboardFocus(e);
        if (!IsMouseCaptured) Show(false);
        InvalidateVisual();
    }

    protected override void OnGotKeyboardFocus(KeyboardFocusChangedEventArgs e)
    {
        base.OnGotKeyboardFocus(e);
        InvalidateVisual();
    }
}

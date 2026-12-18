using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// One choice of several, as a mechanical key seen from above. Keys are machine-made: straight, level and all the same size, so they never slip.
/// </summary>
internal sealed class Keycap : RadioButton
{
    private static readonly Color White = Color.FromRgb(255, 255, 255);
    private readonly string _text;

    public Keycap(string text, bool isChecked, Action choose)
    {
        _text = text;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Cursor = Cursors.Hand;
        Height = 48;
        IsChecked = isChecked;
        AutomationProperties.SetName(this, text);
        Checked += (_, _) => choose();
    }

    /// <summary>Wide enough for its word with room on both sides inside the top face; the grid gives every key the widest one's width.</summary>
    protected override Size MeasureOverride(Size constraint) => new(Math.Max(52, Paper.Format(this, _text, 11.5, Ink.Iron, FontWeights.Bold).Width + 2 * 9 + 16), Height);

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight, right = w - 9, bottom = h - 12;
        const double left = 9, top = 4;
        if (right <= left) return;
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, w, h));
        var key = IsChecked == true ? Ink.OrangeColor : IsMouseOver ? Ink.Mix(Ink.PaperColor, Ink.OrangeColor, .86) : Ink.Mix(Ink.PaperColor, Ink.IronColor, .93);
        dc.PushTransform(new TranslateTransform(0, IsPressed ? 4 : IsChecked == true ? 2 : 0));
        var body = new RectangleGeometry(new Rect(1, 1, w - 2, h - 2), 9, 9);
        body.Freeze();
        dc.DrawGeometry(Ink.Solid(Ink.Mix(key, Ink.IronColor, .62)), null, body);
        dc.PushClip(body);
        // Four slopes that run into each other, with no line between them.
        Smudge.Small.Draw(dc, $"key {key} {w:0.#} {h:0.#}", new Rect(0, 0, w, h), VisualTreeHelper.GetDpi(this).DpiScaleX, d =>
        {
            void Side(Color color, params Point[] points) => d.DrawGeometry(Ink.Solid(color), null, new PathGeometry([new PathFigure(points[0], [new PolyLineSegment(points[1..], false)], true)]));
            Side(Ink.Mix(key, White, .92), new(0, 0), new(w, 0), new(right, top + 3), new(left, top + 3));
            Side(Ink.Mix(key, Ink.IronColor, .84), new(0, 0), new(left + 3, top), new(left + 3, bottom), new(0, h));
            Side(Ink.Mix(key, Ink.IronColor, .74), new(w, 0), new(right - 3, top), new(right - 3, bottom), new(w, h));
        });
        dc.Pop();
        dc.DrawGeometry(null, Ink.Pen(Ink.Iron, 1.5), body);
        dc.DrawRoundedRectangle(Ink.Solid(key), Ink.Pen(Ink.Solid(Ink.Mix(key, White, .70)), 1.2), new Rect(left, top, right - left, bottom - top), 8, 8);
        var text = Paper.Format(this, _text, 11.5, Ink.Iron, FontWeights.Bold);
        dc.DrawText(text, new Point((w - text.Width) / 2, (top + bottom - text.Height) / 2));
        dc.Pop();
        if (IsKeyboardFocused && InputManager.Current.MostRecentInputDevice is KeyboardDevice)
            dc.DrawRoundedRectangle(null, Ink.Pen(IsChecked == true ? Ink.Paper : Ink.Orange, 2.5), new Rect(1, 1, w - 2, h - 2), 10, 10);
    }

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property == IsMouseOverProperty || e.Property == IsPressedProperty || e.Property == IsKeyboardFocusedProperty || e.Property == IsCheckedProperty) InvalidateVisual();
    }
}

/// <summary>Keycaps on an even grid in their dark tray. Tab reaches the chosen key; arrows move the choice.</summary>
internal sealed class KeyTray : Decorator
{
    private readonly Keycap[] _keys;

    public KeyTray(string name, int columns, params Keycap[] keys)
    {
        _keys = keys;
        var grid = new UniformGrid { Columns = columns, Margin = new(5, 5, 5, 7) };
        foreach (var key in keys)
        {
            key.Margin = new(2);
            grid.Children.Add(key);
            key.Checked += (_, _) => KeepOneStop();
        }
        Child = grid;
        KeepOneStop();
        AutomationProperties.SetName(this, name);
        PreviewKeyDown += (_, e) =>
        {
            var step = e.Key switch { Key.Left => -1, Key.Right => 1, Key.Up => -columns, Key.Down => columns, _ => 0 };
            var at = Array.FindIndex(_keys, k => k.IsKeyboardFocused);
            if (step == 0 || at < 0) return;
            e.Handled = true;
            if (at + step < 0 || at + step >= _keys.Length) return;
            _keys[at + step].IsChecked = true;
            _keys[at + step].Focus();
        };
    }

    private void KeepOneStop()
    {
        foreach (var key in _keys) key.IsTabStop = key.IsChecked == true;
    }

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        dc.DrawRoundedRectangle(Ink.Solid(Ink.Mix(Ink.IronColor, Ink.PaperColor, .45)), null, new Rect(0, 2, w, h), 14, 14);
        dc.DrawRoundedRectangle(Ink.Iron, null, new Rect(0, 0, w, h), 14, 14);
    }
}

/// <summary>A key to hold, drawn like the keycaps but small and not pressable: it shows which key, it does nothing.</summary>
internal sealed class KeyLabel : FrameworkElement
{
    private readonly string text;

    public KeyLabel(string text)
    {
        this.text = text;
        AutomationProperties.SetName(this, text);
    }

    private FormattedText Format() => Paper.Format(this, text, 11.5, Ink.Iron, FontWeights.Bold);

    public override string ToString() => text;

    protected override Size MeasureOverride(Size availableSize) => new(Math.Max(34, Format().Width + 18), 30);

    protected override void OnRender(DrawingContext dc)
    {
        double w = ActualWidth, h = ActualHeight;
        var paper = Ink.Mix(Ink.PaperColor, Ink.IronColor, .93);
        dc.DrawRoundedRectangle(Ink.Solid(Ink.Mix(paper, Ink.IronColor, .62)), Ink.Pen(Ink.Iron, 1.4), new Rect(.7, .7, w - 1.4, h - 1.4), 7, 7);
        dc.DrawRoundedRectangle(Ink.Solid(paper), null, new Rect(4, 2.5, w - 8, h - 9), 6, 6);
        var label = Format();
        dc.DrawText(label, new Point((w - label.Width) / 2, (h - 6 - label.Height) / 2));
    }
}

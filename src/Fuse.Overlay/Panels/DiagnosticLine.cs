using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// One check in the diagnostics panel: a dot and a plain line. A problem gets an orange dot and bold words.
/// A line that can do something is a button with no chrome, underlined while pointed at; the others are only text.
/// </summary>
internal sealed class DiagnosticLine : Button
{
    private readonly TextBlock _text;

    /// <param name="act">Null for a line that only informs: it then takes no clicks and no keyboard.</param>
    public DiagnosticLine(DiagnosticRow row, Action? act)
    {
        Row = row;
        OverridesDefaultStyle = true;
        FocusVisualStyle = null;
        Background = Brushes.Transparent;
        var template = new ControlTemplate(typeof(DiagnosticLine)) { VisualTree = new FrameworkElementFactory(typeof(ContentPresenter)) };
        Template = template;
        _text = new TextBlock
        {
            Text = row.Text, TextWrapping = TextWrapping.Wrap, FontSize = 13, LineHeight = 19,
            FontWeight = row.IsProblem ? FontWeights.Bold : FontWeights.Normal, Margin = new(20, 0, 0, 0),
        };
        Content = _text;
        AutomationProperties.SetName(this, row.Text);
        Paper.SetSlip(this, SlipKind.None);
        IsActionable = act is not null;
        Focusable = IsActionable;
        IsHitTestVisible = IsActionable;
        if (act is null) return;
        Cursor = Cursors.Hand;
        Click += (_, _) => act();
        MouseEnter += (_, _) => Underline();
        MouseLeave += (_, _) => Underline();
        IsKeyboardFocusedChanged += (_, _) => Underline();
    }

    public DiagnosticRow Row { get; }
    public bool IsActionable { get; }

    /// <summary>A line that acts is a button to a screen reader too, which can press it. One that only informs is its text.</summary>
    protected override AutomationPeer? OnCreateAutomationPeer() => IsActionable ? base.OnCreateAutomationPeer() : null;

    private void Underline()
    {
        var hot = IsMouseOver || IsKeyboardFocused;
        _text.TextDecorations = hot ? TextDecorations.Underline : null;
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);
        // In the middle of the first line.
        var center = new Point(6, 9.5);
        if (Row.IsProblem) dc.DrawEllipse(Ink.Orange, Ink.Pen(Ink.Iron, 1.4), center, 5, 5);
        else dc.DrawEllipse(Ink.Muted, null, center, 3, 3);
        if (IsActionable && IsKeyboardFocused && InputManager.Current.MostRecentInputDevice is KeyboardDevice)
            dc.DrawRoundedRectangle(null, Ink.Pen(Ink.Orange, 2), new Rect(-4, -3, ActualWidth + 8, ActualHeight + 6), 6, 6);
    }
}

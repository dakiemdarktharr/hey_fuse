using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using Fuse.Overlay.Drawing;
using Fuse.Overlay.Panels;

namespace Fuse.Overlay.Mockups;

/// <summary>The page's own colours to pick from, and a box for any other.</summary>
internal sealed class ColourCard : Border
{
    public ColourCard(IReadOnlyList<string> colours, Action<string> pick)
    {
        Background = Ink.Paper;
        BorderBrush = Ink.Iron;
        BorderThickness = new(2);
        CornerRadius = new(6, 10, 4, 12);
        Padding = new(10, 8, 10, 10);
        var row = new WrapPanel { MaxWidth = 5 * Dab.Room };
        foreach (var hex in colours) row.Children.Add(new Dab(hex, () => pick(hex)));
        Hex = new TextBox { MaxLength = 7, Width = 5 * Dab.Room - 20 }.Id("ColourHex");
        Hex.PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            e.Handled = true;
            var typed = "#" + Hex.Text.Trim().TrimStart('#');
            if (typed.Length == 7 && MockupArt.Parse(typed) is not null) pick(typed.ToUpperInvariant());
            // The words are left as typed to be corrected.
            else Hex.SelectAll();
        };
        var input = Paper.Input(Hex, "#1F6FEB");
        Child = new StackPanel { Children = { row, input } };
        MouseLeftButtonDown += (_, e) => e.Handled = true;
        this.Id("Colours");
    }

    public TextBox Hex { get; }

    /// <summary>One colour, cut by hand.</summary>
    internal sealed class Dab : ButtonBase
    {
        public const double Room = 34;
        private readonly Brush _colour;
        private readonly string _hex;

        public Dab(string hex, Action pick)
        {
            (_hex, _colour) = (hex, Ink.Solid(MockupArt.Parse(hex)!.Value));
            OverridesDefaultStyle = true;
            FocusVisualStyle = null;
            Cursor = Cursors.Hand;
            (Width, Height) = (Room, Room);
            ToolTip = hex;
            AutomationProperties.SetName(this, hex);
            Click += (_, _) => pick();
        }

        protected override void OnRender(DrawingContext dc)
        {
            dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, Room, Room));
            dc.PushTransform(new TranslateTransform(4, 4));
            dc.DrawGeometry(_colour, Ink.Pen(IsMouseOver || IsKeyboardFocused ? Ink.Orange : Ink.Iron, IsMouseOver || IsKeyboardFocused ? 3 : 1.6), Hand.CutGeometry(PaperShape.Cut, Room - 8, Room - 8, _hex));
            dc.Pop();
        }

        protected override void OnMouseEnter(MouseEventArgs e) { base.OnMouseEnter(e); InvalidateVisual(); }
        protected override void OnMouseLeave(MouseEventArgs e) { base.OnMouseLeave(e); InvalidateVisual(); }
        protected override void OnIsKeyboardFocusedChanged(DependencyPropertyChangedEventArgs e) { base.OnIsKeyboardFocusedChanged(e); InvalidateVisual(); }
    }
}

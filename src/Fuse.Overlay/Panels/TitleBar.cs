using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using System.Windows.Shell;
using Fuse.Contracts;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The top of Fuse's own paper windows, instead of the bar Windows draws: a small black island hanging from the edge, as on the screen,
/// with Tia and the window's name in it, and two hand-cut marks to put the window away. The whole strip drags the window.
/// </summary>
internal sealed class TitleBar : Grid
{
    public const double BarHeight = 46;

    public TitleBar(Window window, string title)
    {
        Height = BarHeight;
        Background = Brushes.Transparent;
        Children.Add(new Tab(title));
        var minimize = new PaperButton(ButtonLook.Minimize, Words.Get("Minimize"), () => window.WindowState = WindowState.Minimized) { Margin = new(0, 0, 8, 0) }.Id("Minimize");
        var close = new PaperButton(ButtonLook.Close, Words.Get("Close"), window.Close).Id("Close");
        var marks = Paper.Row(0, minimize, close);
        marks.SetValue(HorizontalAlignmentProperty, HorizontalAlignment.Right);
        marks.SetValue(VerticalAlignmentProperty, VerticalAlignment.Top);
        marks.SetValue(MarginProperty, new Thickness(0, 9, 12, 0));
        // Without this Windows would take a press on them for the start of a drag.
        WindowChrome.SetIsHitTestVisibleInChrome(minimize, true);
        WindowChrome.SetIsHitTestVisibleInChrome(close, true);
        Children.Add(marks);
    }

    /// <summary>Takes Windows' own bar off the window; its shadow, round corners and Alt+F4 stay.</summary>
    public static void Undress(Window window)
    {
        window.WindowStyle = WindowStyle.None;
        WindowChrome.SetWindowChrome(window, new WindowChrome { CaptionHeight = BarHeight, ResizeBorderThickness = new(0), GlassFrameThickness = new(1), CornerRadius = new(12), UseAeroCaptionButtons = false });
    }

    private sealed class Tab : FrameworkElement
    {
        private const double Start = 26, Ear = 9, Round = 15, Deep = 36, TiaSize = 27;
        private static readonly TiaArt Tia = TiaArt.Load(MascotMood.Idle);
        private readonly string _title;

        public Tab(string title)
        {
            _title = title;
            IsHitTestVisible = false;
            AutomationProperties.SetName(this, title);
        }

        protected override void OnRender(DrawingContext dc)
        {
            var words = Paper.Format(this, _title, 13, Ink.Paper, FontWeights.Bold);
            double left = Start, right = left + 12 + TiaSize + 7 + words.Width + 18;
            var shape = new StreamGeometry();
            using (var g = shape.Open())
            {
                g.BeginFigure(new(left - Ear, 0), true, true);
                g.QuadraticBezierTo(new(left, 0), new(left, Ear), true, true);
                g.LineTo(new(left, Deep - Round), true, true);
                g.QuadraticBezierTo(new(left, Deep), new(left + Round, Deep), true, true);
                // The lower edge bows a little, as everything cut by hand here does.
                g.QuadraticBezierTo(new((left + right) / 2, Deep + 1.6), new(right - Round, Deep - .6), true, true);
                g.QuadraticBezierTo(new(right, Deep - .6), new(right, Deep - Round), true, true);
                g.LineTo(new(right, Ear), true, true);
                g.QuadraticBezierTo(new(right, 0), new(right + Ear, 0), true, true);
            }
            shape.Freeze();
            dc.DrawGeometry(Ink.Iron, null, shape);
            dc.PushTransform(new MatrixTransform(TiaSize / TiaArt.Box, 0, 0, TiaSize / TiaArt.Box, left + 12, 4));
            dc.DrawDrawing(Tia.Tail);
            dc.DrawDrawing(Tia.Head);
            dc.Pop();
            dc.DrawText(words, new(left + 12 + TiaSize + 7, (Deep - words.Height) / 2));
        }
    }
}

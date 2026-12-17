using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Panels;

/// <summary>
/// The wait as a fuse along the island's bottom edge: a spark runs from left to right as the cord burns, leaving the lit stripes behind it.
/// It shows the burn of a <see cref="FuseCord"/> that is not itself on screen.
/// </summary>
internal sealed class EdgeFuse : FrameworkElement
{
    private static readonly Brush Rust = Ink.Solid(Color.FromRgb(0xB4, 0x55, 0x2A)), Gold = Ink.Solid(Color.FromRgb(0xFF, 0xC9, 0x3C));
    private readonly DispatcherTimer? _timer;
    private int _frame;

    public EdgeFuse(FuseCord cord, bool moves)
    {
        Cord = cord;
        Height = 14;
        IsHitTestVisible = false;
        VerticalAlignment = VerticalAlignment.Bottom;
        Margin = new(18, 0, 18, 1);
        Paper.SetSlip(this, SlipKind.None);
        if (!moves) return;
        _timer = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(33) };
        _timer.Tick += (_, _) =>
        {
            _frame++;
            InvalidateVisual();
        };
        Loaded += (_, _) => _timer.Start();
        Unloaded += (_, _) => _timer.Stop();
    }

    public FuseCord Cord { get; }

    /// <summary>Where the spark is, from the left end, in WPF units.</summary>
    public double Spark => ActualWidth * Cord.Burnt();

    public Point SparkPoint => new(Spark, ActualHeight - 7.5);

    protected override void OnRender(DrawingContext dc)
    {
        var y = ActualHeight - 7.5;
        var at = Spark;
        dc.PushClip(new RectangleGeometry(new Rect(0, y - 1.5, at, 3), 1.5, 1.5));
        for (var x = 0.0; x < at; x += 12)
        {
            dc.DrawRectangle(Ink.Paper, null, new Rect(x, y - 1.5, 7, 3));
            dc.DrawRectangle(Rust, null, new Rect(x + 7, y - 1.5, 5, 3));
        }
        dc.Pop();
        // The spark flickers: a little bigger every other frame.
        var size = _frame % 2 == 0 ? 6 : 7.5;
        dc.DrawEllipse(Ink.Orange, null, new Point(at, y), size, size);
        dc.DrawEllipse(Gold, null, new Point(at, y), size * .45, size * .45);
    }
}

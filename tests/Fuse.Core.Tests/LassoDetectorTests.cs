using Fuse.Contracts;

namespace Fuse.Core.Tests;

internal static class Shapes
{
    public static PixelPoint[] Circle() => Ellipse(new(500, 500), 120, 120);
    public static PixelPoint[] Arc(double degrees) => Ellipse(new(500, 500), 120, 120, degrees);

    public static PixelPoint[] Ellipse(PixelPoint center, double rx, double ry, double degrees = 360, double wobble = 0, double start = 40) =>
        [.. Enumerable.Range(0, 121).Select(i =>
        {
            var angle = double.DegreesToRadians(start + degrees * i / 120);
            var r = 1 + wobble * Math.Sin(angle * 5) + wobble * Math.Cos(angle * 3);
            return new PixelPoint(center.X + (int)Math.Round(rx * r * Math.Cos(angle)), center.Y + (int)Math.Round(ry * r * Math.Sin(angle)));
        })];

    /// <summary>Straight lines through the corners, with a point about every 5 pixels.</summary>
    public static PixelPoint[] Path(params PixelPoint[] corners)
    {
        var points = new List<PixelPoint> { corners[0] };
        foreach (var (a, b) in corners.Zip(corners.Skip(1)))
        {
            var steps = Math.Max(1, (int)(double.Hypot(b.X - a.X, b.Y - a.Y) / 5));
            for (var i = 1; i <= steps; i++) points.Add(new(a.X + (b.X - a.X) * i / steps, a.Y + (b.Y - a.Y) * i / steps));
        }
        return [.. points];
    }
}

public class LassoDetectorTests
{
    private static readonly PixelRect Monitor = new(0, 0, 1920, 1200);

    private static LassoGesture? Detect(params PixelPoint[] stroke) => LassoDetector.Detect(stroke, Monitor);

    [Theory]
    [InlineData(15, 15)]
    [InlineData(40, 25)]
    [InlineData(120, 120)]
    [InlineData(600, 35)]
    [InlineData(30, 400)]
    [InlineData(900, 560)]
    public void Closed_loops_of_every_size(double rx, double ry)
    {
        var loop = Detect(Shapes.Ellipse(new(960, 600), rx, ry));
        Assert.NotNull(loop);
        Assert.InRange(loop.Bounds.Width, rx * 2 - 2, rx * 2 + 3);
        Assert.InRange(loop.Bounds.Height, ry * 2 - 2, ry * 2 + 3);
    }

    [Theory, InlineData(0), InlineData(90), InlineData(200)]
    public void Wobbly_loops_from_any_start_in_either_direction(double start)
    {
        Assert.NotNull(Detect(Shapes.Ellipse(new(500, 500), 150, 100, 350, 0.12, start)));
        Assert.NotNull(Detect(Shapes.Ellipse(new(500, 500), 150, 100, -350, 0.12, start)));
    }

    [Theory]
    [InlineData(180, false)]
    [InlineData(270, false)]
    [InlineData(300, false)]
    [InlineData(340, true)]
    [InlineData(400, true)]
    [InlineData(440, true)]
    [InlineData(720, true)]
    public void How_much_of_a_circle_counts_as_closed(double degrees, bool closed) => Assert.Equal(closed, Detect(Shapes.Arc(degrees)) is not null);

    [Fact]
    public void Straight_sided_and_bent_loops()
    {
        Assert.NotNull(Detect(Shapes.Path(new(100, 100), new(700, 100), new(700, 400), new(100, 400), new(100, 100))));
        // An L whose middle lies outside the shape.
        Assert.NotNull(Detect(Shapes.Path(new(100, 100), new(160, 100), new(160, 640), new(700, 640), new(700, 700), new(100, 700), new(100, 100))));
    }

    [Fact]
    public void Tails_past_the_closing_point_are_cut_off()
    {
        // A square of 200 with both ends running on 150 past the corner where they cross.
        var loop = Detect(Shapes.Path(new(150, 300), new(500, 300), new(500, 500), new(300, 500), new(300, 150)));
        Assert.NotNull(loop);
        Assert.InRange(loop.Bounds.X, 295, 300);
        Assert.InRange(loop.Bounds.Y, 295, 300);
        Assert.InRange(loop.Bounds.Width, 200, 207);
        Assert.InRange(loop.Bounds.Height, 200, 207);
    }

    [Fact]
    public void Strokes_that_are_not_loops()
    {
        Assert.Null(Detect(new PixelPoint(5, 5)));
        Assert.Null(Detect(new PixelPoint(5, 5), new PixelPoint(6, 6), new PixelPoint(5, 5)));
        // Straight line, line retraced, U, C, zigzag, and a circle too small to be meant.
        Assert.Null(Detect(Shapes.Path(new(100, 100), new(800, 130))));
        Assert.Null(Detect(Shapes.Path(new(100, 100), new(800, 400), new(104, 106))));
        Assert.Null(Detect(Shapes.Path(new(100, 100), new(100, 500), new(400, 500), new(400, 100))));
        Assert.Null(Detect(Shapes.Path(new(600, 100), new(100, 100), new(100, 500), new(600, 500))));
        Assert.Null(Detect(Shapes.Path(new(100, 100), new(400, 150), new(100, 200), new(400, 250), new(100, 300))));
        Assert.Null(Detect(Shapes.Ellipse(new(500, 500), 6, 6)));
    }

    [Fact]
    public void Size_decides_between_suggestions_and_the_board()
    {
        Assert.False(Detect(Shapes.Circle())!.IsLarge);
        Assert.True(Detect(Shapes.Ellipse(new(960, 600), 900, 560))!.IsLarge);
    }
}

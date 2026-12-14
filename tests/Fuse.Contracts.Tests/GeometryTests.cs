using Fuse.Contracts;

namespace Fuse.Contracts.Tests;

public class GeometryTests
{
    [Fact]
    public void Maps_image_pixels_to_a_scaled_monitor_left_of_the_primary()
    {
        var shot = new Screenshot([], 1280, 720, new PixelRect(-2560, 100, 2560, 1440));
        Assert.Equal(new PixelPoint(-1280, 820), shot.ToScreen(new PixelPoint(640, 360)));
        Assert.Equal(new PixelPoint(640, 360), shot.ToImage(new PixelPoint(-1280, 820)));
    }

    [Fact]
    public void Clamps_points_outside_the_image()
    {
        var shot = new Screenshot([], 100, 100, new PixelRect(0, 0, 100, 100));
        Assert.Equal(new PixelPoint(99, 0), shot.ToScreen(new PixelPoint(500, -5)));
    }

    [Theory]
    [InlineData(599, false)]
    [InlineData(600, true)]
    public void Large_lasso_starts_at_sixty_percent(int width, bool large)
    {
        var lasso = new LassoGesture([], new PixelRect(0, 0, width, 1000), new PixelRect(0, 0, 1000, 1000));
        Assert.Equal(large, lasso.IsLarge);
    }
}

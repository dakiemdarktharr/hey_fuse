using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Fuse.Overlay.Drawing;

namespace Fuse.Overlay.Tests;

public class SvgTests
{
    private static BitmapSource Draw(string body, int size = 100)
    {
        var (drawing, box) = SvgDrawing.Parse($"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\">{body}</svg>");
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.DrawRectangle(Brushes.White, null, box);
            dc.DrawDrawing(drawing);
        }
        var image = new RenderTargetBitmap(size, size, 96, 96, PixelFormats.Pbgra32);
        image.Render(visual);
        return image;
    }

    /// <summary>The box around everything that is not white.</summary>
    private static Int32Rect Inked(BitmapSource image)
    {
        var p = Ui.Pixels(image);
        int left = int.MaxValue, top = int.MaxValue, right = -1, bottom = -1;
        for (var y = 0; y < image.PixelHeight; y++)
            for (var x = 0; x < image.PixelWidth; x++)
            {
                var i = (y * image.PixelWidth + x) * 4;
                if (p[i] > 200 && p[i + 1] > 200 && p[i + 2] > 200) continue;
                (left, top, right, bottom) = (Math.Min(left, x), Math.Min(top, y), Math.Max(right, x), Math.Max(bottom, y));
            }
        return right < 0 ? Int32Rect.Empty : new(left, top, right - left + 1, bottom - top + 1);
    }

    private static Rect Words(string body)
    {
        var group = SvgDrawing.Parse($"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 720 450\">{body}</svg>").Drawing;
        return group.Children[^1].Bounds;
    }

    [Theory]
    // The face that stands in is wider than the one asked for: it must not run under the panel, out of its button or off the page.
    [InlineData("<rect x=\"300\" width=\"420\" height=\"450\" fill=\"#C8A165\"/>", 300)]
    [InlineData("<g transform=\"translate(100 0)\"><rect x=\"200\" width=\"420\" height=\"450\" fill=\"#C8A165\"/></g>", 300)]
    [InlineData("<rect x=\"10\" y=\"70\" width=\"290\" height=\"50\" fill=\"#C8A165\"/>", 300)]
    public void Words_in_a_missing_font_are_narrowed_to_fit(string shape, double limit) => Ui.Run(() =>
    {
        const string words = "<text x=\"20\" y=\"100\" font-size=\"30\" font-weight=\"800\" font-family=\"{0}\">Your kettle needs it</text>";
        var free = Words(string.Format(words, "No Such Face"));
        Assert.InRange(free.Right, limit, limit * 1.3);
        var fitted = Words(shape + string.Format(words, "No Such Face"));
        Assert.InRange(fitted.Right, limit - 12, limit);
        Assert.Equal(free.Left, fitted.Left, 0.5);
        // A font this PC has is drawn as it is.
        Assert.Equal(free.Right, Words(shape + string.Format(words, "Segoe UI")).Right, 0.5);
    });

    [Fact]
    public void Words_meant_to_cross_a_picture_stay_as_they_are() => Ui.Run(() =>
    {
        const string words = "<text x=\"20\" y=\"100\" font-size=\"30\" font-weight=\"800\" font-family=\"No Such Face\">Your kettle needs it</text>";
        Assert.Equal(Words(words).Right, Words("<rect x=\"120\" width=\"600\" height=\"450\" fill=\"#C8A165\"/>" + words).Right, 0.5);
    });

    [Theory]
    [InlineData("<g transform=\"translate(10 20)\"><rect x=\"5\" y=\"5\" width=\"10\" height=\"10\" fill=\"#f00\"/></g>", 20, 30)]
    [InlineData("<g fill=\"red\"><g transform=\"translate(40,40) scale(2)\"><circle r=\"5\"/></g></g>", 40, 40)]
    [InlineData("<rect width=\"20\" height=\"4\" transform=\"rotate(90 50 50)\" x=\"48\" y=\"48\" fill=\"rgb(255,0,0)\"/>", 50, 60)]
    [InlineData("<polygon points=\"10,10 90,10 50,90\" fill=\"#FF0000FF\"/>", 50, 30)]
    [InlineData("<polyline points=\"10 50 90 50\" fill=\"none\" stroke=\"red\" stroke-width=\"6\"/>", 50, 50)]
    [InlineData("<path d=\"M10 10h80v80h-80z\" fill=\"red\"/>", 50, 50)]
    [InlineData("<path d=\"M20 50a30 30 0 1160 0\" fill=\"red\"/>", 50, 30)]
    [InlineData("<path d=\"M10,90C10,10,90,10,90,90Z\" fill=\"red\"/>", 50, 60)]
    [InlineData("<rect width=\"50%\" height=\"50%\" style=\"fill:red\"/>", 25, 25)]
    [InlineData("<rect width=\"100\" height=\"100\" fill=\"red\" transform=\"matrix(.5 0 0 .5 50 50)\"/>", 75, 75)]
    public void Shapes_and_transforms_land_where_a_browser_puts_them(string svg, int x, int y) =>
        Ui.Run(() => Assert.Equal(Colors.Red, Ui.At(Draw(svg), x, y)));

    [Fact]
    public void Tspan_lines_align_on_their_own() => Ui.Run(() =>
    {
        var image = Draw("<text x=\"100\" y=\"60\" text-anchor=\"middle\" font-size=\"30\" font-family=\"Arial\">WWWW<tspan x=\"100\" dy=\"60\">II</tspan></text>", 200);
        var first = Inked(new CroppedBitmap(image, new(0, 30, 200, 35)));
        var second = Inked(new CroppedBitmap(image, new(0, 90, 200, 35)));
        Assert.InRange(first.X + first.Width / 2.0, 97, 103);
        Assert.InRange(second.X + second.Width / 2.0, 97, 103);
        Assert.True(first.Width > second.Width * 3);
        // Text sits on its baseline, as in SVG, not below it.
        Assert.InRange(Inked(image).Y, 36, 42);
    });

    [Fact]
    public void Opacity_and_half_transparent_fills_mix_with_what_is_behind() => Ui.Run(() =>
    {
        Assert.InRange(Ui.At(Draw("<rect width=\"100\" height=\"100\" fill=\"#000\" opacity=\".5\"/>"), 50, 50).R, 126, 129);
        Assert.InRange(Ui.At(Draw("<rect width=\"100\" height=\"100\" fill=\"#000\" fill-opacity=\".5\"/>"), 50, 50).R, 126, 129);
    });

    [Theory]
    [InlineData("")]
    [InlineData("<svg")]
    [InlineData("<html/>")]
    [InlineData("<svg viewBox=\"0 0 0 10\"/>")]
    [InlineData("<svg viewBox=\"0 0 10 10\"><path d=\"L5 5\"/></svg>")]
    [InlineData("<svg viewBox=\"0 0 10 10\"><path d=\"M0 0 A5 5 0 2 1 9 9\"/></svg>")]
    [InlineData("<svg viewBox=\"0 0 10 10\"><rect width=\"abc\" height=\"5\"/></svg>")]
    [InlineData("<!DOCTYPE svg [<!ENTITY a \"b\">]><svg viewBox=\"0 0 10 10\"/>")]
    public void Broken_drawings_are_refused(string svg) => Ui.Run(() => Assert.Throws<FormatException>(() => SvgDrawing.Parse(svg)));

    [Fact]
    public void Deep_nesting_and_huge_drawings_are_refused() => Ui.Run(() =>
    {
        Assert.Throws<FormatException>(() => SvgDrawing.Parse($"<svg viewBox=\"0 0 9 9\">{string.Concat(Enumerable.Repeat("<g>", 5000))}{string.Concat(Enumerable.Repeat("</g>", 5000))}</svg>"));
        Assert.Throws<FormatException>(() => SvgDrawing.Parse($"<svg viewBox=\"0 0 9 9\">{string.Concat(Enumerable.Repeat("<rect/>", 500))}</svg>"));
    });

    [Fact]
    public void Nothing_outside_the_drawing_is_touched() => Ui.Run(() =>
    {
        var image = Draw("<image href=\"file:///C:/Windows/win.ini\" width=\"100\" height=\"100\"/><script>x</script><text y=\"50\" font-family=\"file:///C:/x/#Evil\">a</text>");
        Assert.NotEqual(Int32Rect.Empty, Inked(image));
    });
}

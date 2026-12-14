using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Fuse.Overlay.Drawing;

/// <summary>
/// Wet paint: a dragged, softer copy under each shape, so colors that meet without a black line smear into each other.
/// The same maths as the prototype's SVG filters, run once and kept as a bitmap. Never used on text.
/// </summary>
internal sealed record Smudge(double FrequencyX, double FrequencyY, int Octaves, int Seed, double WetDrag, double BlurX, double BlurY, double WetOpacity, double BodyDrag, double BodyBlur)
{
    public static readonly Smudge Large = new(.028, .13, 3, 7, 22, 2.6, .7, .55, 8, .45);
    public static readonly Smudge Small = new(.05, .17, 2, 3, 11, 1.3, .5, .5, 4, .3);

    private const int CacheLimit = 96;
    private static readonly Dictionary<(Smudge, string, double), (BitmapSource, Rect)> Cache = [];

    /// <summary>Draws the paint. <paramref name="key"/> must name everything that changes the picture.</summary>
    public void Draw(DrawingContext dc, string key, Rect bounds, double pixelsPerUnit, Action<DrawingContext> shape)
    {
        (BitmapSource Image, Rect Area) paint;
        lock (Cache)
        {
            if (!Cache.TryGetValue((this, key, pixelsPerUnit), out paint))
            {
                if (Cache.Count >= CacheLimit) Cache.Clear();
                paint = Render(bounds, pixelsPerUnit, shape);
                Cache[(this, key, pixelsPerUnit)] = paint;
            }
        }
        dc.DrawImage(paint.Image, paint.Area);
    }

    internal (BitmapSource Image, Rect Area) Render(Rect bounds, double scale, Action<DrawingContext> shape)
    {
        var pad = Math.Ceiling(WetDrag / 2 + BlurX * 3);
        int width = (int)Math.Ceiling((bounds.Width + pad * 2) * scale), height = (int)Math.Ceiling((bounds.Height + pad * 2) * scale);
        var area = new Rect(bounds.X - pad, bounds.Y - pad, width / scale, height / scale);

        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.PushTransform(new MatrixTransform(scale, 0, 0, scale, -area.X * scale, -area.Y * scale));
            shape(dc);
        }
        var target = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        target.Render(visual);
        var source = new byte[width * height * 4];
        target.CopyPixels(source, width * 4, 0);

        var noise = new Turbulence(Seed);
        var red = new float[width * height];
        var green = new float[width * height];
        Parallel.For(0, height, y =>
        {
            for (var x = 0; x < width; x++)
            {
                double ux = area.X + x / scale, uy = area.Y + y / scale;
                red[y * width + x] = (float)(noise.Fractal(0, ux, uy, FrequencyX, FrequencyY, Octaves) / 2);
                green[y * width + x] = (float)(noise.Fractal(1, ux, uy, FrequencyX, FrequencyY, Octaves) / 2);
            }
        });

        var wet = Blur(Displace(source, red, green, width, height, WetDrag * scale), width, height, BlurX * scale, BlurY * scale);
        var body = Blur(Displace(source, green, red, width, height, BodyDrag * scale), width, height, BodyBlur * scale, BodyBlur * scale);
        var result = new byte[source.Length];
        for (var i = 0; i < result.Length; i += 4)
        {
            var behind = 1 - body[i + 3] / 255;
            for (var c = 0; c < 4; c++) result[i + c] = (byte)Math.Clamp(body[i + c] + wet[i + c] * WetOpacity * behind + .5, 0, 255);
            // Premultiplied colors may never exceed their alpha.
            for (var c = 0; c < 3; c++) result[i + c] = Math.Min(result[i + c], result[i + 3]);
        }
        var image = BitmapSource.Create(width, height, 96, 96, PixelFormats.Pbgra32, null, result, width * 4);
        image.Freeze();
        return (image, area);
    }

    private static float[] Displace(byte[] source, float[] dx, float[] dy, int width, int height, double drag)
    {
        var result = new float[source.Length];
        for (var y = 0; y < height; y++)
            for (var x = 0; x < width; x++)
            {
                var i = y * width + x;
                int fromX = (int)Math.Round(x + dx[i] * drag), fromY = (int)Math.Round(y + dy[i] * drag);
                if (fromX < 0 || fromY < 0 || fromX >= width || fromY >= height) continue;
                var from = (fromY * width + fromX) * 4;
                for (var c = 0; c < 4; c++) result[i * 4 + c] = source[from + c];
            }
        return result;
    }

    private static float[] Blur(float[] image, int width, int height, double sigmaX, double sigmaY) =>
        Pass(Pass(image, width, height, sigmaX, horizontal: true), width, height, sigmaY, horizontal: false);

    private static float[] Pass(float[] image, int width, int height, double sigma, bool horizontal)
    {
        var radius = (int)Math.Ceiling(sigma * 3);
        if (radius == 0) return image;
        var stride = horizontal ? 4 : width * 4;
        var kernel = Enumerable.Range(-radius, radius * 2 + 1).Select(i => (float)Math.Exp(-i * i / (2 * sigma * sigma))).ToArray();
        var sum = kernel.Sum();
        var result = new float[image.Length];
        Parallel.For(0, height, y =>
        {
            for (var x = 0; x < width; x++)
            {
                int at = horizontal ? x : y, end = horizontal ? width : height, pixel = (y * width + x) * 4;
                for (var k = -radius; k <= radius; k++)
                {
                    if (at + k < 0 || at + k >= end) continue;
                    var weight = kernel[k + radius] / sum;
                    for (var c = 0; c < 4; c++) result[pixel + c] += image[pixel + k * stride + c] * weight;
                }
            }
        });
        return result;
    }

    /// <summary>The reference noise from the SVG filter specification, so the paint matches the browser.</summary>
    internal sealed class Turbulence
    {
        private const int Size = 0x100, Offset = 0x1000;
        private readonly int[] _lattice = new int[Size * 2 + 2];
        private readonly double[,,] _gradient = new double[4, Size * 2 + 2, 2];

        public Turbulence(int seed)
        {
            long random = seed <= 0 ? -(seed % 2147483646) + 1 : Math.Min(seed, 2147483646);
            long Next()
            {
                random = 16807 * (random % 127773) - 2836 * (random / 127773);
                if (random <= 0) random += 2147483647;
                return random;
            }
            for (var k = 0; k < 4; k++)
                for (var i = 0; i < Size; i++)
                {
                    _lattice[i] = i;
                    for (var j = 0; j < 2; j++) _gradient[k, i, j] = (double)(Next() % (Size * 2) - Size) / Size;
                    var length = Math.Sqrt(_gradient[k, i, 0] * _gradient[k, i, 0] + _gradient[k, i, 1] * _gradient[k, i, 1]);
                    for (var j = 0; j < 2; j++) _gradient[k, i, j] /= length;
                }
            for (var i = Size - 1; i > 0; i--)
            {
                var j = (int)(Next() % Size);
                (_lattice[i], _lattice[j]) = (_lattice[j], _lattice[i]);
            }
            for (var i = 0; i < Size + 2; i++)
            {
                _lattice[Size + i] = _lattice[i];
                for (var k = 0; k < 4; k++)
                    for (var j = 0; j < 2; j++) _gradient[k, Size + i, j] = _gradient[k, i, j];
            }
        }

        /// <summary>Fractal noise, roughly -1 to 1.</summary>
        public double Fractal(int channel, double x, double y, double frequencyX, double frequencyY, int octaves)
        {
            double sum = 0, ratio = 1;
            x *= frequencyX;
            y *= frequencyY;
            for (var i = 0; i < octaves; i++, x *= 2, y *= 2, ratio *= 2) sum += Noise(channel, x, y) / ratio;
            return sum;
        }

        private double Noise(int channel, double x, double y)
        {
            double tx = x + Offset, ty = y + Offset;
            int bx0 = (int)tx & 0xff, bx1 = (bx0 + 1) & 0xff, by0 = (int)ty & 0xff, by1 = (by0 + 1) & 0xff;
            double rx0 = tx - (int)tx, rx1 = rx0 - 1, ry0 = ty - (int)ty, ry1 = ry0 - 1;
            int i = _lattice[bx0], j = _lattice[bx1];
            double sx = rx0 * rx0 * (3 - 2 * rx0), sy = ry0 * ry0 * (3 - 2 * ry0);
            var a = Lerp(sx, At(channel, _lattice[i + by0], rx0, ry0), At(channel, _lattice[j + by0], rx1, ry0));
            var b = Lerp(sx, At(channel, _lattice[i + by1], rx0, ry1), At(channel, _lattice[j + by1], rx1, ry1));
            return Lerp(sy, a, b);
        }

        private double At(int channel, int index, double x, double y) => x * _gradient[channel, index, 0] + y * _gradient[channel, index, 1];

        private static double Lerp(double t, double a, double b) => a + t * (b - a);
    }
}

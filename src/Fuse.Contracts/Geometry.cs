namespace Fuse.Contracts;

/// <summary>A point in physical pixels on the virtual desktop. Can be negative on monitors left of or above the primary.</summary>
public readonly record struct PixelPoint(int X, int Y);

/// <summary>A rectangle in physical pixels on the virtual desktop.</summary>
public readonly record struct PixelRect(int X, int Y, int Width, int Height)
{
    public PixelPoint Center => new(X + Width / 2, Y + Height / 2);
    public long Area => (long)Width * Height;
    public bool Contains(PixelPoint p) => p.X >= X && p.Y >= Y && p.X < X + Width && p.Y < Y + Height;
}

/// <summary>A capture plus the mapping between its image pixels and the desktop. Models only ever see image pixels.</summary>
public sealed record Screenshot(byte[] Png, int Width, int Height, PixelRect ScreenBounds)
{
    public PixelPoint ToScreen(PixelPoint image) => new(
        ScreenBounds.X + Scale(Math.Clamp(image.X, 0, Width - 1), ScreenBounds.Width, Width),
        ScreenBounds.Y + Scale(Math.Clamp(image.Y, 0, Height - 1), ScreenBounds.Height, Height));

    public PixelPoint ToImage(PixelPoint screen) => new(
        Math.Clamp(Scale(screen.X - ScreenBounds.X, Width, ScreenBounds.Width), 0, Width - 1),
        Math.Clamp(Scale(screen.Y - ScreenBounds.Y, Height, ScreenBounds.Height), 0, Height - 1));

    private static int Scale(int value, int to, int from) => (int)Math.Round((double)value * to / from);
}

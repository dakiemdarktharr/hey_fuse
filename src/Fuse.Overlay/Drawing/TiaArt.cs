using System.IO;
using System.Windows;
using System.Windows.Media;
using Fuse.Contracts;

namespace Fuse.Overlay.Drawing;

/// <summary>Tia's shapes for one mood, in a 96 x 96 box. The tail is drawn first; head and tail move separately.</summary>
/// <param name="HeadOrigin">Where the head is joined, so it bends from there.</param>
/// <param name="Cord">The stripes on the fuse cord, which run while she thinks.</param>
/// <param name="Mouth">Only when talking.</param>
internal sealed record TiaArt(DrawingGroup Tail, DrawingGroup Head, Point HeadOrigin, Pen Cord, DrawingGroup? Mouth)
{
    public const double Box = 96;
    public static readonly Point TailOrigin = new(48, 66);
    /// <summary>The end of her longest flame in the pointing pose, outline included.</summary>
    public static readonly Point PointingTip = new(82.2, 3.8);

    public static TiaArt Load(MascotMood mood)
    {
        if (mood == MascotMood.Hidden) throw new ArgumentException("A hidden Tia has no drawing.", nameof(mood));
        var name = mood.ToString().ToLowerInvariant();
        using var stream = typeof(TiaArt).Assembly.GetManifestResourceStream($"tia.{name}.svg")
            ?? throw new InvalidOperationException($"The drawing of Tia for \"{name}\" is missing from Fuse.Overlay.");
        using var reader = new StreamReader(stream);
        var (drawing, _) = SvgDrawing.Parse(reader.ReadToEnd(), Recolor);

        var tail = new DrawingGroup();
        DrawingGroup? head = null;
        foreach (var child in drawing.Children.Cast<DrawingGroup>())
        {
            // The cord is three paths on the top level; everything on the head sits in one group.
            if (child.Children[0] is DrawingGroup) head = child;
            else tail.Children.Add(child);
        }
        if (head is null || tail.Children.Count == 0) throw new InvalidOperationException($"The drawing of Tia for \"{name}\" has no head or no tail.");
        var origin = mood switch
        {
            MascotMood.Thinking => new Point(56, 72),
            MascotMood.Pointing => new Point(62, 71),
            MascotMood.Confused => new Point(38, 85),
            MascotMood.Happy => new Point(50, 74),
            _ => new Point(54, 72),
        };
        var cord = ((GeometryDrawing)((DrawingGroup)tail.Children[^1]).Children[0]).Pen;
        return new(tail, head, origin, cord, mood == MascotMood.Talking ? (DrawingGroup)head.Children[^1] : null);
    }

    private static Brush Recolor(Color color) => color.ToString() switch
    {
        "#FF43160A" or "#FFB4552A" => Ink.Iron,
        "#FFFF7417" => Ink.Orange,
        "#FFFFC93C" => Ink.FlameCore,
        "#FFF3E9DC" => Ink.Paper,
        _ => Ink.Solid(color),
    };
}

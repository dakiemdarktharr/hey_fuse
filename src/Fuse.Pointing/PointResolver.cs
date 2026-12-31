using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using Fuse.Contracts;

namespace Fuse.Pointing;

/// <summary>
/// Returns the control's screen rectangle, or a 1x1 rectangle at the model's own point when no control clearly is what it meant.
/// Canvas content always ends up as the plain point.
/// </summary>
public sealed partial class PointResolver : IPointResolver
{
    // Pixels on a 1200 px high monitor. Larger monitors scale them up.
    private const int SameNameReach = 40, EdgeReach = 6, SmallSide = 64;
    /// <summary>A bigger control holds other things, so a point inside it does not mean the control itself.</summary>
    private const double MaxWidthShare = 0.35, MaxHeightShare = 0.15;

    public PixelRect Resolve(ScreenContext context, PointTarget target)
    {
        var screen = context.Screenshot.ScreenBounds;
        if (target.ElementId is { } id && context.Elements.FirstOrDefault(e => e.Id == id) is { } named && Geometry.Intersect(named.Bounds, screen) is { } exact)
            return exact;

        var point = context.Screenshot.ToScreen(target.ImagePoint);
        var scale = Math.Max(1, screen.Height / 1200.0);
        var near = context.Elements
            .Where(e => e.Bounds.Width <= screen.Width * MaxWidthShare && e.Bounds.Height <= screen.Height * MaxHeightShare && Geometry.Intersect(e.Bounds, screen) is not null)
            .Select(e => (Element: e, Distance: Geometry.Distance(e.Bounds, point)))
            .Where(c => c.Distance <= SameNameReach * scale)
            .OrderBy(c => c.Distance).ThenBy(c => c.Element.Bounds.Area)
            .ToList();

        var label = Normalize(target.Label);
        var match = near.FirstOrDefault(c => IsSameName(Normalize(c.Element.Name), label)).Element
            ?? near.FirstOrDefault(c => c.Distance == 0 && (IsSmall(c.Element.Bounds, scale) || IsNearMiddle(c.Element.Bounds, point))).Element
            // Just beside a small control: only when the point is not inside anything else.
            ?? (near.Count > 0 && near[0].Distance is > 0 and var gap && gap <= EdgeReach * scale && IsSmall(near[0].Element.Bounds, scale) ? near[0].Element : null);
        return match is not null ? Geometry.Intersect(match.Bounds, screen)!.Value : new PixelRect(point.X, point.Y, 1, 1);
    }

    private static bool IsSmall(PixelRect r, double scale) => r.Width <= SmallSide * scale && r.Height <= SmallSide * scale;

    /// <summary>The model aims at the middle of what it means. Off-center in a long row usually means something inside the row.</summary>
    private static bool IsNearMiddle(PixelRect r, PixelPoint p) => Math.Abs(p.X - r.Center.X) * 4 <= r.Width && Math.Abs(p.Y - r.Center.Y) * 4 <= r.Height;

    /// <summary>"Save" matches "Save (Ctrl+S)" and "Save file", but not "Autosave".</summary>
    internal static bool IsSameName(string a, string b) =>
        a.Length > 0 && b.Length > 0 && (a == b || $" {a} ".Contains($" {b} ", StringComparison.Ordinal) || $" {b} ".Contains($" {a} ", StringComparison.Ordinal));

    /// <summary>Lowercase words without Vietnamese marks, shortcuts in brackets or punctuation.</summary>
    internal static string Normalize(string text)
    {
        var words = new StringBuilder();
        // Half an emoji, which an app leaves when it cuts a name, cannot be normalized; this puts a mark there.
        text = Encoding.UTF8.GetString(Encoding.UTF8.GetBytes(text));
        foreach (var c in Shortcut().Replace(text, " ").Replace('đ', 'd').Replace('Đ', 'D').Normalize(NormalizationForm.FormD))
        {
            if (CharUnicodeInfo.GetUnicodeCategory(c) == UnicodeCategory.NonSpacingMark) continue;
            words.Append(char.IsLetterOrDigit(c) ? char.ToLowerInvariant(c) : ' ');
        }
        return string.Join(' ', words.ToString().Split(' ', StringSplitOptions.RemoveEmptyEntries));
    }

    [GeneratedRegex(@"\([^)]*\)")] private static partial Regex Shortcut();
}

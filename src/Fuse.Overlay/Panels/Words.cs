using System.Globalization;
using System.Resources;

namespace Fuse.Overlay.Panels;

/// <summary>Every sentence the user reads, from Strings.resx.</summary>
internal static class Words
{
    private static readonly ResourceManager Source = new("Fuse.Overlay.Strings", typeof(Words).Assembly);

    public static CultureInfo Culture { get; } = CultureInfo.GetCultureInfo("en");

    /// <summary>Null when there is no such text.</summary>
    public static string? Find(string key) => Source.GetString(key, Culture);

    public static string Get(string key, params object[] values)
    {
        var text = Source.GetString(key, Culture) ?? throw new MissingManifestResourceException($"There is no text named \"{key}\".");
        return values.Length == 0 ? text : string.Format(Culture, text, values);
    }
}

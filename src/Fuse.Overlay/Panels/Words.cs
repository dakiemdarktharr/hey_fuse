using System.Globalization;
using System.Resources;
using Fuse.Contracts;

namespace Fuse.Overlay.Panels;

/// <summary>Every sentence the user reads, from Strings.resx (English) and Strings.vi.resx.</summary>
internal static class Words
{
    private static readonly ResourceManager Source = new("Fuse.Overlay.Strings", typeof(Words).Assembly);

    public static readonly CultureInfo Vietnamese = CultureInfo.GetCultureInfo("vi"), English = CultureInfo.GetCultureInfo("en");

    /// <summary>Vietnamese until the user picks a language.</summary>
    public static CultureInfo Culture { get; private set; } = Vietnamese;

    public static void Use(UiLanguage? language) => Culture = language == UiLanguage.English ? English : Vietnamese;

    public static string Get(string key, params object[] values)
    {
        var text = Source.GetString(key, Culture) ?? throw new MissingManifestResourceException($"There is no text named \"{key}\".");
        return values.Length == 0 ? text : string.Format(Culture, text, values);
    }
}

using Fuse.Contracts;

namespace Fuse.Pointing;

/// <summary>Recognizes the design apps Fuse knows, and the tool in use when the app reports one.</summary>
internal static class AppIdentity
{
    private static readonly HashSet<string> Browsers = new(StringComparer.OrdinalIgnoreCase)
    { "chrome", "msedge", "brave", "opera", "vivaldi", "firefox", "arc", "browser", "chromium", "zen", "librewolf" };

    private static readonly string[] FigmaTools =
    [
        "Move", "Hand", "Scale", "Frame", "Section", "Slice", "Rectangle", "Line", "Arrow", "Ellipse", "Polygon", "Star", "Image/video",
        "Pen", "Pencil", "Brush", "Text", "Comment", "Annotation", "Measurement", "Actions",
    ];

    public static bool IsBrowser(string process) => Browsers.Contains(process);

    /// <param name="url">The page's address when the browser reported it. It decides alone, because page titles can say anything.</param>
    public static DesignApp Identify(string process, string title, string? url)
    {
        switch (process.ToLowerInvariant())
        {
            case "powerpnt": return DesignApp.PowerPoint;
            case "blender": return DesignApp.Blender;
            // The desktop apps are the same web editors in a window of their own.
            case "figma": return DesignApp.FigmaWeb;
            case "canva": return DesignApp.Canva;
        }
        if (!IsBrowser(process)) return DesignApp.Unknown;
        if (!string.IsNullOrEmpty(url))
            return Uri.TryCreate(url, UriKind.Absolute, out var uri) && uri.Scheme is "https" or "http"
                ? IsSite(uri.Host, "figma.com") ? DesignApp.FigmaWeb : IsSite(uri.Host, "canva.com") ? DesignApp.Canva : DesignApp.Unknown
                : DesignApp.Unknown;
        // "Poster – Figma - Google Chrome", "Poster - Canva and 3 more pages - Personal - Microsoft Edge"
        foreach (var part in title.Split([" - ", " – ", " — "], StringSplitOptions.TrimEntries))
        {
            if (part == "Figma" || part.StartsWith("Figma and ", StringComparison.Ordinal)) return DesignApp.FigmaWeb;
            if (part == "Canva" || part.StartsWith("Canva and ", StringComparison.Ordinal)) return DesignApp.Canva;
        }
        return DesignApp.Unknown;
    }

    private static bool IsSite(string host, string site) =>
        host.Equals(site, StringComparison.OrdinalIgnoreCase) || host.EndsWith("." + site, StringComparison.OrdinalIgnoreCase);

    /// <param name="switchedOn">Controls reported as selected or pressed, in the order found.</param>
    public static string? ActiveTool(DesignApp app, IEnumerable<(string Kind, string Name)> switchedOn) => app switch
    {
        DesignApp.PowerPoint => switchedOn.FirstOrDefault(c => c.Kind == "Tab").Name is { } tab ? $"{tab} (ribbon tab)" : null,
        DesignApp.Canva => switchedOn.FirstOrDefault(c => c.Kind == "Tab").Name is { } panel ? $"{panel} (side panel)" : null,
        DesignApp.FigmaWeb => switchedOn.Select(c => c.Name).FirstOrDefault(n => FigmaTools.Any(t =>
            n.Equals(t, StringComparison.OrdinalIgnoreCase) || n.StartsWith(t + " tool", StringComparison.OrdinalIgnoreCase))),
        // Blender draws its own interface and reports no controls.
        _ => null,
    };
}

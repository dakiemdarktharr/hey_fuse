namespace Fuse.Contracts;

/// <summary>The browsers Fuse knows by the name of their program. One list, so no module takes a browser for something else.</summary>
public static class Browsers
{
    private static readonly HashSet<string> Known = new(StringComparer.OrdinalIgnoreCase)
    { "chrome", "msedge", "brave", "opera", "vivaldi", "firefox", "arc", "browser", "chromium", "zen", "librewolf" };

    public static bool IsBrowser(string process) => Known.Contains(process);
}

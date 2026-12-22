namespace Fuse.FreeStyle;

/// <summary>Key names FreeStyle knows and their Windows key codes.</summary>
internal static class Keys
{
    public static readonly string[] Modifiers = ["ctrl", "alt", "shift", "win"];

    private static readonly Dictionary<string, string> Aliases = new()
    {
        ["control"] = "ctrl", ["cmd"] = "ctrl", ["command"] = "ctrl", ["option"] = "alt", ["windows"] = "win", ["super"] = "win", ["meta"] = "win",
        ["return"] = "enter", ["escape"] = "esc", ["del"] = "delete", ["pgup"] = "pageup", ["pgdn"] = "pagedown", ["spacebar"] = "space",
        ["arrowup"] = "up", ["arrowdown"] = "down", ["arrowleft"] = "left", ["arrowright"] = "right", ["plus"] = "=", ["minus"] = "-", ["equal"] = "=", ["slash"] = "/",
    };

    private static readonly Dictionary<string, ushort> Codes = Build();

    /// <summary>Keys that Windows marks as extended; without the mark some apps read them as the number pad.</summary>
    private static readonly HashSet<string> Extended = ["delete", "insert", "home", "end", "pageup", "pagedown", "up", "down", "left", "right", "win"];

    /// <summary>"ctrl+shift+v" as normalized names, modifiers first. Null when a key is unknown, or there is not exactly one key besides modifiers.</summary>
    public static IReadOnlyList<string>? Combo(string text)
    {
        // "ctrl++" is Ctrl and the plus key.
        var s = text.Trim().ToLowerInvariant();
        if (s.EndsWith("++", StringComparison.Ordinal)) s = s[..^1] + "=";
        var names = s.Split('+').Select(n => Aliases.GetValueOrDefault(n, n)).ToList();
        if (names.Any(n => !Codes.ContainsKey(n)) || names.Distinct().Count() != names.Count) return null;
        var held = names.Where(Modifiers.Contains).OrderBy(n => Array.IndexOf(Modifiers, n)).ToList();
        return held.Count == names.Count - 1 ? [.. held, names.Single(n => !Modifiers.Contains(n))] : null;
    }

    public static ushort Code(string name) => Codes[name];
    public static bool IsExtended(string name) => Extended.Contains(name);

    private static Dictionary<string, ushort> Build()
    {
        var codes = new Dictionary<string, ushort>
        {
            ["ctrl"] = 0x11, ["alt"] = 0x12, ["shift"] = 0x10, ["win"] = 0x5B, ["enter"] = 0x0D, ["esc"] = 0x1B, ["tab"] = 0x09, ["space"] = 0x20,
            ["backspace"] = 0x08, ["delete"] = 0x2E, ["insert"] = 0x2D, ["home"] = 0x24, ["end"] = 0x23, ["pageup"] = 0x21, ["pagedown"] = 0x22,
            ["left"] = 0x25, ["up"] = 0x26, ["right"] = 0x27, ["down"] = 0x28,
            ["="] = 0xBB, ["-"] = 0xBD, ["/"] = 0xBF, ["\\"] = 0xDC, ["["] = 0xDB, ["]"] = 0xDD, [";"] = 0xBA, ["'"] = 0xDE, [","] = 0xBC, ["."] = 0xBE, ["`"] = 0xC0,
        };
        for (var c = 'a'; c <= 'z'; c++) codes[c.ToString()] = (ushort)(c - 'a' + 0x41);
        for (var c = '0'; c <= '9'; c++) codes[c.ToString()] = (ushort)(c - '0' + 0x30);
        for (var i = 1; i <= 12; i++) codes["f" + i] = (ushort)(0x6F + i);
        return codes;
    }
}

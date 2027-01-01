using System.Globalization;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Design;

/// <summary>Keeps what is usable in a model's review and reports what is not. Never invents content. Reports go to the log, so they never quote the review.</summary>
internal static class ReviewParser
{
    private const int MaxJson = 200_000, MaxFlaws = 5, MaxPalettes = 3, MaxColors = 6, MaxIdeas = 4, MaxWhy = 200, MaxTitle = 120, MaxFix = 400;

    public static DesignReview Parse(string json, int width, int height, Action<string> report)
    {
        if (json.Length > MaxJson) throw new FormatException("The review is too long to be real.");
        using var document = Read(json);
        var root = document.RootElement;
        if (root.ValueKind != JsonValueKind.Object) throw new FormatException("The review is not a JSON object.");

        var given = 0;
        var reasons = Reasons(root, report);
        var at = 0;
        var flaws = Items(root, "flaws", report, ref given, e => Flaw(e, reasons?.ElementAtOrDefault(at), width, height, report), () => at++)
            .OrderByDescending(f => f.Severity).ToList();
        var palettes = Items(root, "palettes", report, ref given, e => PaletteOf(e, report));
        var ideas = Items(root, "ideas", report, ref given, e => Idea(e, report));

        flaws = Cap(flaws, MaxFlaws, "flaws", report);
        palettes = Cap(palettes, MaxPalettes, "palettes", report);
        ideas = Cap(ideas, MaxIdeas, "ideas", report);

        if (flaws.Count + palettes.Count + ideas.Count == 0)
            throw new FormatException(given == 0 ? "The review is empty." : "Nothing in the review could be used.");
        return new DesignReview(ideas, palettes, flaws);
    }

    private static JsonDocument Read(string json)
    {
        var text = json.Trim();
        // Models sometimes wrap JSON in a Markdown code fence.
        if (text.StartsWith("```", StringComparison.Ordinal))
        {
            var start = text.IndexOf('\n');
            var end = text.LastIndexOf("```", StringComparison.Ordinal);
            if (start >= 0 && end > start) text = text[start..end];
        }
        try
        {
            return JsonDocument.Parse(ModelJson.Mend(text), new JsonDocumentOptions { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip });
        }
        catch (JsonException e)
        {
            throw new FormatException($"The review is not valid JSON: {e.Message}", e);
        }
    }

    private static List<T> Items<T>(JsonElement root, string name, Action<string> report, ref int given, Func<JsonElement, T?> read, Action? next = null) where T : class
    {
        var kept = new List<T>();
        if (!root.TryGetProperty(name, out var array)) return kept;
        if (array.ValueKind != JsonValueKind.Array)
        {
            given++;
            report($"\"{name}\" is not a list.");
            return kept;
        }
        foreach (var item in array.EnumerateArray())
        {
            given++;
            if (item.ValueKind != JsonValueKind.Object) report($"An entry of \"{name}\" is not an object.");
            else if (read(item) is { } value) kept.Add(value);
            next?.Invoke();
        }
        return kept;
    }

    private static List<T> Cap<T>(List<T> items, int max, string name, Action<string> report)
    {
        if (items.Count <= max) return items;
        report($"Kept {max} of {items.Count} {name}.");
        return items.GetRange(0, max);
    }

    /// <summary>
    /// The principle and reason of each flaw, in the order the flaws were written. Null when there are none, or when their number
    /// differs from the flaws', because a reason next to the wrong flaw would teach something false.
    /// </summary>
    private static List<(string Principle, string Why)>? Reasons(JsonElement root, Action<string> report)
    {
        if (!root.TryGetProperty("reasons", out var array) || array.ValueKind != JsonValueKind.Array || array.GetArrayLength() == 0) return null;
        var flaws = root.TryGetProperty("flaws", out var list) && list.ValueKind == JsonValueKind.Array ? list.GetArrayLength() : 0;
        if (array.GetArrayLength() != flaws)
        {
            report($"Dropped the reasons: {array.GetArrayLength()} for {flaws} flaws.");
            return null;
        }
        return [.. array.EnumerateArray().Select(e => e.ValueKind == JsonValueKind.Object ? (Principle(e, report), Why(e, report)) : ("", ""))];
    }

    private static string Principle(JsonElement json, Action<string> report)
    {
        var said = Text(json, "principle").ToLowerInvariant();
        if (said == "color") said = "colour";
        if (said.Length == 0 || DesignAdvisor.Principles.Contains(said)) return said;
        report($"Unknown principle of {said.Length} characters.");
        return "";
    }

    private static string Why(JsonElement json, Action<string> report)
    {
        var why = string.Join(' ', Text(json, "why").Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
        if (why.Length <= MaxWhy) return why;
        report($"Dropped a reason of {why.Length} characters.");
        return "";
    }

    private static DesignFlaw? Flaw(JsonElement json, (string Principle, string Why)? reason, int width, int height, Action<string> report)
    {
        var title = Text(json, "title");
        var fix = Text(json, "fix");
        if (title.Length == 0 || fix.Length == 0)
        {
            report("Dropped a flaw without a title or a fix.");
            return null;
        }
        // Title and fix go back to Claude when the user presses Fix. A real one is a short sentence; a page of text is not a flaw.
        if (title.Length > MaxTitle || fix.Length > MaxFix)
        {
            report($"Dropped a flaw with a title of {title.Length} and a fix of {fix.Length} characters.");
            return null;
        }
        if (Bounds(json, width, height) is not { } bounds)
        {
            report($"Dropped a flaw: its bounds are missing or outside the {width}x{height} image.");
            return null;
        }
        FlawSeverity? severity = Text(json, "severity").ToLowerInvariant() switch
        {
            "critical" => FlawSeverity.Critical,
            "major" => FlawSeverity.Major,
            "minor" => FlawSeverity.Minor,
            _ => null,
        };
        if (severity is null) report("A flaw has no usable severity; shown as minor.");
        return new DesignFlaw(title, fix, severity ?? FlawSeverity.Minor, bounds, reason?.Why ?? "", reason?.Principle ?? "");
    }

    /// <summary>[x,y,w,h] cut to the image. Null when it has no size or does not touch the image.</summary>
    private static PixelRect? Bounds(JsonElement json, int width, int height)
    {
        if (!json.TryGetProperty("bounds", out var array) || array.ValueKind != JsonValueKind.Array || array.GetArrayLength() != 4) return null;
        var n = new double[4];
        for (var i = 0; i < 4; i++)
            if (array[i].ValueKind != JsonValueKind.Number || !array[i].TryGetDouble(out n[i]) || !double.IsFinite(n[i])) return null;
        if (n[2] <= 0 || n[3] <= 0) return null;
        var left = (int)Math.Round(Math.Clamp(n[0], 0, width));
        var top = (int)Math.Round(Math.Clamp(n[1], 0, height));
        var right = (int)Math.Round(Math.Clamp(n[0] + n[2], 0, width));
        var bottom = (int)Math.Round(Math.Clamp(n[1] + n[3], 0, height));
        return right > left && bottom > top ? new PixelRect(left, top, right - left, bottom - top) : null;
    }

    private static Palette? PaletteOf(JsonElement json, Action<string> report)
    {
        var name = Text(json, "name");
        var colors = new List<PaletteColor>();
        if (json.TryGetProperty("colors", out var array) && array.ValueKind == JsonValueKind.Array)
            foreach (var color in array.EnumerateArray())
            {
                if (color.ValueKind == JsonValueKind.Object && Hex(Text(color, "hex")) is { } hex)
                    colors.Add(new PaletteColor(hex, Text(color, "role")));
                else report("Dropped a color without a valid HEX from a palette.");
            }
        if (colors.Count < 2)
        {
            report("Dropped a palette: fewer than two usable colors.");
            return null;
        }
        return new Palette(name, Cap(colors, MaxColors, "colors", report), Text(json, "why"));
    }

    /// <summary>#RGB or #RRGGBB, with or without the #, as #RRGGBB. Null for anything else.</summary>
    private static string? Hex(string value)
    {
        var digits = value.StartsWith('#') ? value[1..] : value;
        if (digits.Length is not (3 or 6) || !digits.All(char.IsAsciiHexDigit)) return null;
        if (digits.Length == 3) digits = string.Concat(digits.Select(c => $"{c}{c}"));
        return "#" + digits.ToUpper(CultureInfo.InvariantCulture);
    }

    private static LayoutIdea? Idea(JsonElement json, Action<string> report)
    {
        var title = Text(json, "title");
        if (title.Length == 0)
        {
            report("Dropped a layout idea without a title.");
            return null;
        }
        try
        {
            return new LayoutIdea(title, Text(json, "why"), SvgSanitizer.Clean(Text(json, "previewSvg"), report));
        }
        catch (FormatException e)
        {
            report($"Dropped a layout idea: {e.Message}");
            return null;
        }
    }

    private static string Text(JsonElement json, string name) =>
        json.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString()!.Trim() : "";
}

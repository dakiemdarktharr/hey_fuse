// Tries the real programs by hand. "ask" spends the signed-in Claude plan and "image codex" the ChatGPT plan.
//   Fuse.Brain.Harness ask                        one question per input line: kind|app|image.png|x,y,w,h|file;file|text (kind "route" picks it from the text, "cancel" stops it after half a second)
//   Fuse.Brain.Harness mockup source.png out-folder "note" [reference.png]    one rebuild, then one revision with the note; spends the Claude plan
//   Fuse.Brain.Harness page out-folder "request" ["change"]    one page as Fuse draws it, then one change, with times and the signs left; spends the Claude plan
//   Fuse.Brain.Harness image codex out.png "prompt" [reference.png]      "codex-cancel" stops it after 12 seconds; upright when the file name contains "portrait"
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Windows.Media.Imaging;
using Fuse.Brain;
using Fuse.Contracts;
using Fuse.Design;

Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
switch (args)
{
    case ["image", "codex" or "codex-cancel", var target, var prompt, .. var references]:
        using (var http = new HttpClient { Timeout = TimeSpan.FromMinutes(3) })
        {
            var clock = Stopwatch.StartNew();
            var generator = new CodexImageGenerator();
            generator.Diagnostic += Console.WriteLine;
            using var cancel = new CancellationTokenSource();
            if (args[1] == "codex-cancel") cancel.CancelAfter(TimeSpan.FromSeconds(12));
            var image = await generator.GenerateAsync(new ImageRequest(prompt, ImageTier.Draft, [.. references.Select(File.ReadAllBytes)], null, Portrait: target.Contains("portrait")), cancel.Token);
            File.WriteAllBytes(target, image.Png);
            using var stream = new MemoryStream(image.Png);
            var frame = BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
            Console.WriteLine($"{args[1]}, {references.Length} reference(s): {image.CostUsd?.ToString() ?? "unknown"} USD, {clock.Elapsed.TotalSeconds:0.0} s, {frame.PixelWidth}x{frame.PixelHeight}, {image.Png.Length / 1024} KB");
        }
        return 0;
    case ["mockup", var sourcePath, var folder, var note, .. var pasted]:
        await MockupAsync(sourcePath, folder, note, pasted);
        return 0;
    case ["page", var pages, var request, .. var wanted]:
        await PageAsync(pages, request, wanted);
        return 0;
    case ["ask"]:
        await AskAsync();
        return 0;
    default:
        Console.WriteLine("Usage: ask | image codex|api out.png \"prompt\" [reference.png]");
        return 1;
}

static async Task PageAsync(string folder, string request, string[] wanted)
{
    Directory.CreateDirectory(folder);
    await using var designer = new ClaudePageDesigner(svg => PageSvg.Clean(svg, Console.WriteLine), ClaudePageDesigner.Recommended with { Effort = Environment.GetEnvironmentVariable("EFFORT") ?? "low" }, signs: (svg, asked) =>
    {
        File.WriteAllText(Path.Combine(folder, "first.svg"), svg);
        return SlopCheck.Find(svg, asked);
    });
    var clock = Stopwatch.StartNew();
    designer.Diagnostic += d => Console.WriteLine($"{clock.Elapsed.TotalSeconds:0} s: {d}");
    var brief = new PageBrief(request, []);
    var page = await designer.DrawAsync(brief, new(new("Your own", "Choose what suits the product.", "<svg/>"), null, false));
    Console.WriteLine($"{clock.Elapsed.TotalSeconds:0} s: page {page.Height} high, {page.Svg.Length} chars. {page.Summary}");
    File.WriteAllText(Path.Combine(folder, "page.svg"), page.Svg);
    foreach (var left in SlopCheck.Find(page.Svg, request)) Console.WriteLine($"  left: {left}");
    if (wanted.Length == 0) return;
    clock.Restart();
    var blank = new byte[] { 137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255, 255, 255, 127, 0, 9, 251, 3, 253, 5, 67, 69, 202, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130 };
    var changed = await designer.ReviseAsync(new(brief, page, blank, wanted));
    Console.WriteLine($"{clock.Elapsed.TotalSeconds:0} s: change. {changed.Summary}");
    File.WriteAllText(Path.Combine(folder, "changed.svg"), changed.Svg);
}

static async Task AskAsync()
{
    var guides = new Dictionary<DesignApp, string> { [DesignApp.PowerPoint] = "set_text(shape, text): replace the text of a shape, named by its current text\nresize(shape, width_percent, height_percent)\nmove(shape, dx, dy): in pixels" };
    await using var brain = new ClaudeBrain(new PrintingAdvisor(), DesignAdvisor.Guide, guides);
    brain.Diagnostic += d => Console.WriteLine($"  ! {d}");
    while (Console.ReadLine() is { Length: > 0 } line)
    {
        var parts = line.Split('|', 6);
        PixelRect? region = parts[3].Length > 0 && parts[3].Split(',').Select(int.Parse).ToArray() is [var x, var y, var w, var h] ? new PixelRect(x, y, w, h) : null;
        var kind = parts[0] is "route" or "cancel" ? RequestRouter.Route(parts[5], region is not null) : Enum.Parse<RequestKind>(parts[0], ignoreCase: true);
        var request = new BrainRequest(kind, parts[5], parts[2].Length > 0 ? Load(parts[2], Enum.Parse<DesignApp>(parts[1])) : null, region,
            parts[4].Split(';', StringSplitOptions.RemoveEmptyEntries));

        Console.WriteLine($"\n== {kind}: {parts[5]}");
        var clock = Stopwatch.StartNew();
        double? first = null;
        var text = new StringBuilder();
        var other = new List<BrainEvent>();
        using var cancel = new CancellationTokenSource();
        if (parts[0] == "cancel") cancel.CancelAfter(500);
        try
        {
            await foreach (var e in brain.AskAsync(request, cancel.Token))
            {
                first ??= clock.Elapsed.TotalSeconds;
                if (e is BrainEvent.TextDelta t) text.Append(t.Text);
                else if (e is BrainEvent.SearchApproval approval)
                {
                    // A question starting with "no:" is denied, "leave:" is cancelled while asked, "slow:" is allowed after 100 seconds.
                    Console.WriteLine($"  ? search for: {approval.Query}");
                    if (parts[5].StartsWith("leave:")) { cancel.Cancel(); continue; }
                    if (parts[5].StartsWith("slow:")) await Task.Delay(TimeSpan.FromSeconds(100));
                    approval.Decide(parts[5].StartsWith("no:") ? SearchPermission.Deny : SearchPermission.Once);
                }
                else other.Add(e);
            }
        }
        catch (OperationCanceledException) { text.Append("(cancelled)"); }
        Console.WriteLine($"first {first:0.00} s, all {clock.Elapsed.TotalSeconds:0.00} s\n{text.ToString().Trim()}");
        foreach (var e in other)
            Console.WriteLine("  > " + (e is BrainEvent.Plan p ? p.Value.Summary + string.Concat(p.Value.Steps.Select(s => $"\n    {s.Action} {JsonSerializer.Serialize(s.Arguments)} {s.Description}")) : e));
    }
}

// A picture next to a .json file of [{"id":1,"kind":"Button","name":"Save","bounds":[x,y,w,h]}] gets those controls.
static ScreenContext Load(string path, DesignApp app)
{
    var png = File.ReadAllBytes(path);
    using var stream = new MemoryStream(png);
    var frame = BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
    var controls = new List<UiElement>();
    if (File.Exists(Path.ChangeExtension(path, ".json")))
    {
        using var json = JsonDocument.Parse(File.ReadAllText(Path.ChangeExtension(path, ".json")));
        foreach (var c in json.RootElement.EnumerateArray())
        {
            var b = c.GetProperty("bounds").EnumerateArray().Select(v => v.GetInt32()).ToArray();
            controls.Add(new UiElement(c.GetProperty("id").GetInt32(), c.GetProperty("kind").GetString()!, c.GetProperty("name").GetString()!, new PixelRect(b[0], b[1], b[2], b[3])));
        }
    }
    return new ScreenContext(new Screenshot(png, frame.PixelWidth, frame.PixelHeight, new PixelRect(0, 0, frame.PixelWidth, frame.PixelHeight)),
        new ForegroundApp(0, app.ToString(), Path.GetFileNameWithoutExtension(path), app, null), controls);
}

/// <summary>Shows the raw review; the Design module owns the real checks.</summary>
static async Task MockupAsync(string sourcePath, string folder, string note, string[] references)
{
    var png = File.ReadAllBytes(sourcePath);
    BitmapSource bitmap;
    using (var stream = new MemoryStream(png)) bitmap = BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
    var source = new Screenshot(png, bitmap.PixelWidth, bitmap.PixelHeight, new PixelRect(0, 0, bitmap.PixelWidth, bitmap.PixelHeight));
    Directory.CreateDirectory(folder);
    await using var brain = new ClaudeMockupBrain();
    brain.Diagnostic += d => Console.WriteLine($"  ! {d}");
    var json = new JsonSerializerOptions { WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    void Show(string name, Mockup m, double seconds)
    {
        Console.WriteLine($"{name}: {seconds:0.0} s, {m.Elements.Count} elements ({string.Join(", ", m.Elements.GroupBy(e => e.Kind).Select(g => $"{g.Count()} {g.Key}"))}), {m.Elements.Count(e => e.UsesSourcePixels)} with source pixels");
        Console.WriteLine($"  brand: {string.Join(" | ", m.Brand)}");
        File.WriteAllText(Path.Combine(folder, name + ".json"), JsonSerializer.Serialize(new { m.BackgroundHex, m.Brand, m.Elements }, json));
    }

    var clock = Stopwatch.StartNew();
    var first = await brain.RebuildAsync(source, null, "", []);
    Show("rebuild", first, clock.Elapsed.TotalSeconds);
    clock.Restart();
    var change = await brain.ReviseAsync(new MockupRevision(first, png, note, null, [], references));
    Show("revision", change.Result, clock.Elapsed.TotalSeconds);
    Console.WriteLine($"  summary: {change.Summary}");
    var before = first.Elements.ToDictionary(e => e.Id);
    Console.WriteLine($"  ids kept {change.Result.Elements.Count(e => before.ContainsKey(e.Id))}/{first.Elements.Count}, changed {change.Result.Elements.Count(e => before.TryGetValue(e.Id, out var b) && b != e)}, new {change.Result.Elements.Count(e => !before.ContainsKey(e.Id))}");
}

internal sealed class PrintingAdvisor : IDesignAdvisor
{
    private readonly DesignAdvisor _real = new();
    public PrintingAdvisor() => _real.Diagnostic += d => Console.WriteLine($"  ! review: {d}");
    public Task<string> MeasureAsync(Screenshot region, CancellationToken ct = default) => _real.MeasureAsync(region, ct);
    public DesignReview ParseReview(string json, Screenshot region)
    {
        Console.WriteLine($"  review for {region.Width}x{region.Height}: {json}");
        return _real.ParseReview(json, region);
    }
}

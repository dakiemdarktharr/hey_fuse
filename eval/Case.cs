using System.IO;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Windows.Media.Imaging;
using Fuse.Contracts;

namespace Fuse.Eval;

/// <summary>A flaw the picture was drawn with. Found when a reported flaw overlaps Bounds and its words match Says.</summary>
public sealed record Seeded(string Id, int[] Bounds, string Says, bool Critical = false);
/// <param name="Is">Exact value.</param>
/// <param name="Hue">From, to in degrees; may pass 0.</param>
public sealed record Want(string? Is = null, double? Min = null, double? Max = null, string? ContrastOn = null, double[]? Hue = null);
public sealed record Change(string Action, string Target, Dictionary<string, Want>? Args = null);
/// <param name="Points">Control ids that are right to point at. Empty means nothing is left to do, so no pointer may come.</param>
public sealed record Step(string Image, int[] Points);

/// <param name="Set">"dev" may be read and tuned on. "held" is only ever reported as totals.</param>
/// <param name="Image">In eval/designs.</param>
/// <param name="Need">Every one must be in the plan. Anything that is neither needed nor allowed counts as an extra change.</param>
public sealed record Case(
    string Id, string Set, string Type, int Runs, string Text = "", string? Image = null, string Lang = "vi", DesignApp App = DesignApp.Unknown,
    int[]? Region = null, string? Document = null, Seeded[]? Flaws = null, Change[]? Need = null, Change[]? Allow = null,
    string[]? Says = null, int[]? Points = null, int[]? Marks = null, Step[]? Steps = null);

public sealed record GotFlaw(string Title, string Fix, string Severity, int[] Bounds);
public sealed record GotStep(string Action, string Description, Dictionary<string, string> Arguments);
/// <summary>One showing of a review. Same is false when something in it is missing from, or different in, the last one.</summary>
public sealed record Shown(double At, int Flaws, int Palettes, int Ideas, bool Same);
/// <summary>One real answer, kept so scoring can be repeated without asking again. Times are seconds from the question.</summary>
/// <param name="Sketches">The drawings as Fuse shows them. Answers saved before the short notation carry them only inside Review.</param>
/// <param name="Early">When flaws were first shown, if that was before the whole review was there.</param>
public sealed record Call(
    string Id, string Set, int Run, int Turn, DateTime At, double? FirstText, double? LastText, double? Block, double All, double MeasureSeconds, double ClaudeMb,
    string Text, string? Failed, List<string> Problems, string? Review = null, List<GotFlaw>? Flaws = null, int Palettes = 0, int Ideas = 0,
    List<GotStep>? Plan = null, string? PlanSummary = null, string? PlanRejected = null, List<int[]>? Points = null, List<int[]>? Marks = null, List<string>? Other = null,
    double? Early = null, int? EarlyFlaws = null, List<string>? Sketches = null, List<Shown>? Parts = null);

public static class Files
{
    public static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping, Converters = { new JsonStringEnumConverter() },
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
    };

    public static string Root { get; } = FindRoot();
    public static List<Case> Cases() => JsonSerializer.Deserialize<List<Case>>(File.ReadAllText(Path.Combine(Root, "eval", "cases.json")), Json)!;
    public static List<Call> Calls(string file) => File.Exists(file)
        ? [.. File.ReadLines(file).Where(l => l.Length > 0).Select(l => JsonSerializer.Deserialize<Call>(l, Json)!)] : [];

    /// <summary>A question asked again counts with its last answer.</summary>
    public static IEnumerable<Call> Latest(IEnumerable<Call> calls) => calls.GroupBy(c => (c.Id, c.Run, c.Turn)).Select(g => g.Last());

    public static Screenshot Picture(string name)
    {
        var png = File.ReadAllBytes(Path.Combine(Root, "eval", "designs", name));
        var frame = BitmapFrame.Create(new MemoryStream(png), BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        return new(png, frame.PixelWidth, frame.PixelHeight, new(0, 0, frame.PixelWidth, frame.PixelHeight));
    }

    public static List<UiElement> Controls(string name)
    {
        var file = Path.Combine(Root, "eval", "designs", Path.ChangeExtension(name, ".json"));
        if (!File.Exists(file)) return [];
        using var json = JsonDocument.Parse(File.ReadAllText(file));
        return [.. json.RootElement.GetProperty("controls").EnumerateArray().Select(c =>
        {
            var b = c.GetProperty("bounds").EnumerateArray().Select(v => v.GetInt32()).ToArray();
            return new UiElement(c.GetProperty("id").GetInt32(), c.GetProperty("kind").GetString()!, c.GetProperty("name").GetString()!, new(b[0], b[1], b[2], b[3]));
        })];
    }

    private static string FindRoot()
    {
        for (var d = new DirectoryInfo(AppContext.BaseDirectory); d is not null; d = d.Parent)
            if (File.Exists(Path.Combine(d.FullName, "Fuse.slnx"))) return d.FullName;
        throw new DirectoryNotFoundException("Run this from inside the repository.");
    }
}

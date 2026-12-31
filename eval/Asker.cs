using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Fuse.Brain;
using Fuse.Contracts;
using Fuse.Design;
using Fuse.Editing;
using Fuse.Editing.PowerPoint;

namespace Fuse.Eval;

/// <summary>Asks the real Claude each case through ClaudeBrain, as the app does, and writes every answer to a file. Plans are checked, never applied.</summary>
internal static class Asker
{
    /// <summary>The user holds the keys about this long before the question is sent, and Claude starts meanwhile.</summary>
    private static readonly TimeSpan Hold = TimeSpan.FromSeconds(2);

    private static readonly Dictionary<DesignApp, Type> Actions = new()
    {
        [DesignApp.PowerPoint] = Internal("PowerPoint.PowerPointActions"), [DesignApp.FigmaWeb] = Internal("Figma.FigmaActions"), [DesignApp.Blender] = Internal("Blender.BlenderActions"),
    };

    private static Type Internal(string name) => typeof(PowerPointEditor).Assembly.GetType("Fuse.Editing." + name, throwOnError: true)!;
    private static object ActionSet(DesignApp app) => Actions[app].GetField("All", BindingFlags.Public | BindingFlags.Static)!.GetValue(null)!;

    /// <returns>Why the editor would refuse the plan, or null.</returns>
    internal static string? Refusal(EditPlan plan)
    {
        var set = ActionSet(plan.App);
        var check = set.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance).Single(m => m.Name == "Check");
        try
        {
            check.Invoke(set, [plan]);
            return null;
        }
        catch (TargetInvocationException e) when (e.InnerException is EditException refused) { return refused.Message; }
    }

    /// <param name="ids">Empty for every case. "name*3" asks three times whatever the case says.</param>
    public static async Task RunAsync(string file, int most, string[] ids)
    {
        var all = Files.Cases();
        var cases = ids.Length == 0 ? all : [.. ids.Select(id => id.Split('*')).Select(p => all.Single(c => c.Id == p[0]) is var c && p.Length > 1 ? c with { Runs = int.Parse(p[1]) } : c)];
        var left = Left(cases, Files.Calls(file));
        Console.WriteLine($"{left.Sum(x => x.Case.Steps?.Length ?? 1)} calls left, at most {most} now.");

        var advisor = new Watch();
        var problems = new List<string>();
        var guides = Actions.Keys.ToDictionary(app => app, app => (string)ActionSet(app).GetType().GetProperty("Guide")!.GetValue(ActionSet(app))!);
        await using var brain = new ClaudeBrain(advisor, DesignAdvisor.Guide, guides);
        brain.Diagnostic += problems.Add;
        advisor.Real.Diagnostic += d => problems.Add("review: " + d);
        foreach (var (c, run) in left)
        {
            var turns = c.Steps is { } steps ? steps.Select(s => (string?)s.Image).ToList() : [c.Image];
            if (turns.Count > most) break;
            most -= turns.Count;
            await brain.ResetAsync();
            await brain.WarmUpAsync();
            await Task.Delay(Hold);
            for (var turn = 0; turn < turns.Count; turn++)
            {
                problems.Clear();
                advisor.Clear();
                var call = await AskAsync(brain, c, run, turn, turns[turn], advisor, problems);
                File.AppendAllText(file, JsonSerializer.Serialize(call, Files.Json) + "\n");
                Console.WriteLine($"{c.Id} run {run} turn {turn + 1}: first {call.FirstText:0.0} s, all {call.All:0.0} s{(call.Failed is { } f ? " FAILED " + f : "")}");
            }
        }
    }

    /// <summary>What is still to be asked, round by round, so a slow hour does not land on one case.</summary>
    internal static List<(Case Case, int Run)> Left(IReadOnlyList<Case> cases, IEnumerable<Call> calls)
    {
        // One stopped between two steps of a guidance starts over: the later steps need what was said before them.
        var turns = cases.DistinctBy(c => c.Id).ToDictionary(c => c.Id, c => c.Steps?.Length ?? 1);
        var done = Files.Latest(calls).GroupBy(c => (c.Id, c.Run)).Where(g => !g.Any(IsUnasked) && g.Count() >= turns.GetValueOrDefault(g.Key.Id)).Select(g => g.Key).ToHashSet();
        return [.. Enumerable.Range(1, cases.Max(c => c.Runs)).SelectMany(run => cases.Where(c => run <= c.Runs && !done.Contains((c.Id, run))).Select(c => (Case: c, Run: run)))];
    }

    /// <summary>Claude Code reported a problem instead, such as the usage limit or no connection. Any other failure is Claude's answer and stays.</summary>
    private static bool IsUnasked(Call call) => call.Failed is { } why && Regex.IsMatch(why, @"\A\w*/\w*: ");

    private static async Task<Call> AskAsync(ClaudeBrain brain, Case c, int run, int turn, string? image, Watch advisor, List<string> problems)
    {
        var picture = image is null ? null : Files.Picture(image);
        var screen = picture is null ? null : new ScreenContext(picture, new(0, c.App.ToString(), "Design", c.App, null), Files.Controls(image!));
        var kind = c.Type switch { "review" => RequestKind.RegionSuggestions, "plan" => RequestKind.EditPlan, "guide" => RequestKind.LiveGuidance, _ => RequestKind.Question };
        PixelRect? region = c.Region is [var x, var y, var w, var h] ? new(x, y, w, h) : kind == RequestKind.RegionSuggestions ? picture!.ScreenBounds : null;
        var document = c.Document is null ? null : File.ReadAllText(Path.Combine(Files.Root, "eval", "documents", c.Document)).ReplaceLineEndings("\n").Trim();
        var request = new BrainRequest(kind, turn == 0 ? c.Text : "", screen, region, [], document);

        double? first = null, last = null, block = null, early = null;
        int? earlyFlaws = null;
        var text = new StringBuilder();
        var points = new List<int[]>();
        var marks = new List<int[]>();
        var other = new List<string>();
        DesignReview? review = null;
        var shown = new List<(double At, DesignReview Review)>();
        EditPlan? plan = null;
        string? failed = null;
        var clock = Stopwatch.StartNew();
        await foreach (var e in brain.AskAsync(request))
        {
            var now = clock.Elapsed.TotalSeconds;
            switch (e)
            {
                case BrainEvent.TextDelta t:
                    if (t.Text.Trim().Length > 0) { first ??= now; last = now; }
                    text.Append(t.Text);
                    break;
                case BrainEvent.Point p: points.Add([p.Target.ElementId ?? -1, p.Target.ImagePoint.X, p.Target.ImagePoint.Y]); break;
                case BrainEvent.Mark m: marks.Add(Box(m.Value.Bounds)); break;
                case BrainEvent.Suggestions s:
                    if (s.Review is { Flaws.Count: > 0, Palettes.Count: 0, Ideas.Count: 0 }) { early ??= now; earlyFlaws ??= s.Review.Flaws.Count; }
                    shown.Add((now, s.Review));
                    (review, block) = (s.Review, now);
                    break;
                case BrainEvent.Plan p: (plan, block) = (p.Value, now); break;
                case BrainEvent.SearchApproval s: other.Add("search: " + s.Query); s.Decide(SearchPermission.Deny); break;
                case BrainEvent.Failed f: failed = f.Detail; break;
                case BrainEvent.Completed: break;
                default: other.Add(e.GetType().Name); break;
            }
        }
        var all = clock.Elapsed.TotalSeconds;
        var parts = shown.Select(s => new Shown(s.At, s.Review.Flaws.Count, s.Review.Palettes.Count, s.Review.Ideas.Count, failed is null && IsStartOf(s.Review, review!))).ToList();
        // What was shown of a refused review is not a review.
        if (failed is not null) (review, block) = (null, null);
        return new(c.Id, c.Set, run, turn + 1, DateTime.UtcNow, first, last, block, all, advisor.Seconds, ClaudeMb(brain), text.ToString().Trim(), failed, [.. problems],
            advisor.Json, review?.Flaws.Select(f => new GotFlaw(f.Title, f.Fix, f.Severity.ToString(), Box(f.Bounds))).ToList(), review?.Palettes.Count ?? 0, review?.Ideas.Count ?? 0,
            plan?.Steps.Select(s => new GotStep(s.Action, s.Description, new(s.Arguments))).ToList(), plan?.Summary, plan is null ? null : Refusal(plan), points, marks, other, early, earlyFlaws, review?.Ideas.Select(i => i.PreviewSvg).ToList(), c.Type == "review" ? parts : null);
    }

    /// <summary>Flaws and palettes come whole, or not yet; ideas one by one in order.</summary>
    private static bool IsStartOf(DesignReview part, DesignReview whole)
    {
        static string Text<T>(IEnumerable<T> items) => JsonSerializer.Serialize(items);
        return Text(part.Flaws) == Text(whole.Flaws) && (part.Palettes.Count == 0 || Text(part.Palettes) == Text(whole.Palettes))
            && Text(part.Ideas) == Text(whole.Ideas.Take(part.Ideas.Count));
    }

    private static int[] Box(PixelRect r) => [r.X, r.Y, r.Width, r.Height];

    private static double ClaudeMb(ClaudeBrain brain)
    {
        const BindingFlags hidden = BindingFlags.NonPublic | BindingFlags.Instance;
        if (typeof(ClaudeBrain).GetField("_process", hidden)!.GetValue(brain) is not { } claude) return 0;
        var process = (Process)claude.GetType().GetField("_process", hidden)!.GetValue(claude)!;
        process.Refresh();
        return process.HasExited ? 0 : process.WorkingSet64 / 1048576.0;
    }

    /// <summary>The real advisor, keeping the raw review and how long measuring took.</summary>
    private sealed class Watch : IDesignAdvisor
    {
        public DesignAdvisor Real { get; } = new();
        public string? Json { get; private set; }
        public double Seconds { get; private set; }
        public void Clear() => (Json, Seconds) = (null, 0);
        public async Task<string> MeasureAsync(Screenshot region, CancellationToken ct = default)
        {
            var clock = Stopwatch.StartNew();
            var facts = await Real.MeasureAsync(region, ct);
            Seconds = clock.Elapsed.TotalSeconds;
            return facts;
        }
        public DesignReview ParseReview(string json, Screenshot region) => Real.ParseReview(Json = json, region);
    }
}

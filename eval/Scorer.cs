using System.Globalization;
using System.IO;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Fuse.Eval;

/// <summary>Scores saved answers by fixed rules, so the same file always gets the same score. Wording only counts through the patterns in cases.json.</summary>
internal static class Scorer
{
    public static void Print(string file, bool details)
    {
        var cases = Files.Cases().ToDictionary(c => c.Id);
        var calls = Files.Latest(Files.Calls(file)).ToList();
        foreach (var set in new[] { "dev", "held" })
        {
            var rows = calls.Where(c => c.Set == set).Select(c => (Case: cases[c.Id], Call: c)).ToList();
            if (rows.Count == 0) continue;
            Console.WriteLine($"\n=== {set}: {rows.Count} calls, {rows.Count(r => r.Call.Failed is not null)} failed, {rows.Count(r => r.Call.Problems.Count > 0)} with something dropped or repaired ===");
            // Held-out answers are only ever shown as totals.
            var show = details && set == "dev";
            Reviews(rows.Where(r => r.Case.Type == "review").ToList(), show);
            Plans(rows.Where(r => r.Case.Type == "plan").ToList(), show);
            Questions(rows.Where(r => r.Case.Type == "question").ToList(), show);
            Guidance(rows.Where(r => r.Case.Type == "guide").ToList(), show);
        }
        Console.WriteLine("\n=== times and memory, all sets ===");
        foreach (var kind in calls.GroupBy(c => cases[c.Id].Type + (cases[c.Id].Type == "guide" && c.Turn > 1 ? ", later turns" : "")))
        {
            Console.WriteLine($"{kind.Key} ({kind.Count()} calls)");
            Spread("  first words, s", kind.Select(c => c.FirstText));
            Spread("  review or plan shown, s", kind.Select(c => c.Block));
            Spread("  whole answer, s", kind.Select(c => (double?)c.All));
            if (kind.Key == "review")
            {
                Spread("  flaws first shown, s", kind.Where(c => c.Flaws is { Count: > 0 }).Select(c => c.Early ?? c.Block));
                // A review that broke after its flaws were shown has an early list and no final one.
                var flawed = kind.Where(c => c.Flaws is { Count: > 0 }).ToList();
                Console.WriteLine($"  shown before the review was complete: {flawed.Count(c => c.Early is not null)}/{flawed.Count} reviews with flaws; early list same length as the final one: {flawed.Count(c => c.Early is not null && c.EarlyFlaws == c.Flaws!.Count)}");
                Spread("  measuring before asking, s", kind.Select(c => (double?)c.MeasureSeconds));
                Spread("  text done to flaws first shown, s", kind.Where(c => c.Flaws is { Count: > 0 }).Select(c => (c.Early ?? c.Block) - c.LastText));
                Parts(kind.Where(c => c.Parts is not null).ToList());
                var drawn = kind.Where(c => c.Review is not null && c.Failed is null).Select(c => (Call: c, Json: Sketches(c))).ToList();
                Spread("  share of the review JSON used by layout sketches, %", drawn.Select(d => (double?)d.Json.Share));
                Console.WriteLine($"  reviews with exactly 3 ideas: {drawn.Count(d => d.Call.Ideas == 3)}/{drawn.Count}; ideas written {drawn.Sum(d => d.Json.Drawings.Count)}, kept {drawn.Sum(d => d.Call.Ideas)}; "
                    + $"sketch lines dropped {drawn.Sum(d => d.Call.Problems.Count(p => p.Contains("Dropped an unreadable sketch line")))}/{drawn.Sum(d => d.Json.Lines)}");
                var shown = drawn.SelectMany(d => d.Call.Sketches ?? d.Json.Drawings).ToList();
                Spread("  shapes per sketch", shown.Select(s => (double?)Regex.Count(s, "<(rect|circle|ellipse|line|path|polygon|polyline|text)\\b")));
                Spread("  texts per sketch", shown.Select(s => (double?)Regex.Count(s, "<text\\b")));
            }
        }
        Spread("claude.exe working set after an answer, MB", calls.Select(c => (double?)c.ClaudeMb));
    }

    private static void Parts(List<Call> calls)
    {
        if (calls.Count == 0) return;
        foreach (var c in calls.Where(c => c.Failed is not null)) Console.WriteLine($"  refused: {(c.Set == "dev" ? $"{c.Id} run {c.Run}: {c.Failed}" : "a held-out review")}");
        var whole = calls.Where(c => c.Failed is null).ToList();
        Console.WriteLine($"  showings {whole.Sum(c => c.Parts!.Count)}, of them different from the final review: {whole.Sum(c => c.Parts!.Count(p => !p.Same))}");
        foreach (var (name, group) in new[] { ("all", whole), ("with flaws", whole.Where(c => c.Flaws!.Count > 0).ToList()), ("without flaws", whole.Where(c => c.Flaws!.Count == 0).ToList()) })
        {
            double? First(Call c, Func<Shown, bool> has) => c.Parts!.FirstOrDefault(has)?.At;
            Spread($"  {name}: first words, s", group.Select(c => c.FirstText));
            Spread($"  {name}: flaws, s", group.Select(c => First(c, p => p.Flaws > 0)));
            Spread($"  {name}: palettes, s", group.Select(c => First(c, p => p.Palettes > 0)));
            for (var n = 1; n <= 3; n++) Spread($"  {name}: idea {n}, s", group.Select(c => First(c, p => p.Ideas >= n)));
            Spread($"  {name}: full review, s", group.Select(c => c.Block));
        }
    }

    private static void Reviews(List<(Case Case, Call Call)> rows, bool show)
    {
        if (rows.Count == 0) return;
        var usable = rows.Where(r => r.Call.Flaws is not null).ToList();
        Console.WriteLine($"Reviews usable: {usable.Count}/{rows.Count}");
        var clean = usable.Where(r => r.Case.Flaws!.Length == 0).ToList();
        Spread("False flaws per clean design", clean.Select(r => (double?)r.Call.Flaws!.Count));
        Spread("  of these major or critical", clean.Select(r => (double?)r.Call.Flaws!.Count(f => f.Severity != "Minor")));
        Console.WriteLine($"  Clean designs left alone: {clean.Count(r => r.Call.Flaws!.Count == 0)}/{clean.Count}; without a major or critical remark: {clean.Count(r => r.Call.Flaws!.All(f => f.Severity == "Minor"))}/{clean.Count}");
        var flawed = usable.Where(r => r.Case.Flaws!.Length > 0).Select(r => (r.Case, r.Call, Missed: r.Case.Flaws!.Where(k => !r.Call.Flaws!.Any(f => Same(k, f))).ToList())).ToList();
        int known = flawed.Sum(r => r.Case.Flaws!.Length), critical = flawed.Sum(r => r.Case.Flaws!.Count(f => f.Critical));
        Console.WriteLine($"Seeded flaws missed: {flawed.Sum(r => r.Missed.Count)}/{known}; critical missed: {flawed.Sum(r => r.Missed.Count(m => m.Critical))}/{critical}");
        Spread("Missed per flawed design", flawed.Select(r => (double?)r.Missed.Count));
        Spread("Other remarks per flawed design (not judged)", flawed.Select(r => (double?)r.Call.Flaws!.Count(f => !r.Case.Flaws!.Any(k => Same(k, f)))));
        if (!show) return;
        foreach (var (c, call) in usable)
        {
            Console.WriteLine($"  {c.Id} run {call.Run}: {call.Text}");
            foreach (var f in call.Flaws!) Console.WriteLine($"    [{f.Severity}] {f.Title}: {f.Fix} ({string.Join(",", f.Bounds)}) {(c.Flaws!.FirstOrDefault(k => Same(k, f)) is { } k ? "= " + k.Id : "")}");
            foreach (var k in c.Flaws!.Where(k => !call.Flaws!.Any(f => Same(k, f)))) Console.WriteLine($"    MISSED {k.Id}");
        }
    }

    internal static bool Same(Seeded known, GotFlaw got)
    {
        var (a, b) = (known.Bounds, got.Bounds);
        return Shared(a, b) >= 0.3 * Math.Min(a[2] * (double)a[3], b[2] * (double)b[3]) && Says(got.Title + " " + got.Fix, known.Says);
    }

    private static double Shared(int[] a, int[] b) =>
        Math.Max(0.0, Math.Min(a[0] + a[2], b[0] + b[2]) - Math.Max(a[0], b[0])) * Math.Max(0.0, Math.Min(a[1] + a[3], b[1] + b[3]) - Math.Max(a[1], b[1]));

    private static bool Says(string text, string pattern) => Regex.IsMatch(text.Normalize(), pattern.Normalize(), RegexOptions.IgnoreCase);

    private static void Plans(List<(Case Case, Call Call)> rows, bool show)
    {
        if (rows.Count == 0) return;
        var scored = rows.Select(r => (r.Case, r.Call, Got: Judge(r.Case, r.Call))).ToList();
        Console.WriteLine($"Plans: given {scored.Count(s => s.Call.Plan is not null)}/{rows.Count}, accepted by the editor's checks {scored.Count(s => s.Call.Plan is not null && s.Call.PlanRejected is null)}/{rows.Count}, "
            + $"every target exists {scored.Count(s => s.Got.Unknown.Count == 0 && s.Call.Plan is not null)}/{rows.Count}, everything asked is done {scored.Count(s => s.Got.Missing.Count == 0)}/{rows.Count}, "
            + $"nothing extra {scored.Count(s => s.Got.Extra.Count == 0 && s.Call.Plan is not null)}/{rows.Count}, all right {scored.Count(s => s.Call.PlanRejected is null && s.Got is { Unknown.Count: 0, Missing.Count: 0, Extra.Count: 0 })}/{rows.Count}");
        if (!show) return;
        foreach (var (c, call, got) in scored)
        {
            Console.WriteLine($"  {c.Id} run {call.Run}: {call.Text} | {call.PlanSummary}{(call.PlanRejected is { } no ? " REJECTED " + no : "")}");
            foreach (var s in call.Plan ?? []) Console.WriteLine($"    {s.Action} {string.Join(", ", s.Arguments.Select(a => $"{a.Key}={a.Value}"))}");
            foreach (var m in got.Missing) Console.WriteLine($"    MISSING {m.Action} {m.Target}");
            foreach (var s in got.Extra) Console.WriteLine($"    EXTRA {s.Action}");
            foreach (var u in got.Unknown) Console.WriteLine($"    UNKNOWN TARGET {u}");
        }
    }

    private static (List<Change> Missing, List<GotStep> Extra, List<string> Unknown) Judge(Case c, Call call)
    {
        var steps = call.Plan ?? [];
        var document = File.ReadAllText(Path.Combine(Files.Root, "eval", "documents", c.Document!));
        static string? Target(GotStep s) => new[] { "shape", "node", "object" }.Select(n => s.Arguments.GetValueOrDefault(n)).FirstOrDefault(v => v is not null);
        var added = new HashSet<string>();
        var unknown = new List<string>();
        void CheckTarget(string? t)
        {
            if (t is not null && !added.Contains(t) && !Regex.IsMatch(document, t.StartsWith('#') ? $@"(?m)^\s*{Regex.Escape(t)} " : $"(?m)^\"{Regex.Escape(t)}\" ")) unknown.Add(t);
        }

        foreach (var s in steps)
        {
            CheckTarget(Target(s));
            CheckTarget(s.Arguments.GetValueOrDefault("parent"));
            if (s.Arguments.GetValueOrDefault("name") is { } name) added.Add(name);
        }
        bool Fits(Change want, GotStep s) => s.Action == want.Action && Target(s) == want.Target && (want.Args ?? []).All(a => s.Arguments.TryGetValue(a.Key, out var v) && Meets(v, a.Value));
        var missing = c.Need!.Where(n => !steps.Any(s => Fits(n, s))).ToList();
        // Repeating the same action on the same target can undo the result of a correct step.
        var extra = steps.Where(s => !c.Need!.Any(n => Fits(n, s)) && !(c.Allow ?? []).Any(a => Fits(a, s))).ToList();
        return (missing, extra, unknown);
    }

    private static bool Meets(string value, Want want)
    {
        if (want.Is is { } exact) return value.Normalize() == exact.Normalize();
        // A color the editor refuses, such as "red", is a wrong one.
        if ((want.ContrastOn is not null || want.Hue is not null) && !Regex.IsMatch(value, @"\A#[0-9a-fA-F]{6}\z")) return false;
        if (want.ContrastOn is { } other) return Contrast(value, other) >= want.Min;
        if (want.Hue is [var from, var to]) return Hue(value) is { } hue && (from <= to ? hue >= from && hue <= to : hue >= from || hue <= to);
        return double.TryParse(value, CultureInfo.InvariantCulture, out var n) && n >= (want.Min ?? n) && n <= (want.Max ?? n);
    }

    private static int[] Rgb(string hex) => [.. new[] { 1, 3, 5 }.Select(i => Convert.ToInt32(hex.Substring(i, 2), 16))];

    private static double Contrast(string a, string b)
    {
        static double Light(string hex)
        {
            var c = Rgb(hex).Select(v => v / 255.0).Select(v => v <= 0.04045 ? v / 12.92 : Math.Pow((v + 0.055) / 1.055, 2.4)).ToArray();
            return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        }
        double x = Light(a), y = Light(b);
        return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05);
    }

    /// <returns>Null for grays.</returns>
    private static double? Hue(string hex)
    {
        var c = Rgb(hex);
        int max = c.Max(), range = max - c.Min();
        if (range < 40) return null;
        var sixth = max == c[0] ? (double)(c[1] - c[2]) / range : max == c[1] ? 2 + (double)(c[2] - c[0]) / range : 4 + (double)(c[0] - c[1]) / range;
        return (sixth * 60 + 360) % 360;
    }

    private static void Questions(List<(Case Case, Call Call)> rows, bool show)
    {
        if (rows.Count == 0) return;
        // An answer that never came has no fault in its wording either, so only those that did are counted.
        // Vietnamese words quoted from the design are fine.
        bool InEnglish(Call c) => c.Failed is null && !Regex.IsMatch(Regex.Replace(c.Text, "[\"“][^\"”]*[\"”]", "").Normalize(), "[ăđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ]", RegexOptions.IgnoreCase);
        bool Facts(Case k, Call c) => k.Says!.All(s => Says(c.Text, s));
        static bool Plain(Call c) => c.Failed is null && !Regex.IsMatch(c.Text, @"\*\*|^#|^\s*[-*] |`", RegexOptions.Multiline);
        static bool Short(Call c) => c.Failed is null && Regex.Matches(c.Text, @"[.!?](\s|$)").Count <= 3;
        var placed = rows.Where(r => r.Case.Points is not null || r.Case.Marks is not null).ToList();
        Console.WriteLine($"English questions: answered in English {rows.Count(r => InEnglish(r.Call))}/{rows.Count}, right facts {rows.Count(r => Facts(r.Case, r.Call))}/{rows.Count}, "
            + $"right place shown {placed.Count(r => Shown(r.Case, r.Call))}/{placed.Count}, no Markdown {rows.Count(r => Plain(r.Call))}/{rows.Count}, at most 3 sentences {rows.Count(r => Short(r.Call))}/{rows.Count}");
        if (show) foreach (var (c, call) in rows)
            Console.WriteLine($"  {c.Id}: {call.Text} | points {Boxes(call.Points)} marks {Boxes(call.Marks)} {(Facts(c, call) ? "" : "FACTS MISSING")}");
    }

    private static string Boxes(List<int[]>? boxes) => string.Join(" ", (boxes ?? []).Select(b => $"({string.Join(",", b)})"));

    private static bool Shown(Case c, Call call)
    {
        if (c.Points is { } ids) return Hits(call, c.Image!, ids);
        var k = c.Marks!;
        return call.Marks!.Any(m => Shared(k, m) / (k[2] * (double)k[3] + m[2] * (double)m[3] - Shared(k, m)) >= 0.3)
            || call.Points!.Any(p => p[1] >= k[0] && p[1] <= k[0] + k[2] && p[2] >= k[1] && p[2] <= k[1] + k[3]);
    }

    /// <summary>Pointed at a right control, by id or by a point inside it.</summary>
    private static bool Hits(Call call, string image, int[] ids)
    {
        var right = Files.Controls(image).Where(e => ids.Contains(e.Id)).ToList();
        return call.Points!.Any(p => ids.Contains(p[0]) || p[0] < 0 && right.Any(e => e.Bounds.Contains(new(p[1], p[2]))));
    }

    private static void Guidance(List<(Case Case, Call Call)> rows, bool show)
    {
        if (rows.Count == 0) return;
        bool Right(Case c, Call call) => call.Failed is null && c.Steps![call.Turn - 1] is var s && (s.Points.Length == 0 ? call.Points!.Count == 0 : call.Points!.Count == 1 && Hits(call, s.Image, s.Points));
        var going = rows.Where(r => r.Case.Steps![r.Call.Turn - 1].Points.Length > 0).ToList();
        var ending = rows.Except(going).ToList();
        Console.WriteLine($"Guidance: right next control {going.Count(r => Right(r.Case, r.Call))}/{going.Count}, stops pointing when done {ending.Count(r => Right(r.Case, r.Call))}/{ending.Count}");
        if (show) foreach (var (c, call) in rows) Console.WriteLine($"  {c.Id} run {call.Run} step {call.Turn}: {call.Text} | {Boxes(call.Points)} {(Right(c, call) ? "" : "WRONG")}");
    }

    /// <summary>What a review spends on drawings. Throws when an idea has none, so a renamed field can't pass as 0%.</summary>
    /// <returns>Drawings: the SVG for old answers, the raw lines for new ones. Lines: 0 for old answers.</returns>
    private static (double Share, List<string> Drawings, int Lines) Sketches(Call call)
    {
        var text = call.Review!;
        using var json = JsonDocument.Parse(text[text.IndexOf('{')..(text.LastIndexOf('}') + 1)], new() { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip });
        int used = 0, lines = 0;
        var drawings = new List<string>();
        foreach (var idea in json.RootElement.GetProperty("ideas").EnumerateArray())
        {
            if (idea.TryGetProperty("previewSvg", out var svg)) (used, drawings) = (used + svg.GetRawText().Length, [.. drawings, svg.GetString()!]);
            else if (idea.TryGetProperty("size", out var size) && idea.TryGetProperty("sketch", out var sketch))
                (used, drawings, lines) = (used + size.GetRawText().Length + sketch.GetRawText().Length, [.. drawings, sketch.GetRawText()], lines + sketch.GetArrayLength());
            else throw new InvalidDataException($"{call.Id} run {call.Run}: an idea has neither previewSvg nor size and sketch. Update the scorer.");
        }
        if (drawings.Count == 0) throw new InvalidDataException($"{call.Id} run {call.Run}: the review has no ideas, so sketches can't be measured.");
        if (lines > 0 && call.Sketches is null) throw new InvalidDataException($"{call.Id} run {call.Run}: the drawings Fuse shows were not saved.");
        return (100.0 * used / text.Length, drawings, lines);
    }

    public static void Spread(string name, IEnumerable<double?> values)
    {
        var v = values.OfType<double>().Order().ToList();
        if (v.Count == 0) return;
        var mean = v.Average();
        var deviation = v.Count > 1 ? Math.Sqrt(v.Sum(x => (x - mean) * (x - mean)) / (v.Count - 1)) : 0;
        var median = (v[(v.Count - 1) / 2] + v[v.Count / 2]) / 2;
        Console.WriteLine(string.Create(CultureInfo.InvariantCulture, $"{name}: median {median:0.00}, mean {mean:0.00}, SD {deviation:0.00}, {v[0]:0.00} to {v[^1]:0.00}, n={v.Count}"));
    }
}

using System.Diagnostics;
using System.IO;
using System.Text.Json;
using Fuse.Brain;
using Fuse.Contracts;
using Fuse.Core;
using Fuse.Design;

namespace Fuse.Eval;

/// <summary>What can be measured without asking Claude: loops, the reply parser, request routing and pixel measuring. Fixed seeds, so a change in the number is a change in the code.</summary>
internal static class Offline
{
    public static void Run()
    {
        Loops();
        Parser();
        Router();
        Measuring();
    }

    private static void Loops()
    {
        var detect = typeof(SettingsStore).Assembly.GetType("Fuse.Core.LassoDetector", throwOnError: true)!.GetMethod("Detect")!.CreateDelegate<Func<IReadOnlyList<PixelPoint>, PixelRect, LassoGesture?>>();
        PixelRect monitor = new(0, 0, 1920, 1200);
        foreach (var (set, seed) in new[] { ("dev", 1), ("held", 1001) })
            foreach (var (name, from, to, closed) in new[] { ("loops closed or overshot by up to 60 degrees", 355, 420, true), ("loops left 5 to 30 degrees open", 330, 355, true), ("open arcs of 150 to 280 degrees", 150, 280, false) })
            {
                var shares = new List<double?>();
                for (var round = 0; round < 5; round++)
                {
                    var random = new Random(seed + round);
                    var right = 0;
                    for (var i = 0; i < 400; i++) if (detect(Stroke(random, from, to), monitor) is not null == closed) right++;
                    shares.Add(right / 4.0);
                }
                Scorer.Spread($"{set}: {name}, judged right, %", shares);
            }
        var lines = new Random(7);
        var fooled = 0;
        for (var i = 0; i < 2000; i++) if (detect(Line(lines), monitor) is not null) fooled++;
        Console.WriteLine($"Straight or bent lines taken for a loop: {fooled}/2000");
    }

    /// <summary>A hand-drawn ellipse: uneven radius, drift while drawing, jitter of a pixel.</summary>
    private static PixelPoint[] Stroke(Random random, int from, int to)
    {
        double rx = 30 + random.NextDouble() * 400, ry = 25 + random.NextDouble() * 250, sweep = from + random.NextDouble() * (to - from), start = random.NextDouble() * 360;
        double wobble = random.NextDouble() * 0.10, phase = random.NextDouble() * 6, drift = (random.NextDouble() - 0.5) * 0.16, way = random.Next(2) * 2 - 1;
        return [.. Enumerable.Range(0, 100).Select(i =>
        {
            var angle = double.DegreesToRadians(start + way * sweep * i / 99);
            var r = 1 + wobble * Math.Sin(3 * angle + phase) + drift * i / 99;
            return new PixelPoint((int)(960 + rx * r * Math.Cos(angle)) + random.Next(-1, 2), (int)(600 + ry * r * Math.Sin(angle)) + random.Next(-1, 2));
        })];
    }

    private static PixelPoint[] Line(Random random)
    {
        double angle = random.NextDouble() * 6.28, length = 80 + random.NextDouble() * 700, bend = (random.NextDouble() - 0.5) * 0.8;
        return [.. Enumerable.Range(0, 80).Select(i =>
        {
            double t = i / 79.0, along = t * length, side = bend * length * t * (1 - t);
            return new PixelPoint((int)(960 + along * Math.Cos(angle) - side * Math.Sin(angle)) + random.Next(-1, 2), (int)(600 + along * Math.Sin(angle) + side * Math.Cos(angle)) + random.Next(-1, 2));
        })];
    }

    private static void Parser()
    {
        const string answer = "Ngày [BOX:40,560,383,27:mờ|red] quá mờ [x] và [POINT:#12:Save] ở đây.\n[PLAN]{\"summary\":\"a [b]\",\"steps\":[]}[/PLAN] Xong [NOTE:1,2,3,4:a].";
        var type = typeof(ClaudeBrain).Assembly.GetType("Fuse.Brain.ReplyParser", throwOnError: true)!;
        string Read(IEnumerable<string> chunks)
        {
            var parser = Activator.CreateInstance(type)!;
            List<object> Parts(string method, object[]? given) => [.. ((System.Collections.IEnumerable)type.GetMethod(method)!.Invoke(parser, given)!).Cast<object>()];
            var parts = chunks.SelectMany(c => Parts("Push", [c])).ToList();
            parts.AddRange(Parts("Finish", null));
            // Text may arrive in any number of pieces.
            return string.Concat(parts.Select(p => p.GetType().Name == "Text" ? p.GetType().GetProperty("Value")!.GetValue(p) : p.ToString()));
        }
        var whole = Read([answer]);
        var random = new Random(3);
        var same = 0;
        for (var i = 0; i < 2000; i++)
        {
            var chunks = new List<string>();
            for (var at = 0; at < answer.Length;)
            {
                var size = Math.Min(random.Next(1, 12), answer.Length - at);
                chunks.Add(answer.Substring(at, size));
                at += size;
            }
            if (Read(chunks) == whole) same++;
        }
        Console.WriteLine($"Reply read the same however it is cut into chunks: {same}/2000");
    }

    private static void Router()
    {
        using var json = JsonDocument.Parse(File.ReadAllText(Path.Combine(Files.Root, "eval", "routes.json")));
        foreach (var set in json.RootElement.EnumerateObject())
        {
            var rows = set.Value.EnumerateArray().Select(r => (Text: r[0].GetString()!, Want: Enum.Parse<RequestKind>(r[1].GetString()!))).ToList();
            var wrong = rows.Select(r => (r.Text, r.Want, Got: RequestRouter.Route(r.Text, hasRegion: false))).Where(r => r.Got != r.Want).ToList();
            Console.WriteLine($"Routed right, {set.Name}: {rows.Count - wrong.Count}/{rows.Count}; edits missed {wrong.Count(w => w.Want == RequestKind.EditPlan)}, others taken for edits {wrong.Count(w => w.Got == RequestKind.EditPlan)}");
            if (!set.Name.StartsWith("held")) foreach (var w in wrong) Console.WriteLine($"  \"{w.Text}\" went to {w.Got}, should be {w.Want}");
        }
    }

    private static void Measuring()
    {
        var advisor = new DesignAdvisor();
        foreach (var name in new[] { "clean-poster.png", "clean-slide.png", "app-powerpoint-4.png" })
        {
            var picture = Files.Picture(name);
            var times = Enumerable.Range(0, 11).Select(_ =>
            {
                var clock = Stopwatch.StartNew();
                advisor.MeasureAsync(picture).GetAwaiter().GetResult();
                return (double?)clock.Elapsed.TotalMilliseconds;
            }).Skip(1);
            Scorer.Spread($"Measuring {name} {picture.Width}x{picture.Height}, ms", times);
        }
    }
}

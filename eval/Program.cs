// Measures Fuse. See README.md.
using System.IO;
using System.Text;
using Fuse.Eval;

Console.OutputEncoding = new UTF8Encoding(false);
switch (args)
{
    case ["offline"]: Offline.Run(); return 0;
    case ["ask", var file, var most, .. var ids]: await Asker.RunAsync(file, int.Parse(most), c => ids.Length == 0 || ids.Contains(c.Id)); return 0;
    case ["score", var file, .. var rest] when File.Exists(file): Scorer.Print(file, rest is ["details"]); return 0;
    case ["count"]: Console.WriteLine(string.Join(", ", Files.Cases().GroupBy(c => c.Set).Select(g => $"{g.Key} {g.Sum(c => c.Runs * (c.Steps?.Length ?? 1))}"))); return 0;
    default: Console.WriteLine("Fuse.Eval offline | count | ask <answers.jsonl> <most calls> [case ids] | score <answers.jsonl> [details]"); return 1;
}

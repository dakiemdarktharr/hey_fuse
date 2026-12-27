using System.IO;
using Fuse.Contracts;

namespace Fuse.App.Tests;

public class DiagnosticsTests
{
    [Fact]
    public void The_report_hides_user_folders_names_quotes_and_codes()
    {
        var user = Environment.UserName;
        string[] log =
        [
            @"2026-12-15 10:00:00 Saving C:\Users\Someone Else\Pictures\poster.png failed",
            $@"2026-12-15 10:00:01 Model folder D:\Fuse\models for {user}",
            "2026-12-15 10:00:02 Window \"Q3 budget - secret.pptx\" is in front",
            "2026-12-15 10:00:03 Figma code AB12-CD34 started",
            "2026-12-15 10:00:04 Mail me at a.person@example.com",
            @"2026-12-15 10:00:05 Could not open D:\Clients\Acme merger\deck.pptx: it is in use",
            @"2026-12-15 10:00:06 Could not open \\server\Payroll 2026\list.docx",
            @"2026-12-15 10:00:06 Could not open D:\O'Neil & Sons\list.docx",
            "2026-12-15 10:00:06 Fuse can't use \"Harbour plan.png\". Drop a PNG or JPEG under 50 MB that is on this PC. (gone)",
            "2026-12-15 10:00:06 Fuse can't use \"O'Hara plan.png\". It isn't there, 'Lakeside deck' is.",
            "2026-12-15 10:00:07 Step too long (9 words), asked again: your salary is 12",
            "2026-12-15 10:00:08 claude setup: visit https://claude.ai/oauth/authorize?code=true&state=Zq81 to sign in",
            "2026-12-15 10:00:08 Web search: WebSearch {query: Project Falcon}",
        ];
        var report = Diagnostics.Report("0.3.0", [new("keys", "The keys that call Fuse are listening", false), new("claude", "Chưa có Claude Code", true, "claudePage")], log, ["AB12-CD34"]);
        Assert.Contains("Fuse 0.3.0", report);
        Assert.Contains("! claude: Chưa có Claude Code", report);
        Assert.Contains("Saving <path>", report);
        Assert.Contains("it is in use", report);
        Assert.Contains("visit <link> to sign in", report);
        foreach (var secret in new[] { "Someone", "secret.pptx", "Q3 budget", "AB12-CD34", "a.person@example.com", "Acme", "Payroll", "Neil", "Sons", "Harbour", "Hara", "plan", "Lakeside", "salary", "Falcon", "oauth", "Zq81" }) Assert.DoesNotContain(secret, report);
        if (user.Length >= 2) Assert.DoesNotContain($" for {user}", report);
    }

    [Fact]
    public void The_tail_is_the_last_lines_and_reads_a_log_that_is_open_for_writing()
    {
        var path = Path.Combine(Path.GetTempPath(), $"fuse-log-{Guid.NewGuid():N}.txt");
        try
        {
            File.WriteAllLines(path, Enumerable.Range(1, 50).Select(i => $"line {i}"));
            using var writer = new FileStream(path, FileMode.Open, FileAccess.Write, FileShare.ReadWrite);
            var tail = Diagnostics.Tail(path);
            Assert.Equal(Diagnostics.LogLines, tail.Count);
            Assert.Equal("line 50", tail[^1]);
        }
        finally
        {
            File.Delete(path);
        }
        Assert.Empty(Diagnostics.Tail(path));
    }
}

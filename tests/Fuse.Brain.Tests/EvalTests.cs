using System.IO;
using System.Text.Json;
using Fuse.Contracts;
using Fuse.Eval;

namespace Fuse.Brain.Tests;

/// <summary>The tool in eval/, without asking Claude: how it checks plans, scores saved answers and picks what is left to ask.</summary>
public sealed class EvalTests : IDisposable
{
    private const string LimitReached = "rate_limit/x: You've hit your limit";
    private readonly string _file = Path.Combine(AppContext.BaseDirectory, $"answers-{Guid.NewGuid():N}.jsonl");
    public void Dispose() => File.Delete(_file);

    private static Call Answer(string id, string text = "", string? failed = null, int run = 1, int turn = 1, List<GotStep>? plan = null) =>
        new(id, "dev", run, turn, DateTime.UnixEpoch, null, null, null, 1, 0, 0, text, failed, [], Plan: plan, Points: [], Marks: []);

    private string Score(params Call[] calls)
    {
        File.WriteAllLines(_file, calls.Select(c => JsonSerializer.Serialize(c, Files.Json)));
        var (before, said) = (Console.Out, new StringWriter());
        Console.SetOut(said);
        try { Scorer.Print(_file, details: true); }
        finally { Console.SetOut(before); }
        return said.ToString();
    }

    [Fact]
    public void Plans_are_checked_by_the_editors_own_rules()
    {
        static EditPlan Plan(string action) => new("Title", DesignApp.PowerPoint, [new("Title", action, new Dictionary<string, string> { ["shape"] = "#2", ["text"] = "Revenue" })]);
        Assert.Null(Asker.Refusal(Plan("set_text")));
        Assert.Contains("unknown action", Asker.Refusal(Plan("format_disk")));
    }

    [Fact]
    public void A_failed_answer_is_never_counted_as_right()
    {
        // Shown as far as it had come, then refused.
        var review = Answer("poster-event", failed: "not JSON") with { Early = 2, EarlyFlaws = 1, Parts = [new(2, 1, 0, 0, false)] };
        var said = Score(review, Answer("guide-chart", failed: "crash", turn: 4), Answer("en-print", failed: "crash"), Answer("plan-title", failed: "crash"));
        Assert.Contains("refused: poster-event run 1: not JSON", said);
        Assert.Contains("stops pointing when done 0/1", said);
        Assert.Contains("answered in English 0/1", said);
        Assert.Contains("no Markdown 0/1", said);
        Assert.Contains("at most 3 sentences 0/1", said);
        Assert.Contains("nothing extra 0/1", said);
    }

    [Fact]
    public void An_unknown_parent_is_a_missing_target()
    {
        GotStep add = new("add_text", "", new() { ["parent"] = "#999:1", ["x"] = "8", ["y"] = "10", ["text"] = "Demo" });
        var result = Score(Answer("plan-figma", plan: [add]));
        Assert.Contains("every target exists 0/1", result);
        Assert.Contains("UNKNOWN TARGET #999:1", result);
        add.Arguments.Remove("parent");
        Assert.Contains("every target exists 1/1", Score(Answer("plan-figma", plan: [add])));
    }

    [Fact]
    public void A_plan_that_overwrites_a_requested_value_is_not_all_right()
    {
        static GotStep Title(string text) => new("set_text", "", new() { ["shape"] = "#2", ["text"] = text });
        var right = Title("Doanh thu tăng 40%");
        Assert.Contains("all right 1/1", Score(Answer("plan-title", plan: [right])));
        var reversed = Score(Answer("plan-title", plan: [right, Title("Old")]));
        Assert.Contains("all right 0/1", reversed);
        Assert.Contains("EXTRA set_text", reversed);
        GotStep paint = new("set_material", "", new() { ["object"] = "Cube", ["color"] = "#E01010" });
        static GotStep Lift(string z) => new("move", "", new() { ["object"] = "Cube", ["z"] = z });
        Assert.Contains("EXTRA move", Score(Answer("plan-blender", plan: [paint, Lift("2"), Lift("0")])));
    }

    [Fact]
    public void A_color_that_is_not_hex_is_wrong_and_does_not_stop_the_scoring()
    {
        GotStep Paint(string color) => new("set_material", "", new() { ["object"] = "Cube", ["color"] = color });
        GotStep lift = new("move", "", new() { ["object"] = "Cube", ["z"] = "2" });
        Assert.Contains("everything asked is done 0/1", Score(Answer("plan-blender", plan: [Paint("red"), lift])));
        Assert.Contains("everything asked is done 1/1", Score(Answer("plan-blender", plan: [Paint("#E01010"), lift])));
    }

    [Fact]
    public void A_question_Claude_never_got_is_asked_again_and_scored_by_its_last_answer()
    {
        var cases = Files.Cases().Where(c => c.Id is "en-print" or "en-where-bold").ToList();
        var limit = Answer("en-print", failed: LimitReached);
        // An answer that could not be used is Claude's, so it stays.
        var damaged = Answer("en-where-bold", "Here", "Unreadable review");
        Assert.Equal(["en-print"], Asker.Left(cases, [limit, damaged]).Select(l => l.Case.Id));

        var good = Answer("en-print", "420 by 594 mm, with 3 mm of bleed.");
        Assert.Empty(Asker.Left(cases, [limit, damaged, good]));
        Assert.Contains("=== dev: 1 calls, 0 failed", Score(limit, good));
    }

    [Fact]
    public void A_guidance_stopped_between_two_steps_is_asked_again()
    {
        var guide = Files.Cases().First(c => c.Steps is { Length: > 1 }) with { Runs = 1 };
        var turns = Enumerable.Range(1, guide.Steps!.Length).Select(t => Answer(guide.Id, "Here", turn: t)).ToList();
        Assert.Single(Asker.Left([guide], turns[..^1]));
        Assert.Empty(Asker.Left([guide], turns));
    }

    [Theory]
    [InlineData("slide-axis", "cut-axis", "The axis does not start at zero")]
    [InlineData("slide-axis", "tiny-source", "The source line is too small to read")]
    [InlineData("checkout-covered", "covered-total", "The button covers the total")]
    [InlineData("checkout-covered", "faint-eta", "The delivery time has low contrast")]
    [InlineData("orders-status", "status-by-color", "Order status is shown by color alone")]
    [InlineData("flyer-price", "price-mismatch", "The new price does not match the discount")]
    [InlineData("flyer-price", "tiny-address", "The address is tiny")]
    [InlineData("dialog-cancel", "cancel-means-two", "Cancel is ambiguous here")]
    [InlineData("form-labels", "label-by-wrong-field", "Labels sit closer to the wrong field")]
    [InlineData("held-flawed-dashboard", "color-only-status", "Status relies only on color")]
    [InlineData("held-flawed-dashboard", "tiny-action", "The export link is too small to tap")]
    public void A_flaw_named_in_English_is_found(string id, string flaw, string title)
    {
        var known = Files.Cases().Single(c => c.Id == id).Flaws!.Single(f => f.Id == flaw);
        Assert.True(Scorer.Same(known, new(title, "", "Major", known.Bounds)));
        Assert.False(Scorer.Same(known, new("The checkout page said hello", "", "Major", known.Bounds)));
    }
}

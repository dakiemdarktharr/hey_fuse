using System.Diagnostics;
using System.IO;
using System.Text.Json;
using Fuse.Contracts;

namespace Fuse.Brain.Tests;

/// <summary>Runs against FakeClaude, a real child process that speaks Claude Code's protocol.</summary>
public class ClaudeBrainTests
{
    private static async Task<(int Pid, int Turn)> WhoAsync(ClaudeBrain brain, string ask = "who")
    {
        var parts = (await brain.AllAsync(TestData.Ask(ask))).TextOf().Split('/');
        return (int.Parse(parts[0]), int.Parse(parts[1]));
    }

    private static async Task<bool> IsGoneAsync(int pid)
    {
        for (var waited = Stopwatch.StartNew(); waited.Elapsed < TimeSpan.FromSeconds(15); await Task.Delay(50))
        {
            try { using var p = Process.GetProcessById(pid); if (p.HasExited) return true; }
            catch (ArgumentException) { return true; }
        }
        return false;
    }

    [Fact]
    public async Task One_process_serves_the_whole_conversation_and_closes_with_it()
    {
        var brain = TestData.Brain();
        await brain.WarmUpAsync(UiLanguage.Vietnamese);
        var first = await WhoAsync(brain);
        var second = await WhoAsync(brain);
        Assert.Equal((first.Pid, 1, 2), (second.Pid, first.Turn, second.Turn));
        await brain.DisposeAsync();
        Assert.True(await IsGoneAsync(first.Pid));
    }

    [Fact]
    public async Task The_process_gets_no_api_key_settings_or_tools_that_write()
    {
        Environment.SetEnvironmentVariable("ANTHROPIC_API_KEY", "test-value");
        Environment.SetEnvironmentVariable("CLAUDECODE", "1");
        await using var brain = TestData.Brain();
        using var start = JsonDocument.Parse(Convert.FromBase64String((await brain.AllAsync(TestData.Ask("start"))).TextOf()));
        var env = start.RootElement.GetProperty("env").EnumerateArray().Select(e => e.GetString()!).ToList();
        Assert.DoesNotContain("ANTHROPIC_API_KEY", env);
        Assert.DoesNotContain("CLAUDECODE", env);
        Assert.Contains("USERPROFILE", env, StringComparer.OrdinalIgnoreCase); // the sign-in lives there
        var args = start.RootElement.GetProperty("args").EnumerateArray().Select(a => a.GetString()!).ToList();
        Assert.Equal("claude-sonnet-5-5", args[args.IndexOf("--model") + 1]);
        Assert.Equal("WebSearch", args[args.IndexOf("--tools") + 1]);
        Assert.Equal("", args[args.IndexOf("--setting-sources") + 1]);
        Assert.DoesNotContain("--allowedTools", args); // every search has to ask
        Assert.Contains("--strict-mcp-config", args);
        Assert.Equal(Prompts.System, args[args.IndexOf("--system-prompt") + 1]); // quotes and line breaks survive the command line
        Assert.EndsWith("brain-cwd", start.RootElement.GetProperty("cwd").GetString());
    }

    [Fact]
    public async Task Vietnamese_tags_and_chunks_survive_the_round_trip()
    {
        await using var brain = TestData.Brain();
        var events = await brain.AllAsync(TestData.Ask("say Bấm [POINT:10,20:Nút]nút “Lưu” ở đây", screen: TestData.Screen()));
        Assert.Equal("Bấm nút “Lưu” ở đây", events.TextOf());
        Assert.Equal(new PixelPoint(10, 20), events.OfType<BrainEvent.Point>().Single().Target.ImagePoint);
        Assert.IsType<BrainEvent.Completed>(events[^1]);
    }

    [Fact]
    public async Task Text_after_a_web_search_starts_on_its_own_line()
    {
        await using var brain = TestData.Brain();
        Assert.Equal("Để mình tra.\nXong.", (await brain.AllAsync(TestData.Ask("search"))).TextOf());
    }

    [Fact]
    public async Task Web_searches_are_allowed_and_reported_until_the_users_files_are_in_the_conversation()
    {
        var file = Path.GetTempFileName();
        var transcript = Path.ChangeExtension(file, ".txt");
        File.Move(file, transcript);
        try
        {
            await using var brain = TestData.Brain();
            var log = new List<string>();
            brain.Diagnostic += log.Add;
            async Task<string> Ask(string text, params string[] files) => (await brain.AllAsync(TestData.Ask(text, files: files))).TextOf();

            Assert.Equal("allow", await Ask("permission WebSearch"));
            Assert.Contains("figma price", log.Single());
            Assert.Equal("deny", await Ask("permission Bash"));
            Assert.Equal("deny", await Ask("permission WebSearch", transcript));
            Assert.Equal("deny", await Ask("permission WebSearch")); // the file is still in the conversation
            await brain.ResetAsync();
            Assert.Equal("allow", await Ask("permission WebSearch"));
        }
        finally { File.Delete(transcript); }
    }

    [Fact]
    public async Task Cancelling_stops_the_answer_but_keeps_the_process_and_conversation()
    {
        await using var brain = TestData.Brain();
        var before = await WhoAsync(brain);
        using var cancel = new CancellationTokenSource();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var e in brain.AskAsync(TestData.Ask("endless"), cancel.Token)) await cancel.CancelAsync();
        });
        Assert.Equal((before.Pid, 3), await WhoAsync(brain)); // and no leftover text from the cancelled turn
    }

    [Fact]
    public async Task Leaving_the_loop_early_also_stops_the_answer()
    {
        await using var brain = TestData.Brain();
        await foreach (var e in brain.AskAsync(TestData.Ask("endless"))) break;
        Assert.Equal(2, (await WhoAsync(brain)).Turn);
    }

    [Fact]
    public async Task A_process_that_ignores_cancelling_is_killed_and_replaced_with_a_recap()
    {
        await using var brain = TestData.Brain(o => o with { InterruptTimeout = TimeSpan.FromMilliseconds(300) });
        var before = await WhoAsync(brain);
        await foreach (var e in brain.AskAsync(TestData.Ask("stubborn"))) break;
        var prompt = (await brain.AllAsync(TestData.Ask("prompt"))).TextOf().ReplaceLineEndings("\n");
        Assert.Contains($"User: who\nFuse: {before.Pid}/1", prompt);
        Assert.NotEqual(before.Pid, (await WhoAsync(brain)).Pid);
        Assert.True(await IsGoneAsync(before.Pid));
    }

    [Theory]
    [InlineData("crash", "dừng đột ngột")]
    [InlineData("garbage", "dừng đột ngột")]
    [InlineData("silent", "không phản hồi")]
    [InlineData("stop refusal", "từ chối")]
    [InlineData("stop max_tokens", "bị cắt")]
    [InlineData("error authentication_failed no_credential", "chưa đăng nhập")]
    [InlineData("error rate_limit x", "hết lượt")]
    [InlineData("error server_error connection_failed", "Không kết nối được")]
    [InlineData("error unknown x", "báo lỗi")]
    public async Task Failures_arrive_as_one_clear_event_and_the_next_question_works(string ask, string expected)
    {
        await using var brain = TestData.Brain(o => o with { SilenceTimeout = TimeSpan.FromSeconds(3) });
        var events = await brain.AllAsync(TestData.Ask(ask));
        Assert.Contains(expected, Assert.IsType<BrainEvent.Failed>(events[^1]).UserMessage);
        Assert.DoesNotContain(events, e => e is BrainEvent.Completed);
        Assert.Equal(1, (await WhoAsync(brain)).Turn);
    }

    [Fact]
    public async Task Claude_that_cannot_start_is_a_failure_the_user_can_act_on()
    {
        await using var brain = TestData.Brain(o => o with { ClaudePath = Path.Combine(AppContext.BaseDirectory, "nowhere", "claude.exe") });
        Assert.Contains("Cài lại Claude Code", Assert.IsType<BrainEvent.Failed>((await brain.AllAsync(TestData.Ask("who"))).Single()).UserMessage);
    }

    [Fact]
    public async Task Questions_asked_together_are_answered_one_after_another()
    {
        await using var brain = TestData.Brain();
        var answers = await Task.WhenAll(Enumerable.Range(0, 4).Select(_ => WhoAsync(brain)));
        Assert.Equal([1, 2, 3, 4], answers.Select(a => a.Turn).Order());
        Assert.Single(answers.Select(a => a.Pid).Distinct());
    }

    [Fact]
    public async Task A_full_conversation_starts_over_with_a_recap()
    {
        await using var brain = TestData.Brain();
        var full = await WhoAsync(brain, "full");
        Assert.Contains("User: full", (await brain.AllAsync(TestData.Ask("prompt"))).TextOf());
        Assert.NotEqual(full.Pid, (await WhoAsync(brain)).Pid);
    }

    [Fact]
    public async Task An_idle_process_is_closed_and_comes_back_when_asked()
    {
        await using var brain = TestData.Brain(o => o with { IdleTimeout = TimeSpan.FromMilliseconds(200) });
        var first = await WhoAsync(brain);
        Assert.True(await IsGoneAsync(first.Pid));
        Assert.Equal(1, (await WhoAsync(brain)).Turn);
    }

    [Fact]
    public async Task Disposing_during_an_answer_ends_it_and_the_process()
    {
        var brain = TestData.Brain();
        var pid = (await WhoAsync(brain)).Pid;
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var e in brain.AskAsync(TestData.Ask("endless"))) _ = brain.DisposeAsync().AsTask();
        });
        Assert.True(await IsGoneAsync(pid));
    }

    [Fact]
    public async Task Guidance_needs_a_goal_and_tells_claude_the_steps_already_given()
    {
        await using var brain = TestData.Brain();
        Assert.IsType<BrainEvent.Failed>((await brain.AllAsync(TestData.Ask("", RequestKind.LiveGuidance))).Single());

        await brain.AllAsync(TestData.Ask("prompt", RequestKind.LiveGuidance, TestData.Screen()));
        var second = (await brain.AllAsync(TestData.Ask("prompt", RequestKind.LiveGuidance, TestData.Screen()))).TextOf();
        Assert.Contains("Goal: prompt", second);
        Assert.Contains("Steps you already gave:", second);

        await brain.AllAsync(TestData.Ask("another goal", RequestKind.LiveGuidance, TestData.Screen()));
        Assert.DoesNotContain("Steps you already gave:", (await brain.AllAsync(TestData.Ask("prompt", RequestKind.LiveGuidance, TestData.Screen()))).TextOf());
    }

    [Fact]
    public async Task A_review_sends_the_measured_crop_and_only_the_controls_inside_it()
    {
        var advisor = new FakeAdvisor();
        await using var brain = TestData.Brain(advisor: advisor);
        var screen = TestData.Screen(elements: [new UiElement(1, "Text", "Inside", new PixelRect(-590, 210, 20, 20)), new UiElement(2, "Text", "Outside", new PixelRect(-100, 600, 20, 20))]);
        var prompt = (await brain.AllAsync(TestData.Ask("prompt", RequestKind.RegionSuggestions, screen, new PixelRect(-600, 200, 200, 100)))).TextOf();
        Assert.Contains("the area the user circled, 100x50 pixels", prompt);
        Assert.Contains("#1 Text \"Inside\" 5,5,10,10", prompt);
        Assert.DoesNotContain("Outside", prompt);
        Assert.Contains("CONTRAST 2.1:1", prompt);
        Assert.Equal((100, 50), (advisor.Measured!.Width, advisor.Measured.Height));
    }

    [Fact]
    public async Task Edit_plans_offer_actions_only_for_an_app_that_can_be_edited()
    {
        await using var brain = TestData.Brain(guides: new Dictionary<DesignApp, string> { [DesignApp.PowerPoint] = "set_text(shape, text)" });
        Assert.Contains("set_text(shape, text)", (await brain.AllAsync(TestData.Ask("prompt", RequestKind.EditPlan, TestData.Screen()))).TextOf());
        Assert.Contains("cannot edit this app directly", (await brain.AllAsync(TestData.Ask("prompt", RequestKind.EditPlan, TestData.Screen(DesignApp.Canva)))).TextOf());
    }

    [Fact]
    public async Task The_screenshot_goes_first_and_files_before_the_question()
    {
        var file = Path.Combine(Path.GetTempPath(), $"{Guid.NewGuid():N}.txt");
        await File.WriteAllTextAsync(file, "transcript");
        try
        {
            await using var brain = TestData.Brain();
            Assert.Equal("image,text,text", (await brain.AllAsync(TestData.Ask("blocks", screen: TestData.Screen(), files: file))).TextOf());
        }
        finally { File.Delete(file); }
    }
}

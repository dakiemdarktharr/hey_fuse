using System.IO;
using System.Net;
using System.Net.Http;
using Fuse.Contracts;
using Fuse.Brain;
using Fuse.Core;

namespace Fuse.App.Tests;

// Every attempt to adjust is counted once, as what it came to. "success" is said only of an editor the user really got to see.
public partial class ConductorTests
{
    private static Task Adjust(Launch fuse)
    {
        fuse.Overlay.Menu(MenuChoice.Adjust);
        return fuse.Conductor.Job;
    }

    private static readonly string[] Words = ["no_window", "covered", "no_parts", "cancelled", "error", "success"];

    /// <summary>One event, of the six words, with nothing in it but three numbers and the word.</summary>
    private static void CountedOnce(Launch fuse, string outcome, bool hasParts)
    {
        Assert.Equal([outcome], fuse.Outcomes);
        Assert.Contains(outcome, Words);
        Assert.Equal(["counting", "ms", "outcome", "parts"], fuse.Last.Keys.Order());
        Assert.InRange((long)fuse.Last["ms"], 0, 60_000);
        if (hasParts) Assert.InRange((long)fuse.Last["parts"], 1, 100);
        else Assert.Equal(0L, fuse.Last["parts"]);
    }

    [Fact]
    public async Task An_editor_that_opened_is_a_success()
    {
        using var fuse = new Launch();
        await Adjust(fuse);
        Assert.Equal(1, fuse.Opened);
        CountedOnce(fuse, "success", hasParts: true);
        Assert.DoesNotContain("error_shown", fuse.Tracked);
    }

    [Fact]
    public async Task No_window_to_adjust_is_counted_too()
    {
        using var fuse = new Launch { Window = null };
        await Adjust(fuse);
        Assert.Contains("No window", fuse.Overlay.Error);
        CountedOnce(fuse, "no_window", hasParts: false);
    }

    [Fact]
    public async Task A_covered_page_is_counted_as_covered()
    {
        using var fuse = new Launch();
        fuse.Screen.Window = 7;
        await Adjust(fuse);
        Assert.Contains("Another window", fuse.Overlay.Error);
        CountedOnce(fuse, "covered", hasParts: false);
    }

    [Fact]
    public async Task A_dialog_in_front_is_adjusted_with_only_what_is_in_it()
    {
        FakeOverlay overlay = new();
        PixelRect dialog = new(100, 100, 200, 100);
        // The reader names the dialog's main window, and lists what is visible of that one too.
        FakeScreen screen = new() { App = DesignApp.Unknown, Window = 7, Elements = [new(1, "Button", "OK", new(120, 120, 60, 30)), new(2, "Button", "Behind it", new(60, 150, 60, 30))] };
        List<object?> outcomes = [];
        using var adjuster = new PageAdjuster(overlay, screen, () => 42, () => dialog, async (_, area, ct) => RegionImage.Crop(await screen.CaptureMonitorAsync(area.Center, ct), area), _ => { }, (_, with) => outcomes.Add(with!["outcome"]))
            { NoParts = "", MainWindow = w => w == 42 ? 7 : w };
        await adjuster.AdjustAsync(default);
        Assert.Null(overlay.Error);
        Assert.Equal([AdjustOutcome.Success], outcomes);
        Assert.Equal(["OK"], overlay.Mockup!.Elements.Where(e => e.Kind == MockupKind.Button).Select(e => e.Text));
    }

    [Fact]
    public async Task A_window_that_says_nothing_about_itself_is_counted_as_no_parts()
    {
        using var fuse = new Launch();
        fuse.Screen.Elements = [];
        await Adjust(fuse);
        CountedOnce(fuse, "no_parts", hasParts: false);
    }

    public enum Stage { Handle, Bounds, CaptureAtOnce, Capture, ReadAtOnce, Read, OwnTimeout, Build, Compare, Overlay, Editor }

    private const string Secret = "Bank statement - https://bank.example/me";

    [Theory]
    [InlineData(Stage.Handle, false)]
    [InlineData(Stage.Bounds, false)]
    [InlineData(Stage.CaptureAtOnce, false)]
    [InlineData(Stage.Capture, false)]
    [InlineData(Stage.ReadAtOnce, false)]
    [InlineData(Stage.Read, false)]
    [InlineData(Stage.OwnTimeout, false)]
    [InlineData(Stage.Build, false)]
    // From here on the page is in parts, which must not make it look as if it had worked.
    [InlineData(Stage.Compare, true)]
    [InlineData(Stage.Overlay, true)]
    [InlineData(Stage.Editor, true)]
    public async Task Whatever_goes_wrong_is_an_error_and_never_a_success(Stage stage, bool hasParts)
    {
        using var fuse = new Launch();
        var failure = new IOException(Secret);
        switch (stage)
        {
            case Stage.Handle: fuse.HandleThrows = failure; break;
            case Stage.Bounds: fuse.BoundsThrows = failure; break;
            case Stage.CaptureAtOnce: fuse.CaptureThrows = failure; break;
            case Stage.Capture: fuse.Fails = failure; break;
            case Stage.ReadAtOnce: fuse.Screen.ReadThrows = failure; break;
            case Stage.Read: fuse.Screen.ReadFails = failure; break;
            // Nobody asked to stop: a part of Fuse gave up by itself.
            case Stage.OwnTimeout: fuse.Fails = new TaskCanceledException(Secret); break;
            case Stage.Build: fuse.IsPictureBroken = true; break;
            case Stage.Compare:
                // Two parts with one id: the check of what was copied before cannot be done.
                Mockup twice = new(new([], 400, 300, Monitor), "#FFFFFF", [new("same", MockupKind.Button, new(40, 40, 80, 30), "Save"), new("same", MockupKind.Text, new(200, 40, 60, 20), "Help")], []);
                fuse.Overlay.Copy(twice, twice);
                break;
            case Stage.Overlay: fuse.Overlay.RefusesMockup = true; break;
            case Stage.Editor: fuse.Overlay.BreaksMockup = true; break;
        }
        await Adjust(fuse);
        Assert.Equal(0, fuse.Opened);
        Assert.NotNull(fuse.Overlay.Error);
        CountedOnce(fuse, "error", hasParts);
        Assert.All(fuse.Events.SelectMany(e => e.With.Values), v => Assert.DoesNotContain("ank", v.ToString()));
    }

    [Fact]
    public async Task After_an_error_the_next_try_is_counted_by_itself()
    {
        using var fuse = new Launch { Fails = new IOException(Secret) };
        await Adjust(fuse);
        fuse.Fails = null;
        await Adjust(fuse);
        Assert.Equal(["error", "success"], fuse.Outcomes);
    }

    [Fact]
    public async Task A_try_taken_back_while_it_looks_is_cancelled()
    {
        var fuse = new Launch { Slow = new() };
        fuse.Overlay.Menu(MenuChoice.Adjust);
        while (fuse.Overlay.Mood != MascotMood.Thinking) await Task.Delay(5);
        fuse.Dispose();
        await fuse.Conductor.Job;
        CountedOnce(fuse, "cancelled", hasParts: false);
        Assert.Null(fuse.Overlay.Error);
    }

    [Fact]
    public async Task Every_try_that_a_newer_one_replaces_is_cancelled_even_before_it_began()
    {
        using var fuse = new Launch { Slow = new() };
        // The second waits for the first to end, and is replaced before its turn comes.
        for (var i = 0; i < 3; i++) fuse.Overlay.Menu(MenuChoice.Adjust);
        fuse.Slow.SetResult();
        await fuse.Conductor.Job;
        Assert.Equal(1, fuse.Opened);
        Assert.Equal(["cancelled", "cancelled", "success"], fuse.Outcomes);
        Assert.Null(fuse.Overlay.Error);
    }

    [Fact]
    public async Task A_try_taken_back_before_the_editor_came_up_is_cancelled_though_the_page_was_in_parts()
    {
        var fuse = new Launch();
        fuse.Overlay.Opening = new();
        fuse.Overlay.Menu(MenuChoice.Adjust);
        while (!fuse.Conductor.Job.IsCompleted && !IsOpening()) await Task.Delay(5);
        fuse.Dispose();
        await fuse.Conductor.Job;
        Assert.Equal(0, fuse.Opened);
        CountedOnce(fuse, "cancelled", hasParts: true);

        bool IsOpening() { lock (fuse.Overlay.Calls) return fuse.Overlay.Calls.Contains("opening"); }
    }

    [Fact]
    public async Task In_the_full_edition_too_every_try_is_counted()
    {
        _screen.App = DesignApp.Unknown;
        (_screen.Window, _screen.Elements) = (42, [new(1, "Button", "Save", new(40, 40, 80, 30))]);
        // The first is held back by a hanging answer, so the second is replaced before it began.
        _brain.Hang();
        _overlay.Menu(MenuChoice.Review);
        await _brain.Asked;
        _overlay.Menu(MenuChoice.Adjust);
        _overlay.Menu(MenuChoice.Adjust);
        await _conductor.Job;
        _window = null;
        _overlay.Menu(MenuChoice.Adjust);
        await _conductor.Job;
        Assert.Equal(["cancelled", "success", "no_window"], _events.Where(e => e.Name == "adjust").Select(e => (string)e.With["outcome"]));
    }

    [Fact]
    public async Task Asking_while_the_editor_is_open_is_no_attempt()
    {
        using var fuse = new Launch { IsEditing = true };
        await Adjust(fuse);
        Assert.Empty(fuse.Outcomes);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task What_leaves_the_PC_names_nothing_and_nothing_leaves_when_sharing_is_off(bool isSharing)
    {
        var folder = Path.Combine(Path.GetTempPath(), $"fuse-usage-{Guid.NewGuid():N}");
        var posted = new Posted();
        try
        {
            using (var usage = new Usage(folder, () => isSharing, "phc_test", new Dictionary<string, object>(), _ => { }, posted, timer: false))
            {
                FakeOverlay overlay = new();
                FakeScreen screen = new() { App = DesignApp.Unknown, Window = 42, Elements = [new(1, "Button", Secret, new(40, 40, 80, 30))] };
                PixelRect? window = Monitor;
                Exception? fails = null;
                using var adjuster = new PageAdjuster(overlay, screen, () => 42, () => window, (_, _, ct) => fails is { } e ? Task.FromException<Screenshot>(e) : screen.CaptureMonitorAsync(new(5, 5), ct), _ => { }, usage.Track) { NoParts = "" };
                await adjuster.AdjustAsync(default);
                fails = new IOException(Secret);
                await Assert.ThrowsAsync<IOException>(() => adjuster.AdjustAsync(default));
                window = null;
                await adjuster.AdjustAsync(default);
                await usage.SendAsync();
            }
            if (!isSharing)
            {
                Assert.Empty(posted.Bodies);
                Assert.False(Directory.Exists(folder));
                return;
            }
            var sent = posted.Bodies[0];
            foreach (var outcome in new[] { "success", "error", "no_window" }) Assert.Contains($"\"outcome\":\"{outcome}\"", sent);
            // Every one says how it was counted, apart from the numbers of older versions.
            Assert.Equal(3, sent.Split("\"counting\":2").Length - 1);
            Assert.DoesNotContain("ank", sent);
            Assert.DoesNotContain("Deck", sent);
        }
        finally
        {
            if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
        }
    }

    /// <summary>Takes the place of the internet.</summary>
    private sealed class Posted : HttpMessageHandler
    {
        public readonly List<string> Bodies = [];
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            Bodies.Add(await request.Content!.ReadAsStringAsync(ct));
            return new(HttpStatusCode.OK);
        }
    }
}

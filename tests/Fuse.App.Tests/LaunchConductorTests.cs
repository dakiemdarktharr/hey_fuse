using System.IO;
using Fuse.Contracts;
using Fuse.Brain;
using Fuse.Core;

namespace Fuse.App.Tests;

// The launch edition's one job, over the same stand-ins as the full one.
public partial class ConductorTests
{
    private sealed class Launch : IDisposable
    {
        public readonly FakeKeys Keys = new();
        public readonly FakeOverlay Overlay = new();
        public readonly FakeScreen Screen = new() { App = DesignApp.Unknown, Window = 42, Elements = [new(1, "Button", "Save", new(40, 40, 80, 30)), new(2, "Link", "Help", new(200, 40, 60, 20))] };
        public readonly List<string> Tracked = [];
        public readonly LaunchConductor Conductor;
        public PixelRect? Window = Monitor;
        public bool IsEditing;
        public Exception? Fails;
        public TaskCompletionSource? Slow;
        public Exception? HandleThrows, BoundsThrows, CaptureThrows;
        /// <summary>A window picture that is not one, so the page cannot be taken apart.</summary>
        public bool IsPictureBroken;
        public readonly List<(string Name, IReadOnlyDictionary<string, object> With)> Events = [];
        /// <summary>What an attempt to adjust came to, each time one was counted.</summary>
        public string[] Outcomes { get { lock (Tracked) return [.. Events.Where(e => e.Name == "adjust").Select(e => (string)e.With["outcome"])]; } }
        public IReadOnlyDictionary<string, object> Last { get { lock (Tracked) return Events.Last(e => e.Name == "adjust").With; } }

        /// <summary>Only what would leave the PC is kept: the same filter the real events go through.</summary>
        private void Track(string name, IReadOnlyDictionary<string, object?>? with)
        {
            lock (Tracked)
            {
                Tracked.Add(name);
                Events.Add((name, Usage.Clean(with ?? new Dictionary<string, object?>()).ToDictionary()));
            }
        }

        public Launch()
        {
            var adjuster = new PageAdjuster(Overlay, Screen, () => HandleThrows is { } h ? throw h : 42, () => BoundsThrows is { } b ? throw b : Window, (_, area, ct) => CaptureThrows is { } c ? throw c : CaptureAsync(area, ct), _ => { }, Track)
            { NoParts = LaunchConductor.NoParts };
            Conductor = new(Keys, Overlay, Screen, adjuster, () => IsEditing, e => e is WindowCaptureException w ? w.Message : null, _ => { }, Track);

            async Task<Screenshot> CaptureAsync(PixelRect area, CancellationToken ct)
            {
                if (Slow is { } slow) await slow.Task.WaitAsync(ct);
                if (Fails is { } e) throw e;
                var shot = RegionImage.Crop(await Screen.CaptureMonitorAsync(area.Center, ct), area);
                return IsPictureBroken ? shot with { Png = [1, 2, 3] } : shot;
            }
        }

        public int Opened { get { lock (Overlay.Calls) return Overlay.Calls.Count(c => c == "mockup"); } }
        public void Dispose() => Conductor.Dispose();
    }

    [Fact]
    public async Task In_the_launch_edition_a_click_or_the_keys_take_the_page_apart()
    {
        using var fuse = new Launch();
        fuse.Overlay.Menu(MenuChoice.Adjust);
        await fuse.Conductor.Job;
        Assert.True(fuse.Overlay.Mockup!.IsLive);
        Assert.Equal(1, fuse.Opened);
        Assert.Equal(MascotMood.Idle, fuse.Overlay.Mood);

        // Held and let go; a loop drawn meanwhile makes no difference.
        foreach (var end in new[] { ActivationEnd.ReleasedWithoutDrawing, ActivationEnd.LassoCompleted, ActivationEnd.MissedLoop })
        {
            fuse.Keys.Start(new(5, 5));
            Assert.Equal(MascotMood.Listening, fuse.Overlay.Mood);
            fuse.Keys.End(end);
            await fuse.Conductor.Job;
        }
        Assert.Equal(4, fuse.Opened);

        // Another key or Esc took it back.
        fuse.Keys.Start(new(5, 5));
        fuse.Keys.End(ActivationEnd.Cancelled);
        await fuse.Conductor.Job;
        Assert.Equal(4, fuse.Opened);
        Assert.Equal(MascotMood.Idle, fuse.Overlay.Mood);
        Assert.Null(fuse.Overlay.Error);
    }

    [Theory]
    [InlineData(MenuChoice.Ask)]
    [InlineData(MenuChoice.Review)]
    [InlineData(MenuChoice.Region)]
    [InlineData(MenuChoice.Terms)]
    public async Task The_launch_edition_knows_no_other_choice(MenuChoice choice)
    {
        using var fuse = new Launch();
        fuse.Overlay.Menu(choice);
        await fuse.Conductor.Job;
        Assert.Empty(fuse.Overlay.Calls);
        Assert.Equal(0, fuse.Screen.Captures);
    }

    [Fact]
    public async Task While_the_editor_is_open_calling_again_changes_nothing()
    {
        using var fuse = new Launch { IsEditing = true };
        fuse.Keys.Start(new(5, 5));
        fuse.Keys.End(ActivationEnd.ReleasedWithoutDrawing);
        fuse.Overlay.Menu(MenuChoice.Adjust);
        await fuse.Conductor.Job;
        Assert.Equal(0, fuse.Opened);
        Assert.Equal(MascotMood.Idle, fuse.Overlay.Mood);
    }

    [Fact]
    public async Task Asking_again_starts_over_and_opens_one_page()
    {
        using var fuse = new Launch { Slow = new() };
        fuse.Overlay.Menu(MenuChoice.Adjust);
        fuse.Overlay.Menu(MenuChoice.Adjust);
        fuse.Slow.SetResult();
        await fuse.Conductor.Job;
        Assert.Equal(1, fuse.Opened);
        Assert.Null(fuse.Overlay.Error);
    }

    [Fact]
    public async Task What_goes_wrong_is_said_without_naming_what_the_launch_edition_lacks()
    {
        using var fuse = new Launch();
        async Task<string> Tell()
        {
            fuse.Overlay.Error = null;
            fuse.Overlay.Menu(MenuChoice.Adjust);
            await fuse.Conductor.Job;
            Assert.DoesNotContain("Claude", fuse.Overlay.Error);
            Assert.DoesNotContain("ype \"", fuse.Overlay.Error);
            return fuse.Overlay.Error!;
        }
        fuse.Screen.Elements = [];
        Assert.Contains("browser", await Tell());
        fuse.Fails = new WindowCaptureException("The window is covered.");
        Assert.Equal("The window is covered.", await Tell());
        fuse.Fails = new IOException("secret detail");
        Assert.DoesNotContain("secret", await Tell());
        Assert.Equal(MascotMood.Confused, fuse.Overlay.Mood);
        fuse.Window = null;
        Assert.Contains("No window", await Tell());
        Assert.Equal(0, fuse.Opened);
    }

    [Fact]
    public async Task Once_closed_the_launch_edition_hears_nothing()
    {
        var fuse = new Launch();
        fuse.Dispose();
        fuse.Overlay.Menu(MenuChoice.Adjust);
        fuse.Keys.End(ActivationEnd.ReleasedWithoutDrawing);
        await fuse.Conductor.Job;
        Assert.Empty(fuse.Overlay.Calls);
    }

    [Fact]
    public void A_build_is_the_full_edition_unless_told_otherwise_and_only_the_launch_one_updates_from_GitHub()
    {
        Assert.False(Edition.IsLaunch);
        Assert.False(VelopackFeed.ReadsGitHub(isLaunch: false));
        Assert.True(VelopackFeed.ReadsGitHub(isLaunch: true));
    }
}

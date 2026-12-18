using System.IO;
using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using Fuse.Contracts;
using Fuse.Overlay.Island;
using Fuse.Overlay.Offscreen;
using Fuse.Overlay.Panels;
using Fuse.Overlay.Sounds;

namespace Fuse.Overlay.Tests;

/// <summary>Remembers what would have played. No sound reaches the speakers in tests.</summary>
internal sealed class FakeSound : ISoundPlayer
{
    public List<(SoundId Id, double Volume)> Played { get; } = [];
    public IEnumerable<SoundId> Ids => Played.Select(p => p.Id);
    public void Play(SoundId id, double volume) => Played.Add((id, volume));
}

public class SoundTests
{
    [Fact]
    public void Only_the_nine_chosen_moments_make_a_sound_each_their_own()
    {
        var expected = new Dictionary<UiMoment, SoundId>
        {
            [UiMoment.IslandHovered] = SoundId.IslandPeek,
            [UiMoment.MenuOpened] = SoundId.IslandOpen,
            [UiMoment.ReviewOpened] = SoundId.IslandExpand,
            [UiMoment.IslandClosed] = SoundId.IslandClose,
            [UiMoment.KeysHeld] = SoundId.SummonHold,
            [UiMoment.ButtonPressed] = SoundId.MenuKey,
            [UiMoment.ReviewArrived] = SoundId.AnalyzeDone,
            [UiMoment.ObjectionSent] = SoundId.ChatSend,
            [UiMoment.ObjectionAnswered] = SoundId.ChatReply,
        };
        foreach (var moment in Enum.GetValues<UiMoment>())
            Assert.Equal(expected.TryGetValue(moment, out var id) ? id : null, SoundFiles.For(moment));
        // Every sound is used, once.
        Assert.Equal(Enum.GetValues<SoundId>().Order(), expected.Values.Order());
        Assert.Equal(["analyze_done", "chat_reply", "chat_send", "island_close", "island_expand", "island_open", "island_peek", "menu_key", "summon_hold"], Enum.GetValues<SoundId>().Select(SoundFiles.Name).Order());
    }

    [Fact]
    public void A_silent_moment_never_plays_and_turning_sound_off_mutes_everything()
    {
        var player = new FakeSound();
        var settings = new SoundSettings(true, .6);
        var sounds = new Sounds.Sounds(player, () => settings);
        foreach (var moment in Enum.GetValues<UiMoment>().Where(m => SoundFiles.For(m) is null)) sounds.Play(moment);
        Assert.Empty(player.Played);
        sounds.Play(UiMoment.ButtonPressed);
        Assert.Equal([(SoundId.MenuKey, .6)], player.Played);

        settings = settings with { On = false };
        foreach (var moment in Enum.GetValues<UiMoment>()) sounds.Play(moment);
        settings = new(true, 0);
        foreach (var moment in Enum.GetValues<UiMoment>()) sounds.Play(moment);
        Assert.Single(player.Played);
        settings = new(true, 3);
        sounds.Play(UiMoment.KeysHeld);
        Assert.Equal((SoundId.SummonHold, 1.0), player.Played[^1]);
    }

    [Fact]
    public void The_built_in_sounds_all_load_and_a_missing_or_broken_one_is_named()
    {
        // Loading reads the files; nothing is played.
        Assert.Empty(new WavPlayer().Problems);
        var real = new WavPlayer();
        var broken = new WavPlayer(name => name switch
        {
            "menu_key" => null,
            "chat_reply" => new MemoryStream("not a sound"u8.ToArray()),
            _ => typeof(WavPlayer).Assembly.GetManifestResourceStream($"sound.{name}.wav"),
        });
        Assert.Equal(["menu_key.wav is missing", "chat_reply.wav cannot be read: it is not a WAV file"], broken.Problems.Order().Reverse());
        _ = real;
    }

    [Fact]
    public void Quieter_is_the_same_sound_scaled()
    {
        using var stream = typeof(WavPlayer).Assembly.GetManifestResourceStream("sound.island_open.wav")!;
        var pcm = WavPlayer.Pcm.Read(stream);
        var half = WavPlayer.Pcm.Read(new MemoryStream(pcm.Wav(.5)));
        Assert.Equal(pcm.Samples.Length, half.Samples.Length);
        var loudest = pcm.Samples.Select(s => Math.Abs((int)s)).Max();
        Assert.InRange(half.Samples.Select(s => Math.Abs((int)s)).Max(), loudest / 2 - 1, loudest / 2 + 1);
        // Silence trimmed and peaks balanced: about 0.37 s at 48 kHz, and loud.
        Assert.InRange(pcm.Samples.Length / 48000.0, .3, .45);
        Assert.True(loudest > 8000, $"Peak {loudest}");
    }

    [Fact]
    public Task A_sound_that_will_not_load_is_said_when_Fuse_starts() => Ui.RunAsync(async () =>
    {
        var player = new WavPlayer(name => name == "island_peek" ? null : typeof(WavPlayer).Assembly.GetManifestResourceStream($"sound.{name}.wav"));
        using var overlay = new FuseOverlay(new Samples.Settings(new()), null, new OffscreenStage(), player);
        var notes = new List<string>();
        overlay.Noted += notes.Add;
        await Ui.Settle();
        Assert.Contains(notes, n => n.Contains("island_peek.wav is missing"));
        Assert.Contains("island_peek", OverlayTests.PanelWords(overlay.Host.Current!));
    });
}

public partial class OverlayTests
{
    internal static string PanelWords(PanelView panel) => string.Join(" | ", Texts(panel));

    [Fact]
    public Task The_island_and_its_buttons_sound_as_they_move_and_nothing_else_does() => OnUi(async desk =>
    {
        var island = desk.Overlay.Layer.Island;
        var heard = desk.Sound;
        island.Hover(true);
        island.Hover(false);
        Assert.Equal([SoundId.IslandPeek], heard.Ids);

        desk.ClickTia();
        await Ui.Settle();
        Assert.Equal(SoundId.IslandOpen, heard.Ids.Last());
        // A keycap clicks as it is pressed down; the menu then closes.
        island.Keys[0].RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.PreviewMouseDownEvent });
        Assert.Equal(SoundId.MenuKey, heard.Ids.Last());
        island.Keys[0].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        await Ui.Settle();
        Assert.Equal([SoundId.IslandPeek, SoundId.IslandOpen, SoundId.MenuKey, SoundId.IslandClose], heard.Ids);

        // The keys light the pointer: that sound alone, the menu opens quietly; letting go closes it.
        heard.Played.Clear();
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Equal([SoundId.SummonHold], heard.Ids);
        desk.Overlay.SetCursorGlow(false);
        await Ui.Settle();
        Assert.Equal([SoundId.SummonHold, SoundId.IslandClose], heard.Ids);

        // Waiting, answering and pointing are silent; a review arriving is not.
        heard.Played.Clear();
        desk.Overlay.BeginReply();
        desk.Overlay.AppendReply("Bấm công cụ Text");
        await desk.Overlay.PointAtAsync(new(100, 300, 40, 40), "Bấm công cụ Text");
        await Ui.Settle();
        Assert.Empty(heard.Played);
        desk.Press("Tiếp");
        Assert.Empty(heard.Played);
        All<PaperButton>(desk.Panel!).Single(b => b.Text == "Tiếp").RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice, 0, MouseButton.Left) { RoutedEvent = UIElement.PreviewMouseDownEvent });
        Assert.Equal([SoundId.MenuKey], heard.Ids);
        desk.Panel!.Closed!();
        await Ui.Settle();
        heard.Played.Clear();
        desk.Overlay.BeginReply();
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        desk.Overlay.ShowReview(Samples.Review, Samples.Region);
        await Ui.Settle();
        // The island grows from the wait into the review.
        Assert.Equal([SoundId.AnalyzeDone, SoundId.IslandExpand], heard.Ids);

        // Sound off: nothing at all.
        heard.Played.Clear();
        desk.Panel!.Closed!();
        await Ui.Settle();
        await desk.Settings.SaveAsync(desk.Settings.Current with { SoundEnabled = false });
        // The review island shrinking back made its sound before the switch.
        heard.Played.Clear();
        island.Hover(true);
        desk.ClickTia();
        desk.Overlay.SetCursorGlow(true);
        await Ui.Settle();
        Assert.Empty(heard.Played);
    });

    [Fact]
    public void Settings_turn_sound_off_and_pick_how_loud() => Ui.Run(() =>
    {
        var settings = new Samples.Settings(new(UiLanguage.Vietnamese));
        var window = new SettingsWindow(settings);
        UIElement Content()
        {
            var content = (UIElement)window.Content;
            content.Measure(new(500, 1400));
            content.Arrange(new(content.DesiredSize));
            return content;
        }
        static string Id(DependencyObject d) => System.Windows.Automation.AutomationProperties.GetAutomationId(d);
        PaperButton Level(string id) => All<PaperButton>(Content()).Single(b => Id(b) == id);

        // On by default, at the normal loudness.
        Assert.True(All<PaperCheck>(Content()).Single(c => Id(c) == "SoundEnabled").IsChecked);
        Assert.True(Level("SoundNormal").IsSelected);
        Level("SoundQuiet").RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        Assert.Equal(.4, settings.Current.SoundVolume);
        Assert.True(Level("SoundQuiet").IsSelected);
        Assert.False(Level("SoundNormal").IsSelected);

        // Off: the loudness goes away with it, and comes back as it was.
        All<PaperCheck>(Content()).Single(c => Id(c) == "SoundEnabled").IsChecked = false;
        Assert.False(settings.Current.SoundEnabled);
        Assert.DoesNotContain(All<PaperButton>(Content()), b => Id(b).StartsWith("Sound"));
        All<PaperCheck>(Content()).Single(c => Id(c) == "SoundEnabled").IsChecked = true;
        Assert.True(Level("SoundQuiet").IsSelected);
        window.Close();
    });

    [Fact]
    public Task An_island_sound_comes_as_the_wind_up_ends_not_when_the_move_starts() => Ui.RunAsync(async () =>
    {
        using var desk = new Desk();
        desk.Stage.MotionEnabled = true;
        var island = desk.Overlay.Layer.Island;
        island.MotionEnabled = true;
        island.Hover(true);
        Assert.Empty(desk.Sound.Played);
        var windUp = IslandView.WindUp(IslandView.IdleSize, IslandView.HoverSize);
        // The old content goes in two frames, then the 60 ms pull up into the edge; the sound comes with the drop.
        Assert.InRange(windUp.TotalMilliseconds, 80, 120);
        await Task.Delay(windUp + TimeSpan.FromMilliseconds(120));
        await Ui.Settle();
        Assert.Equal([SoundId.IslandPeek], desk.Sound.Ids);
    });
}

namespace Fuse.Contracts;

/// <summary>Fuse speaks English only, and understands what is typed or said in Vietnamese too. Kept so older settings files still read.</summary>
public enum UiLanguage { Vietnamese, English }

/// <summary>A single key that summons Fuse like Ctrl+Win+Alt, for hands that can't hold three keys or keyboards without a Menu key.</summary>
public enum SummonKey { None, CapsLock, RightCtrl, RightAlt, ScrollLock, Pause }

/// <summary>The edge of the screen the island grows out of.</summary>
public enum ScreenEdge { Top, Bottom, Left, Right }

/// <param name="IslandEdge">Where the user dragged the island to.</param>
/// <param name="IslandAt">How far along that edge it sits, 0 to 1 from the left or the top.</param>
/// <param name="Language">Null until the first launch. Fuse speaks English; a file from before that says Vietnamese is read as English.</param>
/// <param name="SummonKey">Held alone, it works like holding Ctrl+Win+Alt; the key's own job is suppressed only while Fuse uses it.</param>
/// <param name="KeepBrand">Remembers each project's brand (colours, fonts, logos as words, never pictures) on this PC so reviews and rebuilds keep it.</param>
/// <param name="TutorialDone">The first-launch practice was finished or skipped.</param>
/// <param name="ShareUsage">
/// Sends anonymous usage events (which feature, how long, what failed, where people stop) to improve the Beta. Never pictures,
/// screen text, questions, file or window names. On by default for the Beta, off in Settings.
/// </param>
/// <param name="SoundEnabled">Plays Fuse's short sounds (island, summon, menu keys, results, objections).</param>
/// <param name="SoundVolume">0 to 1; the overlay clamps values outside that range.</param>
/// <param name="KeepSkillLog">Counts flaw principles (names and numbers only, never images or text) on this PC so reviews can say when a mistake repeats.</param>
public sealed record FuseSettings(
    UiLanguage? Language = null,
    bool VoiceEnabled = false,
    bool SaveScreenshots = false,
    string? ScreenshotFolder = null,
    bool MenuKeyEnabled = true,
    bool StartWithWindows = true,
    bool KeepSkillLog = false,
    SummonKey SummonKey = SummonKey.None,
    bool KeepBrand = true,
    bool TutorialDone = false,
    bool ShareUsage = true,
    bool SoundEnabled = true,
    double SoundVolume = 0.8,
    ScreenEdge IslandEdge = ScreenEdge.Top,
    double IslandAt = 0.5);

public interface ISettingsStore
{
    FuseSettings Current { get; }
    event Action<FuseSettings>? Changed;
    Task SaveAsync(FuseSettings settings, CancellationToken ct = default);
}

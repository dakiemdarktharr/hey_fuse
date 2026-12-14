namespace Fuse.Contracts;

public enum UiLanguage { Vietnamese, English }

/// <param name="Language">Null until the user picks one on first launch.</param>
public sealed record FuseSettings(
    UiLanguage? Language = null,
    bool VoiceEnabled = false,
    bool SaveScreenshots = false,
    string? ScreenshotFolder = null,
    bool MenuKeyEnabled = true,
    bool StartWithWindows = false);

public interface ISettingsStore
{
    FuseSettings Current { get; }
    event Action<FuseSettings>? Changed;
    Task SaveAsync(FuseSettings settings, CancellationToken ct = default);
}

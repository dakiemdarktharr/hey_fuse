namespace Fuse.Contracts;

/// <summary>Local speech. Nothing here opens the microphone or loads a model while voice is off in settings.</summary>
public interface IVoice : IAsyncDisposable
{
    event Action? WakeWordHeard;
    event Action<string>? PartialTranscript;
    Task EnableAsync(UiLanguage language, CancellationToken ct = default);
    Task DisableAsync();
    Task StartListeningAsync(CancellationToken ct = default);
    Task<string> StopListeningAsync(CancellationToken ct = default);
    Task SpeakAsync(string text, CancellationToken ct = default);
}

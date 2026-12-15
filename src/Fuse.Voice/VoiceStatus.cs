namespace Fuse.Voice;

public enum VoiceState { Off, Downloading, Loading, Ready, Failed }

/// <summary>
/// The voice models' state. <paramref name="Percent"/> is set while bytes are downloading (null while existing
/// files are being checked). <paramref name="Problem"/> is the user-language message of the last failure.
/// </summary>
public sealed record VoiceStatus(VoiceState State, double? Percent, string? Problem);

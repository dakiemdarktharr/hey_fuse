namespace Fuse.Voice;

/// <summary>A voice failure with a message that can be shown to the user. Text input keeps working.</summary>
public sealed class VoiceException(string message, Exception? inner = null) : Exception(message, inner);

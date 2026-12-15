namespace Fuse.Brain;

/// <summary>What the diagnostics panel shows about Claude Code.</summary>
/// <param name="Found">claude.exe exists where Fuse looks for it.</param>
/// <param name="Version">Such as "2.1.346"; null when it could not be read.</param>
/// <param name="SignedIn">Null when Claude Code did not say.</param>
/// <param name="Problem">What went wrong, in English for the log and report; null when all was read.</param>
public sealed record ClaudeCodeStatus(bool Found, string? Version, bool? SignedIn, string? Problem);

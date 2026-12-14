using System.IO;

namespace Fuse.Brain;

public sealed record BrainOptions
{
    /// <summary>Null looks for the installed Claude Code.</summary>
    public string? ClaudePath { get; init; }
    /// <summary>Where the child process runs. Kept empty, so no project instructions are picked up.</summary>
    public string WorkingDirectory { get; init; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Fuse", "brain");
    public string Model { get; init; } = "claude-sonnet-5-5";
    public string Effort { get; init; } = "low";
    /// <summary>A turn fails when Claude sends nothing at all for this long.</summary>
    public TimeSpan SilenceTimeout { get; init; } = TimeSpan.FromSeconds(90);
    /// <summary>How long a cancelled turn may take to stop before the process is killed.</summary>
    public TimeSpan InterruptTimeout { get; init; } = TimeSpan.FromSeconds(3);
    /// <summary>The process is closed after this long without a question, to free its memory.</summary>
    public TimeSpan IdleTimeout { get; init; } = TimeSpan.FromMinutes(10);
    /// <summary>Past this, the next question starts a new conversation with a short recap; every screenshot adds about 3000 tokens.</summary>
    public int ContextTokenLimit { get; init; } = 150_000;
}

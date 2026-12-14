namespace Fuse.Editing.Tests;

/// <summary>Opens a real app on this PC, so it only runs when FUSE_LIVE names that app, such as FUSE_LIVE=powerpoint.</summary>
public sealed class LiveFactAttribute : FactAttribute
{
    public LiveFactAttribute(string app) => Skip = Reason(app);

    internal static string? Reason(string app) =>
        (Environment.GetEnvironmentVariable("FUSE_LIVE") ?? "").Split(',').Contains(app) ? null : $"Set FUSE_LIVE={app} to run this in the real app.";
}

public sealed class LiveTheoryAttribute : TheoryAttribute
{
    public LiveTheoryAttribute(string app) => Skip = LiveFactAttribute.Reason(app);
}

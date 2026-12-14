namespace Fuse.Editing.Tests;

/// <summary>Opens a real app on this PC, so it only runs when FUSE_LIVE names that app, such as FUSE_LIVE=powerpoint.</summary>
public sealed class LiveFactAttribute : FactAttribute
{
    public LiveFactAttribute(string app)
    {
        if (!(Environment.GetEnvironmentVariable("FUSE_LIVE") ?? "").Split(',').Contains(app)) Skip = $"Set FUSE_LIVE={app} to run this in the real app.";
    }
}

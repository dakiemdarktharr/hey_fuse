using System.Reflection;

namespace Fuse.App;

/// <summary>
/// Which Fuse this build is, chosen with <c>-p:FuseEdition=Launch</c>. The launch edition is the public one: the island and Adjust page,
/// with no Claude, voice, editing or anything else running. The full edition has everything and never updates itself from GitHub, where
/// only the launch edition is published.
/// </summary>
internal static class Edition
{
    public static bool IsLaunch { get; } = typeof(Edition).Assembly.GetCustomAttributes<AssemblyMetadataAttribute>().Any(a => a is { Key: "FuseEdition", Value: "Launch" });
}

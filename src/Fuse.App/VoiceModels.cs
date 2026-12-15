using System.IO;

namespace Fuse.App;

/// <summary>
/// Where the voice models live. An update replaces the whole program folder, so in an installed Fuse they sit next to it,
/// on the same drive, and go only when Fuse is uninstalled.
/// </summary>
internal static class VoiceModels
{
    public const string FolderVariable = "FUSE_VOICE_MODELS";

    /// <param name="chosen">The FUSE_VOICE_MODELS value, which always wins.</param>
    /// <param name="programFolder">The folder Fuse.exe runs from.</param>
    /// <param name="installFolder">The installation that holds the program folder, or null when Fuse is not installed.</param>
    public static string Folder(string? chosen, string programFolder, string? installFolder) =>
        !string.IsNullOrEmpty(chosen) ? chosen : Path.Combine(installFolder ?? programFolder, "models");

    /// <summary>
    /// Moves models downloaded by an earlier version into the program folder to <paramref name="folder"/>, which takes no
    /// copying on the same drive. Returns the folder to use: the old one if moving failed, so nothing is downloaded twice.
    /// </summary>
    public static string MoveOld(string programFolder, string folder, Action<string> log)
    {
        var old = Path.Combine(programFolder, "models");
        if (Path.GetFullPath(old) == Path.GetFullPath(folder) || !Directory.Exists(old) || !Directory.EnumerateFileSystemEntries(old).Any()) return folder;
        if (Directory.Exists(folder) && Directory.EnumerateFileSystemEntries(folder).Any())
        {
            log($"Voice models: both {old} and {folder} hold models; using {folder}.");
            return folder;
        }
        try
        {
            if (Directory.Exists(folder)) Directory.Delete(folder);
            Directory.Move(old, folder);
            log($"Voice models: moved from {old} to {folder}.");
            return folder;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            log($"Voice models: could not move them from {old} to {folder}, so the old folder is used, and the next update will remove it. {e.Message}");
            return old;
        }
    }
}

using System.IO;
using System.Security.AccessControl;
using System.Security.Principal;

namespace Fuse.App;

/// <summary>
/// Who may change Fuse's own program files. The usual folder is the user's alone, but one chosen on another drive can be open to every
/// account on the PC, and whoever changes Fuse.exe there runs as this user the next time Windows starts.
/// </summary>
internal static class InstallFolder
{
    private const FileSystemRights Changes = FileSystemRights.WriteData | FileSystemRights.AppendData | FileSystemRights.Delete
        | FileSystemRights.DeleteSubdirectoriesAndFiles | FileSystemRights.ChangePermissions | FileSystemRights.TakeOwnership;

    private static readonly SecurityIdentifier[] Everyone =
        [new(WellKnownSidType.WorldSid, null), new(WellKnownSidType.AuthenticatedUserSid, null), new(WellKnownSidType.BuiltinUsersSid, null)];

    public static bool IsOpenToOthers(string folder) => new DirectoryInfo(folder).GetAccessControl(AccessControlSections.Access)
        .GetAccessRules(true, true, typeof(SecurityIdentifier)).Cast<FileSystemAccessRule>()
        .Any(r => r.AccessControlType == AccessControlType.Allow && (r.FileSystemRights & Changes) != 0 && Everyone.Contains(r.IdentityReference));

    /// <summary>Leaves the folder and all in it to this user, administrators and Windows.</summary>
    public static void KeepToUser(string folder)
    {
        using var me = WindowsIdentity.GetCurrent();
        var only = new DirectorySecurity();
        only.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);
        foreach (var who in new[] { me.User!, new(WellKnownSidType.BuiltinAdministratorsSid, null), new(WellKnownSidType.LocalSystemSid, null) })
            only.AddAccessRule(new(who, FileSystemRights.FullControl, InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));
        new DirectoryInfo(folder).SetAccessControl(only);
    }
}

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
    private const int GenericAllOrWrite = 0x50000000;

    /// <summary>Who may change Fuse besides the user: Windows, administrators, Windows' own installer, and whoever made or owns a file, which only those can have done.</summary>
    private static readonly string[] Trusted =
        ["S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464", "S-1-3-0", "S-1-3-4"];

    /// <summary>Sandboxed apps. Windows asks for the rights of the account they run as too, so such an entry lets no other account in.</summary>
    private const string Sandboxed = "S-1-15-";

    public static bool IsOpenToOthers(string folder)
    {
        using var me = WindowsIdentity.GetCurrent();
        var security = new RawSecurityDescriptor(new DirectoryInfo(folder).GetAccessControl(AccessControlSections.Access | AccessControlSections.Owner).GetSecurityDescriptorBinaryForm(), 0);
        bool IsTrusted(SecurityIdentifier? who) => who is not null && (who == me.User || Trusted.Contains(who.Value) || who.Value.StartsWith(Sandboxed, StringComparison.Ordinal));
        // An owner may always change who may do what, and no list at all lets everyone do everything.
        return !IsTrusted(security.Owner) || security.DiscretionaryAcl is not { } list || list.Cast<GenericAce>().Any(ace => ace switch
        {
            QualifiedAce { AceQualifier: AceQualifier.AccessDenied } => false,
            CommonAce { AceType: AceType.AccessAllowed } allow => (allow.AccessMask & ((int)Changes | GenericAllOrWrite)) != 0 && !IsTrusted(allow.SecurityIdentifier),
            _ => true, // unusual here, and nothing Fuse can read as safe
        });
    }

    /// <summary>Leaves the folder and all in it to this user, administrators and Windows.</summary>
    public static void KeepToUser(string folder)
    {
        using var me = WindowsIdentity.GetCurrent();
        var only = new DirectorySecurity();
        only.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);
        foreach (var who in new[] { me.User!, new(WellKnownSidType.BuiltinAdministratorsSid, null), new(WellKnownSidType.LocalSystemSid, null) })
            only.AddAccessRule(new(who, FileSystemRights.FullControl, InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));
        new DirectoryInfo(folder).SetAccessControl(only);
        // Still open means that someone else owns it, which the rights just given let this user change.
        if (!IsOpenToOthers(folder)) return;
        var owned = new DirectorySecurity();
        owned.SetOwner(me.User!);
        new DirectoryInfo(folder).SetAccessControl(owned);
    }
}

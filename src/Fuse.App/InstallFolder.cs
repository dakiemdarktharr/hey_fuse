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

    /// <summary>Whether someone else can change the folder or anything in it.</summary>
    public static bool IsOpenToOthers(string folder)
    {
        using var me = WindowsIdentity.GetCurrent();
        try
        {
            foreach (var item in Walk(new DirectoryInfo(folder)))
            {
                try
                {
                    // Fuse puts no links in there, and what one leads to may be anyone's.
                    if (item.FullName != folder && IsLink(item) || IsOpen(item, me.User!)) return true;
                }
                catch (Exception x) when (x is FileNotFoundException or DirectoryNotFoundException && item.FullName != folder)
                {
                    // Gone since it was listed, as during an update. The folder itself has to be there.
                }
            }
            return false;
        }
        catch (UnauthorizedAccessException)
        {
            return true; // not even to be read by this user, so someone else decides about it
        }
    }

    private static bool IsLink(FileSystemInfo item) => item.Attributes.HasFlag(FileAttributes.ReparsePoint);

    /// <summary>The folder and then all in it, each before what it holds. Links are given and not followed.</summary>
    private static IEnumerable<FileSystemInfo> Walk(DirectoryInfo folder)
    {
        yield return folder;
        foreach (var item in folder.EnumerateFileSystemInfos("*", new EnumerationOptions { AttributesToSkip = 0, IgnoreInaccessible = false }))
        {
            if (item is DirectoryInfo inner && !IsLink(inner))
                foreach (var deeper in Walk(inner)) yield return deeper;
            else yield return item;
        }
    }

    private static bool IsOpen(FileSystemInfo item, SecurityIdentifier me)
    {
        const AccessControlSections asked = AccessControlSections.Access | AccessControlSections.Owner;
        FileSystemSecurity rules = item is DirectoryInfo inner ? inner.GetAccessControl(asked) : ((FileInfo)item).GetAccessControl(asked);
        var security = new RawSecurityDescriptor(rules.GetSecurityDescriptorBinaryForm(), 0);
        bool IsTrusted(SecurityIdentifier? who) => who is not null && (who == me || Trusted.Contains(who.Value) || who.Value.StartsWith(Sandboxed, StringComparison.Ordinal));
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
        // What is still open has rules of its own, or another owner.
        foreach (var item in Walk(new DirectoryInfo(folder)))
        {
            // Not deleted: it may be the user's own, such as models kept on another drive.
            if (IsLink(item) && item.FullName != folder)
                throw new IOException($"Fuse can't lock its folder: \"{item.Name}\" in it leads to another place. Remove it, then try again.");
            if (!MayBeOpen(item)) continue;
            if (item.FullName == folder)
            {
                Own(item);
                continue;
            }
            // An owner without rights may change the rules but not the owner; someone given only the owner's place, the other way round.
            try
            {
                Inherit(item);
            }
            catch (UnauthorizedAccessException)
            {
                // Tried again below.
            }
            Own(item);
            // Again: until now the owner before could still undo it.
            Inherit(item);
            if (IsOpen(item, me.User!)) throw new UnauthorizedAccessException($"{item.FullName} is still open to others.");
        }

        void Own(FileSystemInfo item)
        {
            FileSystemSecurity owned = item is DirectoryInfo ? new DirectorySecurity() : new FileSecurity();
            owned.SetOwner(me.User!);
            Apply(item, owned);
        }

        static void Inherit(FileSystemInfo item)
        {
            FileSystemSecurity inherited = item is DirectoryInfo ? new DirectorySecurity() : new FileSecurity();
            inherited.SetSecurityDescriptorSddlForm("D:", AccessControlSections.Access);
            Apply(item, inherited);
        }

        // Also what cannot be listed, so that all in it can be looked at.
        bool MayBeOpen(FileSystemInfo item)
        {
            try
            {
                if (item is DirectoryInfo inner) _ = inner.EnumerateFileSystemInfos().Any();
                return IsOpen(item, me.User!);
            }
            catch (UnauthorizedAccessException)
            {
                return true;
            }
        }

        static void Apply(FileSystemInfo item, FileSystemSecurity rules)
        {
            if (item is DirectoryInfo inner) inner.SetAccessControl((DirectorySecurity)rules);
            else ((FileInfo)item).SetAccessControl((FileSecurity)rules);
        }
    }
}

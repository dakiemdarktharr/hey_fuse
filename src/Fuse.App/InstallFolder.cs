using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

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
                    if (item.FullName != folder && IsLink(item) || IsOpen(item, me.User!, item.FullName == folder)) return true;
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

    private static bool IsOpen(FileSystemInfo item, SecurityIdentifier me, bool isInstallFolder)
    {
        using var held = Open(item, ReadControl, isInstallFolder, out var isLink);
        if (isLink) return true;
        GetKernelObjectSecurity(held, Owner | Rules, null, 0, out var size);
        var bytes = new byte[size];
        if (!GetKernelObjectSecurity(held, Owner | Rules, bytes, size, out _)) throw Failed(Marshal.GetLastPInvokeError(), item);
        var security = new RawSecurityDescriptor(bytes, 0);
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
        CloseFolder();
        // What is still open has rules of its own, or another owner.
        foreach (var item in Walk(new DirectoryInfo(folder)))
        {
            if (IsLink(item) && item.FullName != folder)
                throw LeadsAway(item);
            if (!MayBeOpen(item)) continue;
            if (item.FullName == folder)
            {
                Own(item, isInstallFolder: true);
                // Again: until now the owner before could still undo it.
                CloseFolder();
                if (IsOpen(item, me.User!, isInstallFolder: true)) throw new UnauthorizedAccessException($"{folder} is still open to others.");
                continue;
            }
            // An owner without rights may change the rules but not the owner; someone given only the owner's place, the other way round.
            try
            {
                Close(item);
            }
            catch (UnauthorizedAccessException)
            {
                // Tried again below.
            }
            Own(item);
            // Again: until now the owner before could still undo it.
            Close(item);
            Inherit(item);
            // Nobody else can turn it into a link any more, and one that it is by now counts as open.
            if (IsOpen(item, me.User!, isInstallFolder: false)) throw new UnauthorizedAccessException($"{item.FullName} is still open to others.");
        }

        // Made anew each time: rules that were written once count as unchanged, and .NET would not write them again.
        void CloseFolder()
        {
            var only = new DirectorySecurity();
            only.SetAccessRuleProtection(isProtected: true, preserveInheritance: false);
            foreach (var who in new[] { me.User!, new(WellKnownSidType.BuiltinAdministratorsSid, null), new(WellKnownSidType.LocalSystemSid, null) })
                only.AddAccessRule(new(who, FileSystemRights.FullControl, InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));
            new DirectoryInfo(folder).SetAccessControl(only);
        }

        void Own(FileSystemInfo item, bool isInstallFolder = false)
        {
            using var held = ToChange(item, WriteOwner, isInstallFolder);
            var owner = new byte[me.User!.BinaryLength];
            me.User.GetBinaryForm(owner, 0);
            if (SetSecurityInfo(held, FileObject, Owner, owner, 0, null, 0) is not 0 and var error) throw Failed(error, item);
        }

        // This one item and nothing in it: Inherit has to list a folder, which its rules may not allow before this.
        void Close(FileSystemInfo item)
        {
            using var held = ToChange(item, WriteRules);
            var security = new RawSecurityDescriptor($"D:P(A;;FA;;;{me.User})(A;;FA;;;BA)(A;;FA;;;SY)");
            var bytes = new byte[security.BinaryLength];
            security.GetBinaryForm(bytes, 0);
            if (!SetKernelObjectSecurity(held, Rules | RulesAlone, bytes)) throw Failed(Marshal.GetLastPInvokeError(), item);
        }

        // Only what the folder around it gives, for it and all in it.
        static void Inherit(FileSystemInfo item)
        {
            using var held = ToChange(item, ReadControl | WriteRules);
            var none = new RawAcl(GenericAcl.AclRevision, 0);
            var bytes = new byte[none.BinaryLength];
            none.GetBinaryForm(bytes, 0);
            if (SetSecurityInfo(held, FileObject, Rules | RulesInherited, null, 0, bytes, 0) is not 0 and var error) throw Failed(error, item);
        }

        // Also what cannot be listed, so that all in it can be looked at.
        bool MayBeOpen(FileSystemInfo item)
        {
            try
            {
                if (item is DirectoryInfo inner) _ = inner.EnumerateFileSystemInfos().Any();
                return IsOpen(item, me.User!, item.FullName == folder);
            }
            catch (UnauthorizedAccessException)
            {
                return true;
            }
        }
    }

    // ---- One file or folder, held open: what is asked and changed is what was looked at, also when something else takes its place meanwhile

    /// <summary>A link is opened itself and not followed, unless it is the install folder: that one the user chose.</summary>
    private static SafeFileHandle Open(FileSystemInfo item, uint rights, bool isInstallFolder, out bool isLink)
    {
        const uint readAttributes = 0x80, shareAll = 7, alsoFolders = 0x4000, itself = 0x200000, ignoreCase = 0x40;
        const int attributeTag = 9;
        var full = item.FullName;
        var kernel = full.StartsWith(@"\\?\", StringComparison.Ordinal) ? @"\??\" + full[4..] : full.StartsWith(@"\\", StringComparison.Ordinal) ? @"\??\UNC\" + full[2..] : @"\??\" + full;
        SafeFileHandle held;
        var name = GCHandle.Alloc(new UnicodeString(kernel), GCHandleType.Pinned);
        try
        {
            var what = new ObjectAttributes { Length = Marshal.SizeOf<ObjectAttributes>(), Name = name.AddrOfPinnedObject(), Attributes = ignoreCase };
            // Not CreateFile: it always asks to wait on the file too, which rules that shut everyone out do not leave even to the owner.
            var opened = NtOpenFile(out held, rights | readAttributes, in what, out _, shareAll, alsoFolders | (isInstallFolder ? 0 : itself));
            if (opened < 0)
            {
                held.Dispose();
                throw Failed(RtlNtStatusToDosError(opened), item);
            }
        }
        finally
        {
            Marshal.FreeHGlobal(((UnicodeString)name.Target!).Text);
            name.Free();
        }
        if (!GetFileInformationByHandleEx(held, attributeTag, out var about, Marshal.SizeOf<AttributeTag>()))
        {
            var error = Marshal.GetLastPInvokeError();
            held.Dispose();
            throw Failed(error, item);
        }
        isLink = !isInstallFolder && about.Attributes.HasFlag(FileAttributes.ReparsePoint);
        return held;
    }

    private static SafeFileHandle ToChange(FileSystemInfo item, uint rights, bool isInstallFolder = false)
    {
        var held = Open(item, rights, isInstallFolder, out var isLink);
        if (!isLink) return held;
        held.Dispose();
        throw LeadsAway(item);
    }

    /// <summary>Not deleted: it may be the user's own, such as models kept on another drive.</summary>
    private static IOException LeadsAway(FileSystemInfo link) =>
        new($"Fuse can't lock its folder: \"{link.Name}\" in it leads to another place. Remove it, then try again.");

    private static Exception Failed(int error, FileSystemInfo item)
    {
        var message = $"{item.FullName}: {new Win32Exception(error).Message}";
        return error switch
        {
            2 => new FileNotFoundException(message),
            3 => new DirectoryNotFoundException(message),
            5 or 1307 => new UnauthorizedAccessException(message), // refused, or may not be made the owner
            _ => new IOException(message),
        };
    }

    private const uint ReadControl = 0x20000, WriteRules = 0x40000, WriteOwner = 0x80000;
    private const uint Owner = 1, Rules = 4, RulesAlone = 0x80000000, RulesInherited = 0x20000000;
    private const int FileObject = 1;

    [StructLayout(LayoutKind.Sequential)]
    private struct AttributeTag
    {
        public FileAttributes Attributes;
        public uint Tag;
    }

    [StructLayout(LayoutKind.Sequential)]
    private readonly struct UnicodeString(string text)
    {
        public readonly ushort Length = checked((ushort)(text.Length * 2)), Room = checked((ushort)(text.Length * 2));
        public readonly nint Text = Marshal.StringToHGlobalUni(text);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ObjectAttributes
    {
        public int Length;
        public nint Root, Name;
        public uint Attributes;
        public nint Security, Quality;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct IoStatus
    {
        public nint Status, Information;
    }

    [DllImport("ntdll")]
    private static extern int NtOpenFile(out SafeFileHandle file, uint access, in ObjectAttributes what, out IoStatus done, uint share, uint options);
    [DllImport("ntdll")]
    private static extern int RtlNtStatusToDosError(int status);
    [DllImport("kernel32", SetLastError = true)]
    private static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int what, out AttributeTag about, int size);
    [DllImport("advapi32", SetLastError = true)]
    private static extern bool GetKernelObjectSecurity(SafeFileHandle file, uint what, byte[]? descriptor, int size, out int needed);
    [DllImport("advapi32", SetLastError = true)]
    private static extern bool SetKernelObjectSecurity(SafeFileHandle file, uint what, byte[] descriptor);
    [DllImport("advapi32")]
    private static extern int SetSecurityInfo(SafeFileHandle file, int kind, uint what, byte[]? owner, nint group, byte[]? rules, nint audit);
}

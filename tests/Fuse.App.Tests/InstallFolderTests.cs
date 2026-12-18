using System.IO;
using System.Security.AccessControl;
using System.Security.Principal;

namespace Fuse.App.Tests;

public class InstallFolderTests : IDisposable
{
    private readonly DirectoryInfo _root = Directory.CreateTempSubdirectory("fuse-app-tests-");

    [Fact]
    public void A_folder_every_account_can_change_is_found_and_closed_with_the_files_in_it()
    {
        var file = Path.Combine(_root.FullName, "Fuse.exe");
        File.WriteAllText(file, "program");
        var open = _root.GetAccessControl();
        open.AddAccessRule(new(new SecurityIdentifier(WellKnownSidType.AuthenticatedUserSid, null), FileSystemRights.Modify,
            InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));
        _root.SetAccessControl(open);
        Assert.True(InstallFolder.IsOpenToOthers(_root.FullName));

        InstallFolder.KeepToUser(_root.FullName);
        Assert.False(InstallFolder.IsOpenToOthers(_root.FullName));
        var left = new FileInfo(file).GetAccessControl().GetAccessRules(true, true, typeof(SecurityIdentifier)).Cast<FileSystemAccessRule>().Select(r => r.IdentityReference);
        Assert.DoesNotContain(new SecurityIdentifier(WellKnownSidType.AuthenticatedUserSid, null), left);
        File.WriteAllText(file, "still mine");
    }

    public void Dispose() => _root.Delete(recursive: true);
}

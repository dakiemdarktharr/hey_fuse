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

    [Fact]
    public void A_file_with_rules_of_its_own_is_found_and_closed_too()
    {
        var file = new FileInfo(Path.Combine(_root.CreateSubdirectory("current").FullName, "Fuse.exe"));
        File.WriteAllText(file.FullName, "program");
        InstallFolder.KeepToUser(_root.FullName);
        Assert.False(InstallFolder.IsOpenToOthers(_root.FullName));
        var open = new FileSecurity();
        open.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;WD)", AccessControlSections.Access);
        file.SetAccessControl(open);
        Assert.True(InstallFolder.IsOpenToOthers(_root.FullName));

        InstallFolder.KeepToUser(_root.FullName);
        Assert.False(InstallFolder.IsOpenToOthers(_root.FullName));
        File.WriteAllText(file.FullName, "still mine");
    }

    [Fact]
    public void A_link_in_the_folder_is_open_and_said_but_not_deleted()
    {
        var elsewhere = Directory.CreateTempSubdirectory("fuse-app-tests-");
        var link = Path.Combine(_root.FullName, "models");
        using (var made = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cmd", ["/d", "/c", "mklink", "/J", link, elsewhere.FullName]) { CreateNoWindow = true })!) made.WaitForExit();
        Assert.True(InstallFolder.IsOpenToOthers(_root.FullName));
        Assert.Contains("\"models\"", Assert.Throws<IOException>(() => InstallFolder.KeepToUser(_root.FullName)).Message);
        Assert.True(Directory.Exists(link));
        // One that leads nowhere now may lead somewhere later.
        elsewhere.Delete();
        Assert.True(InstallFolder.IsOpenToOthers(_root.FullName));
        Directory.Delete(link);
        InstallFolder.KeepToUser(_root.FullName);
        Assert.False(InstallFolder.IsOpenToOthers(_root.FullName));
    }

    [Fact]
    public void What_this_user_cannot_read_counts_as_open_and_can_be_closed()
    {
        var inner = _root.CreateSubdirectory("current");
        File.WriteAllText(Path.Combine(inner.FullName, "Fuse.exe"), "program");
        InstallFolder.KeepToUser(_root.FullName);
        // The owner may still change the rules, and nobody may read.
        var rules = new DirectorySecurity();
        rules.SetSecurityDescriptorSddlForm("D:P(D;;0x1;;;WD)", AccessControlSections.Access);
        inner.SetAccessControl(rules);
        Assert.True(InstallFolder.IsOpenToOthers(_root.FullName));
        InstallFolder.KeepToUser(_root.FullName);
        Assert.False(InstallFolder.IsOpenToOthers(_root.FullName));
    }

    [Theory]
    [InlineData("(A;OICI;0x1301bf;;;S-1-5-21-1-2-3-1001)", true)]
    [InlineData("(A;;FA;;;BG)", true)]
    [InlineData("(A;;0x2;;;IU)", true)]
    [InlineData("(A;OICIIO;GA;;;WD)", true)]
    [InlineData("", false)]
    [InlineData("(A;OICI;0x1200a9;;;BU)", false)]
    [InlineData("(D;;FA;;;BG)", false)]
    [InlineData("(A;OICIIO;GA;;;CO)", false)]
    [InlineData("(A;OICI;FA;;;AC)", false)]
    [InlineData("(A;;FA;;;S-1-15-3-1-2)", false)]
    public void One_other_account_that_can_change_the_folder_is_enough(string others, bool isOpen)
    {
        using var me = WindowsIdentity.GetCurrent();
        var rules = new DirectorySecurity();
        rules.SetSecurityDescriptorSddlForm($"D:P(A;OICI;FA;;;{me.User})(A;OICI;FA;;;BA)(A;OICI;FA;;;SY){others}", AccessControlSections.Access);
        _root.SetAccessControl(rules);
        Assert.Equal(isOpen, InstallFolder.IsOpenToOthers(_root.FullName));
    }

    public void Dispose() => _root.Delete(recursive: true);
}

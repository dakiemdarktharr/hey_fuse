using Fuse.Contracts;
using Fuse.Editing.Figma;

namespace Fuse.Editing.Tests;

public sealed class FigmaCodeTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-code-").FullName;
    private string CodeFile => Path.Combine(_folder, "sub", "code.txt");

    public void Dispose() => Directory.Delete(_folder, true);

    private string Code()
    {
        using var editor = new FigmaEditor(() => UiLanguage.English, new PictureShelf(), codeFile: CodeFile) { Port = FigmaLinkTests.FreePort() };
        editor.Start();
        return editor.ConnectionCode.Replace("-", "");
    }

    [Fact]
    public void The_code_is_kept_but_not_in_plain_text()
    {
        var code = Code();
        Assert.Equal(FigmaProof.CodeLength, code.Length);
        Assert.DoesNotContain(code, File.ReadAllText(CodeFile));
        Assert.Equal(code, Code());
    }

    [Fact]
    public void A_plain_code_from_an_older_fuse_keeps_working_and_gets_protected()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(CodeFile)!);
        File.WriteAllText(CodeFile, "ABCDEFGH2345\r\n");
        Assert.Equal("ABCDEFGH2345", Code());
        Assert.DoesNotContain("ABCDEFGH2345", File.ReadAllText(CodeFile));
        Assert.Equal("ABCDEFGH2345", Code());
        Assert.Single(Directory.EnumerateFiles(Path.GetDirectoryName(CodeFile)!));
    }

    [Theory]
    [InlineData("")]
    [InlineData("ABCD")]
    [InlineData("dpapi:")]
    [InlineData("dpapi:AAAA")]
    [InlineData("dpapi:not base64")]
    public void A_damaged_file_gives_a_new_code(string damaged)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(CodeFile)!);
        File.WriteAllText(CodeFile, damaged);
        var code = Code();
        Assert.Equal(FigmaProof.CodeLength, code.Length);
        Assert.Equal(code, Code());
    }
}

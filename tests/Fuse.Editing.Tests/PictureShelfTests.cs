namespace Fuse.Editing.Tests;

public sealed class PictureShelfTests : IDisposable
{
    /// <summary>A 1x1 PNG.</summary>
    internal static readonly byte[] Png = Convert.FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==");
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-shelf-").FullName;
    private readonly PictureShelf _shelf = new();
    public void Dispose() => Directory.Delete(_folder, true);

    private string Write(string name, byte[] bytes)
    {
        var path = Path.Combine(_folder, name);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, bytes);
        return path;
    }

    [Fact]
    public void Finds_pictures_by_name_and_never_by_path()
    {
        var path = Write("cat.png", Png);
        Assert.Equal("cat.png", _shelf.Add(path));
        Assert.Equal(path, _shelf.Find("cat.png"));
        Assert.Null(_shelf.Find(path));
        Assert.Null(_shelf.Find(@"..\cat.png"));
    }

    [Fact]
    public void Same_name_from_another_folder_gets_its_own_name()
    {
        var first = Write("cat.png", Png);
        var second = Write(@"b\cat.png", Png);
        _shelf.Add(first);
        Assert.Equal("cat 2.png", _shelf.Add(second));
        Assert.Equal("cat 2.png", _shelf.Add(second));
        Assert.Equal(first, _shelf.Find("cat.png"));
    }

    [Fact]
    public void Refuses_other_files_and_network_paths()
    {
        Assert.Throws<ArgumentException>(() => _shelf.Add(Write("fake.png", "not a picture"u8.ToArray())));
        Assert.Throws<ArgumentException>(() => _shelf.Add(Path.Combine(_folder, "missing.png")));
        Assert.Throws<ArgumentException>(() => _shelf.Add(@"\\server\share\cat.png"));
    }
}

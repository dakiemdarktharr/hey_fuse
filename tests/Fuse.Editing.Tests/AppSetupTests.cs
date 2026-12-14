using System.Diagnostics;
using System.IO.Compression;
using System.Runtime.CompilerServices;
using System.Text.Json.Nodes;
using Fuse.Contracts;
using Fuse.Editing.Blender;
using Fuse.Editing.Figma;

namespace Fuse.Editing.Tests;

/// <summary>Only writes to its own folder. The Blender test uses its own Blender settings there.</summary>
public sealed class AppSetupTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-setup-").FullName;

    public void Dispose() => Directory.Delete(_folder, true);

    private static string Plugins([CallerFilePath] string file = "") => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(file)!, @"..\..\plugins"));

    private AppSetup Setup(UiLanguage language = UiLanguage.English, bool open = false, string? blender = null, string? settings = null) =>
        new(() => language, Path.Combine(_folder, "Đồ của tôi"), settings, () => open, () => blender);

    [Fact]
    public void The_figma_plugin_is_complete_and_can_be_written_again()
    {
        Setup().WriteFigmaPlugin();
        var guide = Setup().WriteFigmaPlugin();
        var folder = Path.GetDirectoryName(guide.File)!;
        Assert.Equal(["code.js", "manifest.json", "ui.html"], Directory.EnumerateFiles(folder).Select(f => Path.GetFileName(f)!).Order());
        foreach (var file in Directory.EnumerateFiles(folder))
            Assert.Equal(File.ReadAllBytes(Path.Combine(Plugins(), "figma", Path.GetFileName(file))), File.ReadAllBytes(file));
        var manifest = JsonNode.Parse(File.ReadAllText(guide.File))!;
        Assert.True(File.Exists(Path.Combine(folder, (string)manifest["main"]!)) && File.Exists(Path.Combine(folder, (string)manifest["ui"]!)));
        Assert.Equal($"http://localhost:{FigmaLink.Port}", (string)manifest["networkAccess"]!["allowedDomains"]![0]!);
        Assert.Contains(guide.Steps, s => s.EndsWith(guide.File));
        Assert.Equal(guide.Steps.Count, Setup(UiLanguage.Vietnamese).WriteFigmaPlugin().Steps.Count);
    }

    [Fact]
    public void The_blender_add_on_holds_only_its_own_files()
    {
        Setup().WriteBlenderAddOn();
        using var zip = ZipFile.OpenRead(Setup().WriteBlenderAddOn().File);
        Assert.Equal(["__init__.py", "actions.py", "blender_manifest.toml", "plan.py", "server.py"], zip.Entries.Select(e => e.FullName).Order(StringComparer.Ordinal));
    }

    [Fact]
    public async Task Says_why_blender_cannot_be_set_up()
    {
        async Task<string> Why(AppSetup setup) => (await Assert.ThrowsAsync<EditException>(() => setup.InstallBlenderAddOnAsync())).UserMessage;
        Assert.Contains("can't find Blender", await Why(Setup()));
        Assert.Contains("close Blender", await Why(Setup(open: true, blender: "blender.exe")));
        Assert.Contains("by hand", await Why(Setup(blender: Path.Combine(Environment.SystemDirectory, "where.exe")))); // ends with an error
    }

    [LiveFact("blender")]
    public async Task Installs_twice_and_the_bridge_starts_with_blender()
    {
        var blender = AppSetup.FindBlender();
        Assert.NotNull(blender);
        var settings = Directory.CreateDirectory(Path.Combine(_folder, "settings")).FullName;
        var bridge = Directory.CreateDirectory(Path.Combine(_folder, "bridge")).FullName;
        await Setup(blender: blender, settings: settings).InstallBlenderAddOnAsync();
        await Setup(blender: blender, settings: settings).InstallBlenderAddOnAsync();
        Assert.True(File.Exists(Path.Combine(settings, @"extensions\user_default\fuse_bridge\__init__.py")));

        var start = new ProcessStartInfo(blender) { UseShellExecute = false, CreateNoWindow = true };
        foreach (var a in (string[])["--no-window-focus", "--offline-mode", "--window-geometry", "40", "40", "800", "600"]) start.ArgumentList.Add(a);
        start.Environment["BLENDER_USER_RESOURCES"] = settings;
        start.Environment["FUSE_BRIDGE_FOLDER"] = bridge;
        using var process = Process.Start(start)!;
        try
        {
            var editor = new BlenderEditor(() => UiLanguage.English, TimeSpan.Zero, bridge);
            for (var i = 0; !await editor.IsAvailableAsync(); i++)
            {
                Assert.True(i < 300 && !process.HasExited, "The installed add-on did not start.");
                await Task.Delay(200);
            }
            Assert.Contains("\"Cube\" mesh", await editor.DescribeAsync());
        }
        finally
        {
            process.Kill();
            await process.WaitForExitAsync();
        }
    }
}

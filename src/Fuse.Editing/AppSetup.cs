using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using Fuse.Contracts;
using Microsoft.Win32;

namespace Fuse.Editing;

/// <summary>What was written for the user, and what is left for them to do, in their language.</summary>
/// <param name="File">The file the steps talk about.</param>
public sealed record SetupGuide(string File, IReadOnlyList<string> Steps);

/// <summary>Puts Fuse's add-ons where a user can install them. The add-ons are inside this assembly, so nothing is downloaded.</summary>
public sealed class AppSetup
{
    private static readonly Version OldestBlender = new(5, 0); // same as blender_version_min
    private static readonly TimeSpan InstallTimeout = TimeSpan.FromMinutes(2);
    private readonly Say _say;
    private readonly string _folder;
    private readonly string? _blenderSettings;
    private readonly Func<bool> _blenderIsOpen;
    private readonly Func<string?> _findBlender;

    public AppSetup(Func<UiLanguage> language)
        : this(language, Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "plugins"), null, BlenderIsOpen, FindBlender) { }

    /// <param name="blenderSettings">Instead of the user's own Blender settings. Has to exist, or Blender reads the user's anyway.</param>
    internal AppSetup(Func<UiLanguage> language, string folder, string? blenderSettings, Func<bool> blenderIsOpen, Func<string?> findBlender) =>
        (_say, _folder, _blenderSettings, _blenderIsOpen, _findBlender) = (new Say(language), folder, blenderSettings, blenderIsOpen, findBlender);

    /// <summary>
    /// Writes the Figma plugin and says how to add it. Figma reads these files each time the plugin runs,
    /// so writing them again after an update is enough.
    /// </summary>
    public SetupGuide WriteFigmaPlugin()
    {
        var folder = Path.Combine(_folder, "figma");
        Writing(() =>
        {
            Directory.CreateDirectory(folder);
            foreach (var (name, bytes) in Files("figma/")) File.WriteAllBytes(Path.Combine(folder, name), bytes);
        });
        var manifest = Path.Combine(folder, "manifest.json");
        return new SetupGuide(manifest, _say.English
            ?
            [
                "Open the Figma desktop app and the design file to edit. Figma in a browser can't add this plugin.",
                "Right-click the canvas, then choose Plugins > Development > Import plugin from manifest.",
                $"In the file window, paste this path and press Enter: {manifest}",
                "Right-click again and choose Plugins > Development > Fuse Bridge.",
                "Enter the Figma code from the Fuse icon by the clock. You only do this once.",
                "Keep the Fuse Bridge window open while Fuse edits.",
            ]
            :
            [
                "Mở app Figma trên máy và file thiết kế cần sửa. Figma trong trình duyệt không thêm được plugin này.",
                "Bấm chuột phải vào vùng vẽ, chọn Plugins > Development > Import plugin from manifest.",
                $"Trong cửa sổ chọn file, dán đường dẫn này rồi bấm Enter: {manifest}",
                "Bấm chuột phải lần nữa, chọn Plugins > Development > Fuse Bridge.",
                "Nhập mã Figma lấy từ biểu tượng Fuse cạnh đồng hồ. Chỉ cần nhập một lần.",
                "Giữ cửa sổ Fuse Bridge mở trong lúc Fuse sửa.",
            ]);
    }

    /// <summary>Writes the Blender add-on and says how to install it by hand, for when <see cref="InstallBlenderAddOnAsync"/> can't.</summary>
    public SetupGuide WriteBlenderAddOn()
    {
        var zip = Path.Combine(_folder, "fuse_bridge.zip");
        Writing(() =>
        {
            Directory.CreateDirectory(_folder);
            using var archive = new ZipArchive(File.Create(zip), ZipArchiveMode.Create);
            foreach (var (name, bytes) in Files("blender/"))
            {
                using var entry = archive.CreateEntry(name).Open();
                entry.Write(bytes);
            }
        });
        return new SetupGuide(zip, _say.English
            ?
            [
                "Open Blender 5.0 or newer.",
                "Open Edit > Preferences > Add-ons.",
                "Click the arrow at the top right and choose Install from Disk.",
                $"Paste this path and confirm: {zip}",
                "Check that Fuse Bridge is ticked in the list.",
            ]
            :
            [
                "Mở Blender 5.0 trở lên.",
                "Mở Edit > Preferences > Add-ons.",
                "Bấm mũi tên ở góc trên bên phải, chọn Install from Disk.",
                $"Dán đường dẫn này rồi xác nhận: {zip}",
                "Kiểm tra Fuse Bridge đã được đánh dấu trong danh sách.",
            ]);
    }

    /// <summary>
    /// Installs and turns on the add-on in the newest Blender on this PC, or updates it. Changes the user's Blender preferences,
    /// so call it only when they asked. Throws <see cref="EditException"/> when Blender is open, missing or refuses.
    /// </summary>
    public async Task<SetupGuide> InstallBlenderAddOnAsync(CancellationToken ct = default)
    {
        if (_findBlender() is not { } blender)
            throw _say.Fail("Fuse không tìm thấy Blender 5.0 trở lên trên máy này. Hãy cài Blender, hoặc cài add-on bằng tay.",
                "Fuse can't find Blender 5.0 or newer on this PC. Install Blender, or add the add-on by hand.", "No suitable blender.exe.");
        // An open Blender can write its old preferences over the new ones when it closes.
        if (_blenderIsOpen())
            throw _say.Fail("Blender đang mở. Hãy lưu file, đóng Blender rồi thử lại.", "Blender is open. Save your file, close Blender and try again.", "blender.exe is running.");

        var zip = WriteBlenderAddOn().File;
        var start = new ProcessStartInfo(blender) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true };
        foreach (var a in (string[])["--command", "extension", "install-file", "--repo", "user_default", "--enable", zip]) start.ArgumentList.Add(a);
        if (_blenderSettings is not null)
        {
            if (!Directory.Exists(_blenderSettings)) throw new DirectoryNotFoundException($"{_blenderSettings} has to exist.");
            start.Environment["BLENDER_USER_RESOURCES"] = _blenderSettings;
        }

        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(InstallTimeout);
        using var process = Process.Start(start)!;
        try
        {
            var output = process.StandardOutput.ReadToEndAsync(limit.Token);
            var errors = process.StandardError.ReadToEndAsync(limit.Token);
            await process.WaitForExitAsync(limit.Token).ConfigureAwait(false);
            var said = await output.ConfigureAwait(false) + await errors.ConfigureAwait(false);
            if (process.ExitCode != 0) throw Failed($"Exit code {process.ExitCode}: {said}");
        }
        catch (OperationCanceledException e)
        {
            process.Kill(entireProcessTree: true);
            if (ct.IsCancellationRequested) throw;
            throw Failed("Blender did not finish in time.", e);
        }
        return new SetupGuide(zip, [_say.In("Đã cài xong. Mở Blender và bắt đầu yêu cầu Fuse sửa.", "Installed. Open Blender and start asking Fuse for changes.")]);

        EditException Failed(string detail, Exception? inner = null) => _say.Fail("Blender không cài được add-on Fuse Bridge. Hãy cài bằng tay theo hướng dẫn.",
            "Blender couldn't install the Fuse Bridge add-on. Follow the steps to add it by hand.", detail, inner);
    }

    /// <summary>Shows the written file in Explorer.</summary>
    public static void ShowInFolder(SetupGuide guide) => Process.Start(
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe"), $"/select,\"{guide.File}\"")?.Dispose();

    internal static IEnumerable<(string Name, byte[] Bytes)> Files(string prefix)
    {
        var assembly = Assembly.GetExecutingAssembly();
        foreach (var resource in assembly.GetManifestResourceNames().Where(n => n.StartsWith(prefix, StringComparison.Ordinal)))
        {
            using var stream = assembly.GetManifestResourceStream(resource)!;
            var bytes = new byte[stream.Length];
            stream.ReadExactly(bytes);
            yield return (resource[prefix.Length..], bytes);
        }
    }

    private void Writing(Action write)
    {
        try { write(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            throw _say.Fail($"Fuse không ghi được vào {_folder}. Hãy kiểm tra dung lượng ổ đĩa rồi thử lại.", $"Fuse couldn't write to {_folder}. Check the free disk space and try again.", e.Message, e);
        }
    }

    private static bool BlenderIsOpen()
    {
        var running = Process.GetProcessesByName("blender");
        foreach (var p in running) p.Dispose();
        return running.Length > 0;
    }

    /// <summary>Looks in the usual folder and at what opens .blend files, which covers Steam and portable copies that registered themselves.</summary>
    internal static string? FindBlender()
    {
        var found = new List<string>();
        var usual = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Blender Foundation");
        if (Directory.Exists(usual)) found.AddRange(Directory.EnumerateDirectories(usual).Select(d => Path.Combine(d, "blender.exe")));
        if (Registry.GetValue(@"HKEY_CLASSES_ROOT\.blend", null, null) is string { Length: > 0 } kind
            && Registry.GetValue($@"HKEY_CLASSES_ROOT\{kind}\shell\open\command", null, null) is string command
            && command.Split('"') is [_, var opener, ..] && Path.GetDirectoryName(opener) is { } folder)
            found.Add(Path.Combine(folder, "blender.exe")); // the opener is often blender-launcher.exe
        return found.Where(File.Exists).Select(f => (File: f, Info: FileVersionInfo.GetVersionInfo(f)))
            .Select(b => (b.File, Version: new Version(b.Info.ProductMajorPart, b.Info.ProductMinorPart)))
            .Where(b => b.Version >= OldestBlender).OrderByDescending(b => b.Version).Select(b => b.File).FirstOrDefault();
    }
}

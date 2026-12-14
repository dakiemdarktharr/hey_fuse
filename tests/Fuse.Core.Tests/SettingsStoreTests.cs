using System.IO;
using Fuse.Contracts;

namespace Fuse.Core.Tests;

internal sealed class TempFolder : IDisposable
{
    private readonly DirectoryInfo _folder = Directory.CreateTempSubdirectory("fuse-core-tests-");
    public string File(string name) => Path.Combine(_folder.FullName, name);
    public void Dispose() => _folder.Delete(recursive: true);
}

public class SettingsStoreTests
{
    [Fact]
    public async Task Saved_settings_come_back_and_are_announced()
    {
        using var folder = new TempFolder();
        var path = folder.File(Path.Combine("new", "settings.json"));
        var store = new SettingsStore(path);
        Assert.Equal(new FuseSettings(), store.Current);
        FuseSettings? announced = null;
        store.Changed += s => announced = s;

        var changed = new FuseSettings(UiLanguage.Vietnamese, VoiceEnabled: true, ScreenshotFolder: @"D:\Ảnh chụp", MenuKeyEnabled: false);
        await store.SaveAsync(changed);

        Assert.Equal(changed, announced);
        Assert.Equal(changed, new SettingsStore(path).Current);
        Assert.Equal([path], Directory.GetFiles(Path.GetDirectoryName(path)!));
    }

    [Fact]
    public void Settings_from_an_older_version_get_defaults_for_what_is_missing()
    {
        using var folder = new TempFolder();
        File.WriteAllText(folder.File("settings.json"), """{ "Language": "English", "RemovedLater": 1 }""");
        Assert.Equal(new FuseSettings(UiLanguage.English), new SettingsStore(folder.File("settings.json")).Current);
    }

    [Theory, InlineData(""), InlineData("null"), InlineData("{ \"Language\": \"Eng"), InlineData("{ \"Language\": \"Klingon\" }")]
    public void Damaged_file_is_kept_aside_and_reported(string content)
    {
        using var folder = new TempFolder();
        File.WriteAllText(folder.File("settings.json"), content);
        var store = new SettingsStore(folder.File("settings.json"));
        Assert.Equal(new FuseSettings(), store.Current);
        Assert.Equal(content, File.ReadAllText(store.UnreadableFile!));
    }

    [Fact]
    public async Task Failed_save_keeps_the_old_settings()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        var store = new SettingsStore(path);
        await store.SaveAsync(new(UiLanguage.English));
        using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None))
            await Assert.ThrowsAnyAsync<Exception>(() => store.SaveAsync(new(UiLanguage.Vietnamese)));
        Assert.Equal(UiLanguage.English, store.Current.Language);
        Assert.Equal(UiLanguage.English, new SettingsStore(path).Current.Language);
    }

    [Fact]
    public async Task Saves_at_the_same_time_do_not_collide()
    {
        using var folder = new TempFolder();
        var store = new SettingsStore(folder.File("settings.json"));
        await Task.WhenAll(Enumerable.Range(0, 20).Select(i => Task.Run(() => store.SaveAsync(new(ScreenshotFolder: i.ToString())))));
        Assert.Equal(store.Current, new SettingsStore(folder.File("settings.json")).Current);
    }
}

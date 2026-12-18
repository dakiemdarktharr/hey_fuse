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

    [Fact]
    public async Task A_change_right_after_another_builds_on_it_and_the_newest_is_saved()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        var store = new SettingsStore(path);
        // Like the Settings window: each change starts from Current, without waiting for the one before.
        var first = store.SaveAsync(store.Current with { ShareUsage = false });
        var second = store.SaveAsync(store.Current with { VoiceEnabled = true });
        Assert.Equal(new FuseSettings() with { ShareUsage = false, VoiceEnabled = true }, store.Current);
        await Task.WhenAll(first, second);
        Assert.Equal(new FuseSettings() with { ShareUsage = false, VoiceEnabled = true }, new SettingsStore(path).Current);
    }

    [Fact]
    public async Task A_cancelled_save_changes_nothing()
    {
        using var folder = new TempFolder();
        var store = new SettingsStore(folder.File("settings.json"));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => store.SaveAsync(new(UiLanguage.English), new CancellationToken(true)));
        Assert.Equal(new FuseSettings(), store.Current);
        Assert.False(File.Exists(folder.File("settings.json")));
    }

    [Fact]
    public async Task Many_quick_saves_end_with_the_last_one_in_the_file()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        var store = new SettingsStore(path);
        var announced = new List<FuseSettings>();
        store.Changed += s => { lock (announced) announced.Add(s); };
        var saves = Enumerable.Range(0, 50).Select(i => store.SaveAsync(new(ScreenshotFolder: i.ToString()))).ToList();
        await Task.WhenAll(saves);
        Assert.Equal("49", new SettingsStore(path).Current.ScreenshotFolder);
        Assert.Equal("49", store.Current.ScreenshotFolder);
        Assert.Equal("49", announced[^1].ScreenshotFolder);
        Assert.Equal([path], Directory.GetFiles(folder.File("")));
    }

    [Fact]
    public async Task A_file_held_by_another_program_is_read_once_it_is_let_go()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        await new SettingsStore(path).SaveAsync(new(UiLanguage.English, VoiceEnabled: true));
        var held = File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
        _ = Task.Delay(150).ContinueWith(_ => held.Dispose());
        var store = new SettingsStore(path, tries: 40, pause: TimeSpan.FromMilliseconds(20));
        Assert.Null(store.ReadProblem);
        Assert.Equal(new FuseSettings(UiLanguage.English, VoiceEnabled: true), store.Current);
    }

    [Fact]
    public async Task A_file_that_stays_held_is_reported_and_never_saved_over()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        await new SettingsStore(path).SaveAsync(new(UiLanguage.English, VoiceEnabled: true));
        var before = File.ReadAllBytes(path);
        SettingsStore store;
        using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            store = new SettingsStore(path, tries: 3, pause: TimeSpan.FromMilliseconds(10));

        // The user may have turned these off; until the file can be read they stay off. And it is not a first launch.
        Assert.False(store.Current.ShareUsage);
        Assert.False(store.Current.KeepBrand);
        Assert.True(store.Current.TutorialDone);
        Assert.NotNull(store.Current.Language);
        Assert.Contains("không đọc được tệp cài đặt", store.ReadProblem);
        Assert.Contains("could not read its settings file", store.ReadProblem);
        Assert.IsAssignableFrom<IOException>(store.ReadFailure);
        Assert.Null(store.UnreadableFile);
        var refused = await Assert.ThrowsAsync<IOException>(() => store.SaveAsync(new(UiLanguage.Vietnamese)));
        Assert.Equal(store.ReadProblem, refused.Message);
        Assert.Equal(before, File.ReadAllBytes(path));
    }
}

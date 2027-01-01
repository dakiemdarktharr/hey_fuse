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
    [Theory]
    [InlineData("2", " Right ", " 1 ")]
    [InlineData(" RightCtrl ", "3", " english ")]
    public void Quoted_numbers_and_padded_enum_names_keep_other_settings(string key, string edge, string language)
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        File.WriteAllText(path, $$"""{"SummonKey":"{{key}}","IslandEdge":"{{edge}}","Language":"{{language}}","SoundEnabled":false}""");
        var store = new SettingsStore(path);
        Assert.Equal(new FuseSettings(UiLanguage.English, SummonKey: SummonKey.RightCtrl, IslandEdge: ScreenEdge.Right, SoundEnabled: false), store.Current);
        Assert.True(File.Exists(path));
    }

    [Fact]
    public async Task Saved_settings_come_back_and_are_announced()
    {
        using var folder = new TempFolder();
        var path = folder.File(Path.Combine("new", "settings.json"));
        var store = new SettingsStore(path);
        Assert.Equal(new FuseSettings(), store.Current);
        FuseSettings? announced = null;
        store.Changed += s => announced = s;

        var changed = new FuseSettings(UiLanguage.English, VoiceEnabled: true, ScreenshotFolder: @"D:\Ảnh chụp", MenuKeyEnabled: false);
        await store.SaveAsync(changed);

        Assert.Equal(changed, announced);
        Assert.Equal(changed, new SettingsStore(path).Current);
        Assert.Equal([path], Directory.GetFiles(Path.GetDirectoryName(path)!));
    }

    [Fact]
    public void Someone_who_used_Fuse_in_Vietnamese_keeps_their_settings_and_gets_English()
    {
        using var folder = new TempFolder();
        File.WriteAllText(folder.File("settings.json"), """{ "Language": "Vietnamese", "VoiceEnabled": true }""");
        Assert.Equal(new FuseSettings(UiLanguage.English, VoiceEnabled: true), new SettingsStore(folder.File("settings.json")).Current);
    }

    [Fact]
    public void Settings_from_an_older_version_get_defaults_for_what_is_missing()
    {
        using var folder = new TempFolder();
        File.WriteAllText(folder.File("settings.json"), """{ "Language": "English", "RemovedLater": 1 }""");
        Assert.Equal(new FuseSettings(UiLanguage.English), new SettingsStore(folder.File("settings.json")).Current);
    }

    [Fact]
    public async Task Settings_that_are_there_but_cannot_be_opened_are_not_a_first_launch()
    {
        // A folder in the file's place: Windows refuses to read it, though something is there.
        using var folder = new TempFolder();
        Directory.CreateDirectory(folder.File("settings.json"));
        var store = new SettingsStore(folder.File("settings.json"), tries: 2, pause: TimeSpan.Zero);
        Assert.NotNull(store.ReadProblem);
        Assert.False(store.Current.ShareUsage);
        Assert.False(store.Current.KeepBrand);
        await Assert.ThrowsAsync<IOException>(() => store.SaveAsync(new(UiLanguage.English)));
    }

    [Theory, InlineData(""), InlineData("null"), InlineData("{ \"Language\": \"Eng"), InlineData("{ \"Language\": \"Klingon\" }")]
    public async Task Damaged_file_is_kept_aside_and_reported(string content)
    {
        using var folder = new TempFolder();
        File.WriteAllText(folder.File("settings.json"), content);
        var store = new SettingsStore(folder.File("settings.json"));
        // The user may have turned these off, and the file that said so is gone.
        Assert.Equal(new FuseSettings(KeepBrand: false, ShareUsage: false), store.Current);
        Assert.Equal(content, File.ReadAllText(store.UnreadableFile!));
        // Opened again before anything was saved, it still does not know what the user chose. Their next choice counts.
        var again = new SettingsStore(folder.File("settings.json"));
        Assert.Equal(store.Current, again.Current);
        await again.SaveAsync(again.Current with { ShareUsage = true });
        Assert.True(new SettingsStore(folder.File("settings.json")).Current.ShareUsage);
    }

    [Theory, InlineData(false), InlineData(true)]
    public async Task Starting_with_Windows_stays_as_it_is_when_the_settings_are_lost(bool now)
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        File.WriteAllText(path, "{ damaged");
        var store = new SettingsStore(path, () => now);
        Assert.Equal(now, store.Current.StartWithWindows);
        Assert.Equal(now, new SettingsStore(path, () => now).Current.StartWithWindows);
        // As the app saves it after such a start; then the file knows.
        await store.SaveAsync(store.Current with { Language = UiLanguage.English });
        Assert.Equal(now, new SettingsStore(path, () => !now).Current.StartWithWindows);
        // On in a new Fuse.
        Assert.True(new SettingsStore(folder.File("new.json"), () => false).Current.StartWithWindows);
    }

    [Fact]
    public async Task Failed_save_keeps_the_old_settings()
    {
        using var folder = new TempFolder();
        var path = folder.File("settings.json");
        var store = new SettingsStore(path) { WritePatience = TimeSpan.FromMilliseconds(100) };
        await store.SaveAsync(new(UiLanguage.English));
        using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.None))
            await Assert.ThrowsAsync<IOException>(() => store.SaveAsync(new(UiLanguage.Vietnamese)));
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
        Assert.Contains("could not read its settings file", store.ReadProblem);
        Assert.Contains("could not read its settings file", store.ReadProblem);
        Assert.IsAssignableFrom<IOException>(store.ReadFailure);
        Assert.Null(store.UnreadableFile);
        var refused = await Assert.ThrowsAsync<IOException>(() => store.SaveAsync(new(UiLanguage.Vietnamese)));
        Assert.Equal(store.ReadProblem, refused.Message);
        Assert.Equal(before, File.ReadAllBytes(path));
    }

    private const string EncryptionError = "The specified file could not be encrypted.";

    private static SettingsStore WithWriter(TempFolder folder, Action<FuseSettings> write, int patienceMs) =>
        new(folder.File("settings.json"), 1, TimeSpan.Zero, write) { WritePatience = TimeSpan.FromMilliseconds(patienceMs), WritePause = TimeSpan.FromMilliseconds(5) };

    [Fact]
    public async Task A_write_that_fails_a_few_times_and_then_works_is_a_saved_setting()
    {
        using var folder = new TempFolder();
        var tries = 0;
        FuseSettings? written = null;
        var store = WithWriter(folder, s =>
        {
            tries++;
            if (tries == 1) throw new IOException(EncryptionError, unchecked((int)0x80071770));
            if (tries < 4) throw new UnauthorizedAccessException("Access to the path is denied.");
            written = s;
        }, patienceMs: 30_000);
        var announced = new List<FuseSettings>();
        store.Changed += announced.Add;
        var changed = new FuseSettings(UiLanguage.English, VoiceEnabled: true);
        await store.SaveAsync(changed);
        Assert.Equal(4, tries);
        Assert.Equal((changed, changed), (written, store.Current));
        Assert.Equal([changed], announced);
    }

    [Theory]
    [InlineData(0x80071770, "Windows did not let Fuse write to")]
    [InlineData(0x80070070, "the disk is full")]
    public async Task A_write_that_always_fails_says_what_to_do_and_keeps_the_old_settings(uint error, string says)
    {
        using var folder = new TempFolder();
        var tries = 0;
        var store = WithWriter(folder, _ =>
        {
            tries++;
            throw new IOException(EncryptionError, unchecked((int)error));
        }, patienceMs: 1_000); // a busy PC may take longer than 100 ms for the first try alone
        var before = store.Current;
        store.Changed += _ => Assert.Fail("Nothing was saved.");
        var e = await Assert.ThrowsAsync<IOException>(() => store.SaveAsync(new(UiLanguage.English)));
        Assert.StartsWith(says, e.Message);
        Assert.DoesNotContain(EncryptionError, e.Message);
        Assert.Equal(EncryptionError, e.InnerException!.Message);
        Assert.True(tries > 1);
        Assert.Equal(before, store.Current);
    }

    [Fact]
    public async Task Trying_again_does_not_hold_up_the_caller_and_takes_a_newer_change_along()
    {
        using var folder = new TempFolder();
        var works = false;
        var written = new List<FuseSettings>();
        var store = WithWriter(folder, s =>
        {
            if (!Volatile.Read(ref works)) throw new IOException(EncryptionError);
            written.Add(s);
        }, patienceMs: 30_000);
        var first = store.SaveAsync(store.Current with { ShareUsage = false });
        Assert.False(first.IsCompleted);
        var second = store.SaveAsync(store.Current with { VoiceEnabled = true });
        Volatile.Write(ref works, true);
        await Task.WhenAll(first, second);
        Assert.Equal(new FuseSettings() with { ShareUsage = false, VoiceEnabled = true }, written[^1]);
        Assert.Equal(written[^1], store.Current);
    }

    [Fact]
    public async Task Saves_waiting_together_all_fail_together_and_a_later_one_can_work()
    {
        using var folder = new TempFolder();
        var works = false;
        FuseSettings? written = null;
        var store = WithWriter(folder, s =>
        {
            if (!Volatile.Read(ref works)) throw new IOException(EncryptionError);
            written = s;
        }, patienceMs: 100);
        var saves = Enumerable.Range(0, 3).Select(i => store.SaveAsync(store.Current with { ScreenshotFolder = i.ToString() })).ToList();
        // None may report success after the change was given up, which writing the old settings again would look like.
        foreach (var save in saves) await Assert.ThrowsAsync<IOException>(() => save);
        Assert.Equal(new FuseSettings(), store.Current);
        Assert.Null(written);

        Volatile.Write(ref works, true);
        await store.SaveAsync(store.Current with { VoiceEnabled = true });
        Assert.Equal(new FuseSettings(VoiceEnabled: true), written);
    }
}

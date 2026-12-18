using System.Globalization;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>
/// Settings in one JSON file, replaced atomically so a crash or power cut never leaves half a file. <see cref="Current"/>
/// changes as soon as a save is asked for, so a change made right after another builds on it; saves are written one at a
/// time and the newest one always ends up in the file.
/// </summary>
public sealed class SettingsStore : ISettingsStore
{
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true, Converters = { new JsonStringEnumConverter() } };
    private readonly string _path;
    private readonly SemaphoreSlim _writing = new(1, 1);
    private readonly Lock _gate = new();
    private FuseSettings _current = new(), _saved = new();
    /// <summary>Numbers of the newest save asked for and the newest one in the file.</summary>
    private long _wanted, _written;

    public static string DefaultPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Fuse", "settings.json");

    public SettingsStore(string? path = null) : this(path, tries: 10, pause: TimeSpan.FromMilliseconds(200))
    {
    }

    /// <param name="tries">How often to try reading a file another program holds, such as OneDrive or antivirus.</param>
    internal SettingsStore(string? path, int tries, TimeSpan pause)
    {
        _path = Path.GetFullPath(path ?? DefaultPath);
        for (var attempt = 1; ; attempt++)
        {
            try
            {
                Load();
                return;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                if (attempt < tries)
                {
                    Thread.Sleep(pause);
                    continue;
                }
                // Used for now, but never written over the user's file. What the user chose is unknown, so nothing is shared or
                // remembered, and this is not a first launch: no language question, no practice.
                _current = _saved = new(CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "vi" ? UiLanguage.Vietnamese : UiLanguage.English,
                    KeepBrand: false, TutorialDone: true, ShareUsage: false);
                ReadProblem = $"Fuse không đọc được tệp cài đặt {_path} ({e.Message}) nên đang dùng cài đặt mặc định và sẽ không lưu gì vào tệp đó. "
                    + "Có thể OneDrive hoặc phần mềm diệt virus đang giữ tệp: đợi một lát rồi mở lại Fuse. / "
                    + $"Fuse could not read its settings file {_path} ({e.Message}), so it is using default settings and will not save over that file. "
                    + "OneDrive or antivirus software may be holding it: wait a moment, then open Fuse again.";
                ReadFailure = e;
                return;
            }
        }
    }

    private void Load()
    {
        if (!File.Exists(_path)) return;
        string text;
        using (var file = new FileStream(_path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
        using (var reader = new StreamReader(file))
            text = reader.ReadToEnd();
        try
        {
            _current = _saved = JsonSerializer.Deserialize<FuseSettings>(text, Json) ?? throw new JsonException("The file holds null.");
        }
        catch (JsonException)
        {
            var aside = $"{_path}.unreadable-{DateTime.Now:yyyyMMdd-HHmmss}";
            File.Move(_path, aside, overwrite: true);
            UnreadableFile = aside;
        }
    }

    public FuseSettings Current
    {
        get { lock (_gate) return _current; }
    }

    /// <summary>Set when the saved settings were damaged: defaults are in use and the old file was kept here. The app must tell the user.</summary>
    public string? UnreadableFile { get; private set; }

    /// <summary>
    /// Set when the settings file exists but could not be read, even after waiting: a message in Vietnamese and English (the
    /// language is in the file) saying what failed and what to do. Defaults are in use, with sharing and remembering off, and
    /// saving is refused, so the user's own settings are never replaced. The app must show it, and must not act on these
    /// settings outside Fuse, such as turning starting with Windows on.
    /// </summary>
    public string? ReadProblem { get; }

    /// <summary>The cause behind <see cref="ReadProblem"/>, for the log.</summary>
    public Exception? ReadFailure { get; }

    /// <summary>Raised once settings are in the file, in the order they were saved. Not raised for a save a newer one replaced
    /// before it was written. A handler must not wait for a save of its own.</summary>
    public event Action<FuseSettings>? Changed;

    /// <param name="ct">Only stops a save that has not begun: once <see cref="Current"/> has changed, the file follows.</param>
    /// <exception cref="IOException">The file could not be written, or could not be read at start (<see cref="ReadProblem"/>).
    /// <see cref="Current"/> goes back to what is in the file, unless a newer save was asked for meanwhile.</exception>
    public async Task SaveAsync(FuseSettings settings, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        if (ReadProblem is not null) throw new IOException(ReadProblem, ReadFailure);
        long mine;
        lock (_gate)
        {
            _current = settings;
            mine = ++_wanted;
        }
        await _writing.WaitAsync(CancellationToken.None).ConfigureAwait(false);
        try
        {
            FuseSettings latest;
            long number;
            lock (_gate)
            {
                // A newer save already wrote this one's change along with its own.
                if (_written >= mine) return;
                (latest, number) = (_current, _wanted);
            }
            try
            {
                await Task.Run(() => Write(latest), CancellationToken.None).ConfigureAwait(false);
            }
            catch
            {
                lock (_gate)
                    if (_wanted == number) _current = _saved;
                throw;
            }
            lock (_gate) (_saved, _written) = (latest, number);
            Changed?.Invoke(latest);
        }
        finally
        {
            _writing.Release();
        }
    }

    private void Write(FuseSettings settings)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
        var temp = _path + ".tmp";
        using (var file = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            JsonSerializer.Serialize(file, settings, Json);
            file.Flush(flushToDisk: true);
        }
        File.Move(temp, _path, overwrite: true);
    }
}

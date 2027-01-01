using System.Diagnostics;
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
    /// <summary>Numbers of the newest save asked for, the newest one in the file, and the newest one given up on.</summary>
    private long _wanted, _written, _failed;
    private Exception? _failure;
    private readonly Action<FuseSettings> _write;
    private readonly Func<bool> _startsWithWindows;

    /// <summary>How long a save keeps trying before it reports failure, and how long it waits between tries.</summary>
    internal TimeSpan WritePatience { get; init; } = TimeSpan.FromSeconds(3);
    internal TimeSpan WritePause { get; init; } = TimeSpan.FromMilliseconds(150);

    public static string DefaultPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Fuse", "settings.json");

    /// <param name="startsWithWindows">Whether Fuse starts with Windows now. Asked only when the settings that said so are lost.</param>
    public SettingsStore(string? path = null, Func<bool>? startsWithWindows = null) : this(path, tries: 10, pause: TimeSpan.FromMilliseconds(200), startsWithWindows: startsWithWindows)
    {
    }

    /// <param name="tries">How often to try reading a file another program holds, such as OneDrive or antivirus.</param>
    /// <param name="write">Replaces writing the file, in tests.</param>
    internal SettingsStore(string? path, int tries, TimeSpan pause, Action<FuseSettings>? write = null, Func<bool>? startsWithWindows = null)
    {
        _startsWithWindows = startsWithWindows ?? (() => true);
        _write = write ?? Write;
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
                // remembered, and this is not a first launch: no practice.
                _current = _saved = new(UiLanguage.English,
                    KeepBrand: false, TutorialDone: true, ShareUsage: false, StartWithWindows: _startsWithWindows());
                ReadProblem = $"Fuse could not read its settings file {_path} ({e.Message}), so it is using default settings and will not save over that file. "
                    + "OneDrive or antivirus software may be holding it: wait a moment, then open Fuse again.";
                ReadFailure = e;
                return;
            }
        }
    }

    private void Load()
    {
        string text;
        try
        {
            using var file = new FileStream(_path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(file);
            text = reader.ReadToEnd();
        }
        // Only a file that is truly not there means a first launch: one that Windows keeps from us may hold the user's choices.
        catch (Exception e) when (e is FileNotFoundException or DirectoryNotFoundException)
        {
            // Damaged settings put aside, and none saved since: what the user had chosen is still unknown.
            if (e is FileNotFoundException && Directory.EnumerateFiles(Path.GetDirectoryName(_path)!, Path.GetFileName(_path) + ".unreadable-*").Any()) _current = _saved = NothingShared;
            return;
        }
        try
        {
            var read = JsonSerializer.Deserialize<FuseSettings>(text, Json) ?? throw new JsonException("The file holds null.");
            _current = _saved = read.Language is null ? read : read with { Language = UiLanguage.English };
        }
        catch (JsonException)
        {
            var aside = $"{_path}.unreadable-{DateTime.Now:yyyyMMdd-HHmmss}";
            File.Move(_path, aside, overwrite: true);
            UnreadableFile = aside;
            // What the user had turned off is lost with the file, so nothing is shared or remembered until they say so again.
            _current = _saved = NothingShared;
        }
    }

    private FuseSettings NothingShared => new(KeepBrand: false, ShareUsage: false, StartWithWindows: _startsWithWindows());

    public FuseSettings Current
    {
        get { lock (_gate) return _current; }
    }

    /// <summary>Set when the saved settings were damaged: defaults are in use and the old file was kept here. The app must tell the user.</summary>
    public string? UnreadableFile { get; private set; }

    /// <summary>
    /// Set when the settings file exists but could not be read, even after waiting: a message saying what failed and what to do. Defaults are in use, with sharing and remembering off, and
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
    /// <exception cref="IOException">The file could not be written even after trying for about 3 s, or could not be read at start (<see cref="ReadProblem"/>).
    /// <see cref="Current"/> goes back to what is in the file, unless a newer save was asked for meanwhile. The message says what to do.</exception>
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
            for (var since = Stopwatch.GetTimestamp(); ; await Task.Delay(WritePause, CancellationToken.None).ConfigureAwait(false))
            {
                FuseSettings latest;
                long number;
                lock (_gate)
                {
                    // A newer save already wrote this one's change along with its own, or failed with it.
                    if (_written >= mine) return;
                    if (_failed >= mine) throw NotSaved(_failure);
                    (latest, number) = (_current, _wanted);
                }
                try
                {
                    await Task.Run(() => _write(latest), CancellationToken.None).ConfigureAwait(false);
                }
                catch (Exception e)
                {
                    // Often over in a moment: Windows still starting its encryption service, or a virus scanner holding the file.
                    var mayPass = e is IOException or UnauthorizedAccessException;
                    if (mayPass && Stopwatch.GetElapsedTime(since) < WritePatience) continue;
                    lock (_gate)
                    {
                        (_failed, _failure) = (number, e);
                        if (_wanted == number) _current = _saved;
                    }
                    if (mayPass) throw NotSaved(e);
                    throw;
                }
                lock (_gate) (_saved, _written) = (latest, number);
                Changed?.Invoke(latest);
                return;
            }
        }
        finally
        {
            _writing.Release();
        }
    }

    /// <summary>Reads on from "Settings could not be saved:". The Windows error is the inner exception, for the log.</summary>
    private IOException NotSaved(Exception? cause)
    {
        const int diskFull = unchecked((int)0x80070070);
        return new(cause?.HResult == diskFull
            ? "the disk is full. Free some space, then make the change again."
            : $"Windows did not let Fuse write to {_path}. Wait a moment, then make the change again. If it still fails, restart the computer.", cause);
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

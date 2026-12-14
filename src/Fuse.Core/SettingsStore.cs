using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using Fuse.Contracts;

namespace Fuse.Core;

/// <summary>Settings in one JSON file, replaced atomically so a crash or power cut never leaves half a file.</summary>
public sealed class SettingsStore : ISettingsStore
{
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true, Converters = { new JsonStringEnumConverter() } };
    private readonly string _path;
    private readonly SemaphoreSlim _writing = new(1, 1);
    private volatile FuseSettings _current = new();

    public static string DefaultPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Fuse", "settings.json");

    public SettingsStore(string? path = null)
    {
        _path = Path.GetFullPath(path ?? DefaultPath);
        if (!File.Exists(_path)) return;
        try
        {
            _current = JsonSerializer.Deserialize<FuseSettings>(File.ReadAllText(_path), Json) ?? throw new JsonException("The file holds null.");
        }
        catch (JsonException)
        {
            UnreadableFile = $"{_path}.unreadable-{DateTime.Now:yyyyMMdd-HHmmss}";
            File.Move(_path, UnreadableFile, overwrite: true);
        }
    }

    public FuseSettings Current => _current;

    /// <summary>Set when the saved settings were damaged: defaults are in use and the old file was kept here. The app must tell the user.</summary>
    public string? UnreadableFile { get; }

    public event Action<FuseSettings>? Changed;

    public async Task SaveAsync(FuseSettings settings, CancellationToken ct = default)
    {
        await _writing.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
            var temp = _path + ".tmp";
            await using (var file = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                await JsonSerializer.SerializeAsync(file, settings, Json, ct).ConfigureAwait(false);
                file.Flush(flushToDisk: true);
            }
            File.Move(temp, _path, overwrite: true);
            _current = settings;
        }
        finally
        {
            _writing.Release();
        }
        Changed?.Invoke(settings);
    }
}

using System.Collections.Concurrent;

namespace Fuse.Editing;

/// <summary>
/// Pictures a plan may insert: ones Fuse made or the user dropped in. Plans name a picture on the shelf and never a path,
/// so a manipulated model cannot pull in other files or reach a network share.
/// </summary>
public sealed class PictureShelf
{
    private const long MaxBytes = 50 * 1024 * 1024;
    private readonly ConcurrentDictionary<string, string> _paths = new(StringComparer.OrdinalIgnoreCase);

    public IReadOnlyCollection<string> Names => [.. _paths.Keys.Order()];

    /// <summary>Returns the name plans use. Throws <see cref="ArgumentException"/> when the file is not a local PNG or JPEG.</summary>
    public string Add(string path)
    {
        var full = Path.GetFullPath(path);
        if (full.StartsWith(@"\\", StringComparison.Ordinal)) throw new ArgumentException("Pictures must be on this computer.", nameof(path));
        if (!File.Exists(full)) throw new ArgumentException($"There is no file {full}.", nameof(path));
        if (new FileInfo(full).Length > MaxBytes) throw new ArgumentException("The picture is larger than 50 MB.", nameof(path));
        Span<byte> head = stackalloc byte[8];
        using (var file = File.OpenRead(full)) head = head[..file.ReadAtLeast(head, head.Length, throwOnEndOfStream: false)];
        if (!head.StartsWith((ReadOnlySpan<byte>)[0x89, 0x50, 0x4E, 0x47]) && !head.StartsWith((ReadOnlySpan<byte>)[0xFF, 0xD8, 0xFF]))
            throw new ArgumentException("Only PNG and JPEG pictures can be inserted.", nameof(path));

        var name = Path.GetFileName(full);
        for (var i = 2; !_paths.TryAdd(name, full) && !string.Equals(_paths.GetValueOrDefault(name), full, StringComparison.OrdinalIgnoreCase); i++)
            name = $"{Path.GetFileNameWithoutExtension(full)} {i}{Path.GetExtension(full)}";
        return name;
    }

    internal string? Find(string name) => _paths.GetValueOrDefault(name);
}

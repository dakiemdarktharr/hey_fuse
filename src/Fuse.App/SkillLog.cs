using System.IO;
using System.Text.Json;

namespace Fuse.App;

/// <summary>
/// How many reviews found each kind of flaw, kept on this PC only when the user turns it on. Holds principle names and numbers,
/// never pictures or text from the work.
/// </summary>
internal sealed class SkillLog(string path)
{
    private readonly Lock _lock = new();

    public static string DefaultPath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "skills.json");

    /// <summary>Counts so far. Empty when there is no log yet. A damaged file is reported, not silently reset.</summary>
    public IReadOnlyDictionary<string, int> Read()
    {
        lock (_lock)
        {
            if (!File.Exists(path)) return new Dictionary<string, int>();
            try
            {
                return JsonSerializer.Deserialize<Dictionary<string, int>>(File.ReadAllText(path)) ?? new Dictionary<string, int>();
            }
            catch (JsonException e)
            {
                throw new InvalidDataException($"The skill log at {path} is damaged.", e);
            }
        }
    }

    /// <summary>One review counts each principle once, however many flaws share it.</summary>
    public void Record(IEnumerable<string> principles)
    {
        var found = principles.Where(p => p.Length > 0).Select(p => p.ToLowerInvariant()).Distinct().ToList();
        if (found.Count == 0) return;
        lock (_lock)
        {
            var counts = new Dictionary<string, int>(Read());
            foreach (var p in found) counts[p] = counts.GetValueOrDefault(p) + 1;
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            var temp = path + ".tmp";
            File.WriteAllText(temp, JsonSerializer.Serialize(counts));
            File.Move(temp, path, overwrite: true);
        }
    }

    public void Delete()
    {
        lock (_lock) File.Delete(path);
    }
}

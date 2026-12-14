using System.Diagnostics;
using System.IO;

namespace Fuse.App;

/// <summary>A text log on this PC for finding problems. It starts over at 1 MB, keeping one older file.</summary>
internal sealed class Log(string path)
{
    private const long MaxBytes = 1024 * 1024;
    private readonly Lock _lock = new();

    public void Write(string message)
    {
        lock (_lock)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                if (File.Exists(path) && new FileInfo(path).Length > MaxBytes) File.Move(path, path + ".old", overwrite: true);
                File.AppendAllText(path, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {message}{Environment.NewLine}");
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                // A full disk must not stop an answer.
                Trace.TraceError($"Fuse could not write its log: {e.Message}");
            }
        }
    }
}

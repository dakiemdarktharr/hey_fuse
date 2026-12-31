using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media.Imaging;

namespace Fuse.Overlay.Panels;

/// <summary>What Ctrl+V would bring: a picture, files copied in Explorer, or neither (then the text box pastes text as usual).</summary>
internal sealed record Pasted(BitmapSource? Image, IReadOnlyList<string> Files);

/// <summary>
/// Pictures pasted into a text box become files beside the question, saved as PNG in a folder of Fuse's own,
/// because the brain reads files. Text on the clipboard always wins, so pasting words never turns into a picture.
/// </summary>
internal sealed class Pasting(Func<Pasted?> read, string folder)
{
    public static readonly string DefaultFolder = Path.Combine(Path.GetTempPath(), "Fuse", "pasted");
    public static Pasting FromClipboard() => new(ReadClipboard, DefaultFolder);

    private static readonly string[] PictureEndings = [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".tif", ".tiff"];

    public string Folder => folder;

    /// <summary>Not every Windows reads WebP. The others it always does.</summary>
    private static bool MayBeUnknown(string path) => Path.GetExtension(path).Equals(".webp", StringComparison.OrdinalIgnoreCase);

    public static bool IsPicture(string path) => PictureEndings.Contains(Path.GetExtension(path).ToLowerInvariant());

    /// <summary>Ctrl+V in <paramref name="box"/> adds pictures and files through <paramref name="add"/>, or says what failed through <paramref name="failed"/>; null clears what it said of the paste before.</summary>
    public void Attach(TextBox box, Action<string> add, Action<string?> failed)
    {
        CommandManager.AddPreviewExecutedHandler(box, (_, e) =>
        {
            if (e.Command != ApplicationCommands.Paste) return;
            if (read() is not { } pasted) return;
            e.Handled = true;
            failed(null);
            foreach (var file in pasted.Files) add(file);
            if (pasted.Image is not { } image) return;
            try
            {
                add(Save(image));
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or NotSupportedException)
            {
                failed(Words.Get("PasteFailed", folder, error.Message));
            }
        });
    }

    /// <summary>Writes the picture as a new PNG file and gives its full path.</summary>
    public string Save(BitmapSource image)
    {
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, $"pasted-{DateTime.Now:yyyyMMdd-HHmmss-fff}-{Guid.NewGuid().ToString("N")[..6]}.png");
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using (var file = File.Create(path)) encoder.Save(file);
        return path;
    }

    /// <summary>Null when the clipboard holds text, or nothing Fuse would take as a picture or a file.</summary>
    private static Pasted? ReadClipboard()
    {
        try
        {
            if (Clipboard.ContainsText()) return null;
            if (Clipboard.ContainsFileDropList())
            {
                var files = Clipboard.GetFileDropList().Cast<string>().Where(File.Exists).ToArray();
                return files.Length == 0 ? null : new(null, files);
            }
            return Clipboard.ContainsImage() && Clipboard.GetImage() is { } image ? new(image, []) : null;
        }
        catch (System.Runtime.InteropServices.COMException)
        {
            // Another app holds the clipboard this moment; the box pastes as it would without Fuse.
            return null;
        }
    }

    /// <summary>Takes damaged pictures off the list, which Claude could not read either, and says which; null when there is none.</summary>
    public static string? DropDamaged(List<string> files)
    {
        var damaged = files.Where(f =>
        {
            Thumbnail(f, out var isDamaged);
            return isDamaged;
        }).ToArray();
        if (damaged.Length == 0) return null;
        files.RemoveAll(damaged.Contains);
        return Words.Get("PictureDamaged", string.Join(", ", damaged.Select(Path.GetFileName)));
    }

    /// <summary>A small picture of a file for its line in a list, or null when it is not a picture or cannot be read.</summary>
    public static Image? Thumbnail(string path, double height = 28) => Thumbnail(path, out _, height);

    /// <param name="isDamaged">It is a kind of picture Windows knows, and the file is cut off or wrong inside. A kind Windows does not know is not called damaged.</param>
    private static Image? Thumbnail(string path, out bool isDamaged, double height = 28)
    {
        isDamaged = false;
        if (!IsPicture(path)) return null;
        try
        {
            var picture = new BitmapImage();
            picture.BeginInit();
            picture.UriSource = new Uri(path);
            picture.DecodePixelHeight = (int)(height * 2);
            picture.CacheOption = BitmapCacheOption.OnLoad;
            picture.EndInit();
            picture.Freeze();
            return new Image { Source = picture, Height = height, MaxWidth = height * 2, Stretch = System.Windows.Media.Stretch.Uniform, Margin = new(0, 0, 8, 0) };
        }
        // An empty file and one cut off early hold nothing Windows would know them by, so it calls them a kind it does not support.
        catch (Exception e) when (e is FileFormatException or OverflowException || e is NotSupportedException && !MayBeUnknown(path))
        {
            isDamaged = true;
            return null;
        }
        catch (Exception e) when (e is IOException or NotSupportedException or UnauthorizedAccessException or ArgumentException or System.Runtime.InteropServices.COMException)
        {
            return null;
        }
    }
}

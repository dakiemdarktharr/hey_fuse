using System.IO;
using System.IO.Compression;
using System.Text;
using System.Xml;
using Fuse.Contracts;

namespace Fuse.Brain;

/// <summary>Reads files the user dropped in, so the model needs no file tools of its own.</summary>
internal static class Attachments
{
    public const int MaxImageBytes = 3_700_000; // 5 MB once base64-encoded
    public const int MaxPdfBytes = 20_000_000;
    /// <summary>About 100 thousand tokens. Longer files are refused, never cut silently.</summary>
    public const int MaxCharacters = 300_000;
    /// <summary>Formatting makes a Word file's XML far longer than its text. This only stops a file that unpacks to fill memory.</summary>
    private const int MaxWordXml = 30_000_000;

    private static readonly Dictionary<string, string> Images = new(StringComparer.OrdinalIgnoreCase)
    { [".png"] = "image/png", [".jpg"] = "image/jpeg", [".jpeg"] = "image/jpeg", [".webp"] = "image/webp", [".gif"] = "image/gif" };
    private static readonly HashSet<string> TextFiles = new(StringComparer.OrdinalIgnoreCase)
    { ".txt", ".md", ".csv", ".tsv", ".json", ".srt", ".vtt", ".html", ".htm", ".xml", ".svg", ".css", ".log", ".yaml", ".yml" };

    public static bool IsPicture(string path) => Images.ContainsKey(Path.GetExtension(path));

    /// <returns>Content blocks for the message, and how to wrap text so it reads as data.</returns>
    public static async Task<List<object>> ReadAsync(IReadOnlyList<string> paths, string fence, UiLanguage language, CancellationToken ct)
    {
        var blocks = new List<object>();
        var characters = 0;
        foreach (var path in paths)
        {
            var name = Path.GetFileName(path);
            var kind = Path.GetExtension(path);
            try
            {
                if (Images.TryGetValue(kind, out var mediaType))
                {
                    var bytes = await ReadLimitedAsync(path, name, MaxImageBytes, language, ct);
                    blocks.Add(TextBlock($"<{fence} kind=\"attached image\" name=\"{name}\"/>"));
                    blocks.Add(ImageBlock(mediaType, bytes));
                }
                else if (kind.Equals(".pdf", StringComparison.OrdinalIgnoreCase))
                {
                    var bytes = await ReadLimitedAsync(path, name, MaxPdfBytes, language, ct);
                    blocks.Add(new { type = "document", title = name, source = new { type = "base64", media_type = "application/pdf", data = Convert.ToBase64String(bytes) } });
                }
                else
                {
                    string text;
                    if (kind.Equals(".docx", StringComparison.OrdinalIgnoreCase)) text = ReadWord(path, name, language, ct);
                    else if (TextFiles.Contains(kind)) text = new FileInfo(path).Length <= MaxCharacters * 4L ? await File.ReadAllTextAsync(path, ct) : throw TooLong(name, language);
                    else throw new BrainException(Say.In(language,
                        $"Fuse chưa đọc được loại file của \"{name}\". Hãy lưu lại thành PDF, DOCX, TXT hoặc ảnh.",
                        $"Fuse can't read this type of file: \"{name}\". Save it as PDF, DOCX, TXT or an image."), $"Unsupported attachment type {kind}");
                    characters += text.Length;
                    if (characters > MaxCharacters) throw TooLong(name, language);
                    blocks.Add(TextBlock($"<{fence} kind=\"attached file\" name=\"{name}\">\n{text}\n</{fence}>"));
                }
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidDataException or XmlException or NotSupportedException)
            {
                throw new BrainException(Say.In(language,
                    $"Không mở được \"{name}\". Kiểm tra file còn ở đó và không bị app khác khóa.",
                    $"Couldn't open \"{name}\". Check that it still exists and isn't locked by another app."), e.Message, e);
            }
        }
        return blocks;
    }

    public static object TextBlock(string text) => new { type = "text", text };
    public static object ImageBlock(string mediaType, byte[] bytes) =>
        new { type = "image", source = new { type = "base64", media_type = mediaType, data = Convert.ToBase64String(bytes) } };

    private static BrainException TooLong(string name, UiLanguage language) => new(Say.In(language,
        $"\"{name}\" quá dài để đọc một lần. Hãy chia nhỏ file rồi thử lại.",
        $"\"{name}\" is too long to read at once. Split the file and try again."), $"Attachments exceed {MaxCharacters} characters");

    private static async Task<byte[]> ReadLimitedAsync(string path, string name, int limit, UiLanguage language, CancellationToken ct)
    {
        if (new FileInfo(path).Length > limit) throw new BrainException(Say.In(language,
            $"\"{name}\" quá lớn. Giới hạn là {limit / 1_000_000.0:0.#} MB.",
            $"\"{name}\" is too large. The limit is {limit / 1_000_000.0:0.#} MB."), $"Attachment over {limit} bytes");
        return await File.ReadAllBytesAsync(path, ct);
    }

    /// <summary>Reads as a stream and stops at the limit, so no document can fill memory.</summary>
    private static string ReadWord(string path, string name, UiLanguage language, CancellationToken ct)
    {
        const string W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        using var zip = ZipFile.OpenRead(path);
        var entry = zip.GetEntry("word/document.xml") ?? throw new InvalidDataException("No word/document.xml in the file.");
        using var stream = entry.Open();
        using var xml = XmlReader.Create(stream, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, MaxCharactersInDocument = MaxWordXml });
        var text = new StringBuilder();
        var inText = false;
        void EndLine() { if (text.Length > 0 && text[^1] != '\n') text.Append('\n'); }
        while (xml.Read())
        {
            ct.ThrowIfCancellationRequested();
            if (xml.NodeType is XmlNodeType.Element or XmlNodeType.EndElement)
            {
                var opens = xml.NodeType == XmlNodeType.Element;
                inText = opens && !xml.IsEmptyElement && xml.LocalName == "t" && xml.NamespaceURI == W;
                if (xml.NamespaceURI != W) continue;
                if (xml.LocalName == "p") EndLine(); // also at the start: a text box nests paragraphs inside a paragraph
                else if (opens && xml.LocalName == "tab") text.Append('\t');
                else if (opens && xml.LocalName == "br") text.Append('\n');
            }
            else if (inText && xml.NodeType is (XmlNodeType.Text or XmlNodeType.SignificantWhitespace or XmlNodeType.Whitespace or XmlNodeType.CDATA)) text.Append(xml.Value);
            if (text.Length > MaxCharacters) throw TooLong(name, language);
        }
        return text.ToString();
    }
}

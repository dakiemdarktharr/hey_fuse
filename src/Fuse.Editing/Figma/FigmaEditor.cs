using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using Fuse.Contracts;

namespace Fuse.Editing.Figma;

/// <summary>Edits the open Figma page through the Fuse Bridge plugin in <c>plugins/figma</c>. The plugin window has to stay open.</summary>
/// <param name="stepPause">How long each step stays visible before the next one.</param>
/// <param name="codeFile">Keeps the connection code, readable only by this Windows user, so it is typed only once.</param>
public sealed class FigmaEditor(Func<UiLanguage> language, PictureShelf pictures, TimeSpan? stepPause = null, string? codeFile = null)
    : BridgedEditor(DesignApp.FigmaWeb, FigmaActions.All, language, stepPause), IDisposable
{
    private const string Letters = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // without the ones that look alike
    private const string Protected = "dpapi:";
    private readonly string _codeFile = codeFile ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fuse", "figma-code.txt");
    private FigmaLink? _link;

    /// <summary>Where the plugin finds Fuse. Tests use a free port.</summary>
    internal int Port { get; init; } = FigmaLink.Port;

    /// <summary>What the user types into the plugin, like ABCD-EFGH-2345. It never leaves this PC. Empty until <see cref="Start"/>.</summary>
    public string ConnectionCode { get; private set; } = "";

    /// <summary>Starts waiting for the plugin. Call once when the app starts.</summary>
    public void Start()
    {
        if (_link is not null) return;
        var code = ReadCode();
        try { _link = new FigmaLink(code, Port); }
        catch (HttpListenerException e)
        {
            throw Say.Fail("Fuse không mở được kết nối cho Figma. Có thể một bản Fuse khác đang chạy; hãy đóng bản đó rồi mở lại Fuse.",
                "Fuse couldn't open its connection for Figma. Another Fuse may be running; close it and start Fuse again.", $"Port {Port}: {e.Message}", e);
        }
        ConnectionCode = $"{code[..4]}-{code[4..8]}-{code[8..]}";
    }

    public void Dispose() => _link?.Dispose();

    public override Task<bool> IsAvailableAsync(CancellationToken ct = default) => Task.FromResult(_link?.Connected().Count == 1);

    /// <summary>Plugin windows that proved the code and are still polling. Zero before <see cref="Start"/>.</summary>
    public override int Connections => _link?.Connected().Count ?? 0;

    private string ReadCode()
    {
        var kept = File.Exists(_codeFile) ? File.ReadAllText(_codeFile).Trim() : "";
        if (Unprotect(kept) is { } code && IsCode(code)) return code;
        if (!IsCode(kept)) // else written in plain text by an older Fuse
        {
            kept = RandomNumberGenerator.GetString(Letters, FigmaProof.CodeLength);
            Directory.CreateDirectory(Path.GetDirectoryName(_codeFile)!);
        }
        // Replaced in one go, so a crash never loses the code the plugin already knows.
        var fresh = _codeFile + ".new";
        File.WriteAllText(fresh, Protected + Convert.ToBase64String(ProtectedData.Protect(Encoding.UTF8.GetBytes(kept), null, DataProtectionScope.CurrentUser)));
        File.Move(fresh, _codeFile, overwrite: true);
        return kept;
    }

    private static bool IsCode(string text) => text.Length == FigmaProof.CodeLength && text.All(Letters.Contains);

    /// <summary>Null when it is not protected, or not by this Windows user. Fuse then makes a new code and the plugin asks for it.</summary>
    private static string? Unprotect(string kept)
    {
        if (!kept.StartsWith(Protected, StringComparison.Ordinal)) return null;
        try { return Encoding.UTF8.GetString(ProtectedData.Unprotect(Convert.FromBase64String(kept[Protected.Length..]), null, DataProtectionScope.CurrentUser)); }
        catch (Exception e) when (e is FormatException or CryptographicException) { return null; }
    }

    private protected override IBridge TheOne() => (_link ?? throw new InvalidOperationException("Call Start first.")).Connected() switch
    {
        [var only] => only,
        [] => throw Say.Fail("Fuse chưa kết nối với Figma. Hãy mở file cần sửa rồi chạy plugin Fuse Bridge trong Figma.",
            "Fuse isn't connected to Figma. Open the file to change and run the Fuse Bridge plugin in Figma.", "No plugin is polling."),
        var many => throw Say.Fail("Plugin Fuse Bridge đang mở ở nhiều file Figma nên Fuse không biết sửa file nào. Hãy chỉ để mở ở một file.",
            "The Fuse Bridge plugin is open in several Figma files, so Fuse can't tell which to change. Keep it open in one.", $"{many.Count} plugins are polling."),
    };

    private protected override string DescriptionNote =>
        "\nPictures: " + (pictures.Names.Count == 0 ? "none" : string.Join(", ", pictures.Names.Select(n => $"\"{n}\"")));

    /// <summary>The plugin cannot read files, so a picture's name becomes its bytes here.</summary>
    private protected override JsonNode Value(string action, string name, object value)
    {
        if (name != "picture") return base.Value(action, name, value);
        var picture = (string)value;
        if (pictures.Find(picture) is not { } path || !File.Exists(path))
            throw Say.Fail($"Fuse không có ảnh \"{picture}\" để chèn. Hãy thả ảnh đó vào Fuse rồi thử lại.",
                $"Fuse has no picture \"{picture}\" to insert. Drop it into Fuse and try again.", $"No picture {picture}.");
        return JsonValue.Create(Convert.ToBase64String(File.ReadAllBytes(path)));
    }

    private protected override (string Vi, string En)? Sentence(string code, string name) => code switch
    {
        "silent" => ("Figma không trả lời. Hãy kiểm tra cửa sổ plugin Fuse Bridge còn mở rồi thử lại.", "Figma didn't answer. Check that the Fuse Bridge plugin window is still open, then try again."),
        "moved" => ("Figma đang mở file hoặc trang khác nên Fuse chưa sửa gì. Hãy yêu cầu lại trên trang đang mở.", "Another file or page is open in Figma now, so Fuse changed nothing. Ask again on the one you have open."),
        "locked" => ($"Layer \"{name}\" đang bị khóa nên Fuse không sửa. Hãy mở khóa rồi thử lại.", $"The layer \"{name}\" is locked, so Fuse left it alone. Unlock it and try again."),
        "font" => ($"Figma không có font cho \"{name}\" nên Fuse không sửa bước này. Hãy chọn font khác hoặc thêm font đó vào Figma.", $"Figma has no font for \"{name}\", so Fuse skipped this step. Pick another font or add it to Figma."),
        "auto_layout" => ($"\"{name}\" nằm trong khung auto layout nên vị trí do khung đó quyết định. Hãy yêu cầu đổi khoảng cách của khung.", $"\"{name}\" is inside an auto layout frame, which decides its position. Ask to change the frame's spacing instead."),
        "no_auto_layout" => ($"\"{name}\" không phải khung auto layout nên không có khoảng cách để sửa.", $"\"{name}\" isn't an auto layout frame, so it has no spacing to change."),
        "partly" => ("Figma chưa hoàn tác hết lượt sửa. Hãy kiểm tra trang và dùng Ctrl+Z nếu còn sót.", "Figma did not undo everything. Check the page and use Ctrl+Z for anything left."),
        _ => null,
    };
}

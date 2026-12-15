using Fuse.Contracts;

namespace Fuse.Editing.Blender;

/// <summary>Edits the open Blender scene through the Fuse Bridge add-on in <c>plugins/blender</c>.</summary>
/// <param name="stepPause">How long each step stays visible before the next one.</param>
/// <param name="bridgeFolder">Where the add-on says which port it uses.</param>
public sealed class BlenderEditor(Func<UiLanguage> language, TimeSpan? stepPause = null, string? bridgeFolder = null)
    : BridgedEditor(DesignApp.Blender, BlenderActions.All, language, stepPause)
{
    private readonly string _folder = bridgeFolder ?? BlenderLink.DefaultFolder;

    /// <summary>The process that must still be alive for its bridge file to count. Tests point it at themselves.</summary>
    internal string ProcessName { get; init; } = BlenderLink.ProcessName;

    public override Task<bool> IsAvailableAsync(CancellationToken ct = default) => Task.Run(() => BlenderLink.Running(_folder, ProcessName).Count == 1, ct);

    /// <summary>Running Blenders whose add-on wrote its bridge file. Whether the add-on answers is only known when Fuse sends it something.</summary>
    public override int Connections => BlenderLink.Running(_folder, ProcessName).Count;

    private protected override IBridge TheOne() => BlenderLink.Running(_folder, ProcessName) switch
    {
        [var only] => only,
        [] => throw Say.Fail("Fuse chưa kết nối được với Blender. Hãy mở Blender và bật add-on Fuse Bridge trong Preferences, mục Add-ons.",
            "Fuse isn't connected to Blender. Open Blender and turn on the Fuse Bridge add-on in Preferences, under Add-ons.", $"No live bridge in {_folder}."),
        var many => throw Say.Fail("Đang mở nhiều cửa sổ Blender nên Fuse không biết sửa ở đâu. Hãy chỉ để mở một cửa sổ rồi thử lại.",
            "Several Blenders are open, so Fuse can't tell which one to change. Keep one open and try again.", $"{many.Count} bridges are live."),
    };

    private protected override (string Vi, string En)? Sentence(string code, string name) => code switch
    {
        "silent" => ("Blender không trả lời. Hãy kiểm tra Blender còn chạy và add-on Fuse Bridge còn bật rồi thử lại.", "Blender didn't answer. Check that it is still running and the Fuse Bridge add-on is on, then try again."),
        "moved" => ("Blender đang mở file hoặc cảnh khác nên Fuse chưa sửa gì. Hãy yêu cầu lại trên cảnh đang mở.", "Another file or scene is open in Blender now, so Fuse changed nothing. Ask again on the one you have open."),
        "taken" => ($"Trong file đã có \"{name}\" nên Fuse không thêm trùng tên. Hãy yêu cầu lại.", $"The file already has \"{name}\", so Fuse didn't add another. Ask again."),
        "linked" => ($"\"{name}\" được lấy từ file khác nên không sửa được ở đây. Hãy sửa trong file gốc.", $"\"{name}\" comes from another file and can't be changed here. Edit the original file."),
        "animated" => ($"\"{name}\" đang có animation nên thay đổi này sẽ bị ghi đè. Hãy sửa keyframe hoặc xóa animation trước.", $"\"{name}\" is animated, so the change would be overwritten. Edit its keyframes or clear the animation first."),
        "flat" => ($"\"{name}\" dẹt theo hướng đó nên không đổi kích thước được.", $"\"{name}\" is flat in that direction, so it can't be resized that way."),
        "materials" => ($"\"{name}\" có nhiều material nên Fuse không biết sửa cái nào. Hãy sửa tay trong Material Properties.", $"\"{name}\" has several materials, so Fuse can't tell which to change. Change it in Material Properties."),
        "shader" => ($"\"{name}\" dùng texture hoặc node riêng nên Fuse không sửa để khỏi hỏng. Hãy sửa trong Shader Editor.", $"\"{name}\" uses textures or its own nodes, so Fuse left it alone. Change it in the Shader Editor."),
        "mode" => ("Blender chưa ở Object Mode. Hãy chuyển sang Object Mode rồi thử lại.", "Blender isn't in Object Mode. Switch to it and try again."),
        "busy" => ("Blender đang bận hoặc đang dùng dở một công cụ. Hãy xong việc đó rồi thử lại.", "Blender is busy or a tool is in use. Finish that and try again."),
        "undo_off" => ("Global Undo đang tắt nên Fuse chưa sửa, vì sẽ không hoàn tác được. Hãy bật lại trong Preferences, mục System.", "Global Undo is off, so Fuse changed nothing because it couldn't be undone. Turn it on in Preferences, under System."),
        _ => null,
    };
}

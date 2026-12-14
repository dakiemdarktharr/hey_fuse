using System.Runtime.CompilerServices;
using System.Text.Json.Nodes;
using Fuse.Contracts;

namespace Fuse.Editing.Blender;

/// <summary>Edits the open Blender scene through the Fuse Bridge add-on in <c>plugins/blender</c>.</summary>
/// <param name="stepPause">How long each step stays visible before the next one.</param>
/// <param name="bridgeFolder">Where the add-on says which port it uses.</param>
public sealed class BlenderEditor(Func<UiLanguage> language, TimeSpan? stepPause = null, string? bridgeFolder = null) : IAppEditor
{
    private readonly Say _say = new(language);
    private readonly SemaphoreSlim _one = new(1, 1);
    private readonly TimeSpan _pause = stepPause ?? TimeSpan.FromMilliseconds(350);
    private readonly string _folder = bridgeFolder ?? BlenderLink.DefaultFolder;
    private (int Pid, string Document)? _described;
    private BlenderLink? _last;

    public DesignApp App => DesignApp.Blender;
    public string ActionGuide => BlenderActions.All.Guide;

    /// <summary>True when exactly one Blender with the add-on is open.</summary>
    public Task<bool> IsAvailableAsync(CancellationToken ct = default) => Task.Run(() => BlenderLink.Running(_folder).Count == 1, ct);

    /// <inheritdoc/>
    public Task<string> DescribeAsync(CancellationToken ct = default) => Locked(async () =>
    {
        var link = TheOne();
        var reply = await SendAsync(link, "describe", null, ct).ConfigureAwait(false);
        _described = (link.Pid, (string)reply["document"]!);
        return (string)reply["text"]!;
    }, ct);

    public async IAsyncEnumerable<EditStep> ApplyAsync(EditPlan plan, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var steps = BlenderActions.All.Check(plan, _say);
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var link = TheOne();
            if (_described is { } d && d.Pid != link.Pid) throw Explain("moved", "", $"Blender {d.Pid} was described, {link.Pid} is open.");
            await SendAsync(link, "start", new() { ["steps"] = new JsonArray([.. steps.Select(Wire)]), ["document"] = _described?.Document }, ct).ConfigureAwait(false);
            _last = link;
            try
            {
                for (var i = 0; i < steps.Count; i++)
                {
                    if (i > 0) await Task.Delay(_pause, ct).ConfigureAwait(false);
                    ct.ThrowIfCancellationRequested();
                    // A started step always finishes, so a cancel never leaves half of one.
                    await SendAsync(link, "step", new() { ["step"] = Wire(steps[i]) }, CancellationToken.None).ConfigureAwait(false);
                    yield return steps[i].Source;
                }
            }
            finally { await SendAsync(link, "finish", null, CancellationToken.None).ConfigureAwait(false); }
        }
        finally { _one.Release(); }
    }

    public Task UndoLastPlanAsync(CancellationToken ct = default) => Locked(async () =>
    {
        var link = _last ?? throw _say.Fail("Không có lượt sửa nào để hoàn tác.", "There is nothing to undo.", "No plan was applied.");
        await SendAsync(link, "undo", null, CancellationToken.None).ConfigureAwait(false);
        _last = null;
        return true;
    }, ct);

    private async Task<T> Locked<T>(Func<Task<T>> work, CancellationToken ct)
    {
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try { return await work().ConfigureAwait(false); }
        finally { _one.Release(); }
    }

    private BlenderLink TheOne() => BlenderLink.Running(_folder) switch
    {
        [var only] => only,
        [] => throw _say.Fail("Fuse chưa kết nối được với Blender. Hãy mở Blender và bật add-on Fuse Bridge trong Preferences, mục Add-ons.",
            "Fuse isn't connected to Blender. Open Blender and turn on the Fuse Bridge add-on in Preferences, under Add-ons.", $"No live bridge in {_folder}."),
        var many => throw _say.Fail("Đang mở nhiều cửa sổ Blender nên Fuse không biết sửa ở đâu. Hãy chỉ để mở một cửa sổ rồi thử lại.",
            "Several Blenders are open, so Fuse can't tell which one to change. Keep one open and try again.", $"{many.Count} bridges are live."),
    };

    private static JsonNode Wire(CheckedStep step)
    {
        var arguments = new JsonObject();
        foreach (var (name, value) in step.Values)
            arguments[name] = value switch { double d => JsonValue.Create(d), bool b => JsonValue.Create(b), _ => JsonValue.Create((string)value) };
        return new JsonObject { ["action"] = step.Action, ["arguments"] = arguments };
    }

    private async Task<JsonObject> SendAsync(BlenderLink link, string command, JsonObject? values, CancellationToken ct)
    {
        JsonObject reply;
        try { reply = await link.SendAsync(command, values, ct).ConfigureAwait(false); }
        catch (IOException e)
        {
            throw _say.Fail("Blender không trả lời. Hãy kiểm tra Blender còn chạy và add-on Fuse Bridge còn bật rồi thử lại.",
                "Blender didn't answer. Check that it is still running and the Fuse Bridge add-on is on, then try again.", e.Message, e);
        }
        return (bool?)reply["ok"] == true ? reply : throw Explain((string?)reply["code"], (string?)reply["name"] ?? "", $"{command}: {(string?)reply["detail"]}");
    }

    private EditException Explain(string? code, string name, string detail)
    {
        var (vi, en) = code switch
        {
            "missing" => ($"Không thấy \"{name}\" trong cảnh đang mở nên Fuse không sửa tiếp. Hãy yêu cầu lại.", $"\"{name}\" isn't in the open scene, so Fuse stopped. Ask again."),
            "taken" => ($"Trong file đã có \"{name}\" nên Fuse không thêm trùng tên. Hãy yêu cầu lại.", $"The file already has \"{name}\", so Fuse didn't add another. Ask again."),
            "kind" => ($"\"{name}\" không thuộc loại sửa được theo cách này. Hãy chọn đối tượng khác.", $"\"{name}\" is not a kind of object that can be changed this way. Pick another one."),
            "linked" => ($"\"{name}\" được lấy từ file khác nên không sửa được ở đây. Hãy sửa trong file gốc.", $"\"{name}\" comes from another file and can't be changed here. Edit the original file."),
            "animated" => ($"\"{name}\" đang có animation nên thay đổi này sẽ bị ghi đè. Hãy sửa keyframe hoặc xóa animation trước.", $"\"{name}\" is animated, so the change would be overwritten. Edit its keyframes or clear the animation first."),
            "flat" => ($"\"{name}\" dẹt theo hướng đó nên không đổi kích thước được.", $"\"{name}\" is flat in that direction, so it can't be resized that way."),
            "materials" => ($"\"{name}\" có nhiều material nên Fuse không biết sửa cái nào. Hãy sửa tay trong Material Properties.", $"\"{name}\" has several materials, so Fuse can't tell which to change. Change it in Material Properties."),
            "shader" => ($"\"{name}\" dùng texture hoặc node riêng nên Fuse không sửa để khỏi hỏng. Hãy sửa trong Shader Editor.", $"\"{name}\" uses textures or its own nodes, so Fuse left it alone. Change it in the Shader Editor."),
            "mode" => ("Blender chưa ở Object Mode. Hãy chuyển sang Object Mode rồi thử lại.", "Blender isn't in Object Mode. Switch to it and try again."),
            "busy" => ("Blender đang bận hoặc đang dùng dở một công cụ. Hãy xong việc đó rồi thử lại.", "Blender is busy or a tool is in use. Finish that and try again."),
            "undo_off" => ("Global Undo đang tắt nên Fuse chưa sửa, vì sẽ không hoàn tác được. Hãy bật lại trong Preferences, mục System.", "Global Undo is off, so Fuse changed nothing because it couldn't be undone. Turn it on in Preferences, under System."),
            "moved" => ("Blender đang mở file hoặc cảnh khác nên Fuse chưa sửa gì. Hãy yêu cầu lại trên cảnh đang mở.", "Another file or scene is open in Blender now, so Fuse changed nothing. Ask again on the one you have open."),
            "nothing" => ("Không có lượt sửa nào để hoàn tác.", "There is nothing to undo."),
            "changed" => ("Cảnh đã có thay đổi khác sau lượt sửa của Fuse, nên Fuse không tự hoàn tác để khỏi mất phần đó. Hãy dùng Ctrl+Z trong Blender.", "The scene changed after Fuse's edit, so Fuse left it alone to keep those changes. Use Ctrl+Z in Blender."),
            _ => ("Blender không làm được bước này. Các bước trước vẫn hoàn tác được.", "Blender couldn't do this step. Earlier steps can still be undone."),
        };
        return _say.Fail(vi, en, detail);
    }
}

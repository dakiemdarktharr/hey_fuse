using Fuse.Contracts;

namespace Fuse.Editing.Blender;

/// <summary>Edits the open Blender scene through the Fuse Bridge add-on in <c>plugins/blender</c>.</summary>
/// <param name="stepPause">How long each step stays visible before the next one.</param>
/// <param name="bridgeFolder">Where the add-on says which port it uses.</param>
public sealed class BlenderEditor(TimeSpan? stepPause = null, string? bridgeFolder = null)
    : BridgedEditor(DesignApp.Blender, BlenderActions.All, stepPause)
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
        [] => throw Say.Fail("Fuse isn't connected to Blender. Open Blender and turn on the Fuse Bridge add-on in Preferences, under Add-ons.", $"No live bridge in {_folder}."),
        var many => throw Say.Fail("Several Blenders are open, so Fuse can't tell which one to change. Keep one open and try again.", $"{many.Count} bridges are live."),
    };

    private protected override string? Sentence(string code, string name) => code switch
    {
        "silent" => "Blender didn't answer. Check that it is still running and the Fuse Bridge add-on is on, then try again.",
        "moved" => "Another file or scene is open in Blender now, so Fuse changed nothing. Ask again on the one you have open.",
        "switched" => "Another scene was opened in Blender, so Fuse stopped. To undo the earlier steps, go back to the first scene.",
        "taken" => $"The file already has \"{name}\", so Fuse didn't add another. Ask again.",
        "linked" => $"\"{name}\" comes from another file and can't be changed here. Edit the original file.",
        "shared" => $"\"{name}\" belongs to several scenes. Make a separate copy for this scene before editing it.",
        "animated" => $"\"{name}\" is animated, so the change would be overwritten. Edit its keyframes or clear the animation first.",
        "flat" => $"\"{name}\" is flat in that direction, so it can't be resized that way.",
        "materials" => $"\"{name}\" has several materials, so Fuse can't tell which to change. Change it in Material Properties.",
        "shader" => $"\"{name}\" uses textures or its own nodes, so Fuse left it alone. Change it in the Shader Editor.",
        "mode" => "Blender isn't in Object Mode. Switch to it and try again.",
        "busy" => "Blender is busy or a tool is in use. Finish that and try again.",
        "undo_off" => "Global Undo is off, so Fuse changed nothing because it couldn't be undone. Turn it on in Preferences, under System.",
        _ => null,
    };
}

using System.Diagnostics;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json.Nodes;
using Fuse.Contracts;
using Fuse.Editing.Blender;
using static Fuse.Editing.Tests.ActionSetTests;

namespace Fuse.Editing.Tests;

/// <summary>Runs in a separate real Blender with factory settings and its own settings folder, opened behind other windows.</summary>
public sealed class BlenderLiveTests : IAsyncLifetime
{
    private readonly string _folder = Directory.CreateTempSubdirectory("fuse-blender-").FullName;
    private readonly BlenderEditor _editor;
    private Process? _blender;

    public BlenderLiveTests() => _editor = new BlenderEditor(() => UiLanguage.English, TimeSpan.FromMilliseconds(20), _folder);

    private static string Here([CallerFilePath] string file = "") => Path.GetDirectoryName(file)!;

    public async Task InitializeAsync()
    {
        var start = new ProcessStartInfo(@"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe") { UseShellExecute = false, CreateNoWindow = true };
        foreach (var a in (string[])["--factory-startup", "--no-window-focus", "--offline-mode", "--window-geometry", "40", "40", "800", "600", "--python", Path.Combine(Here(), "blender_user.py")])
            start.ArgumentList.Add(a);
        // Blender reads the user's own settings when this folder does not exist.
        start.Environment["BLENDER_USER_RESOURCES"] = Directory.CreateDirectory(Path.Combine(_folder, "settings")).FullName;
        start.Environment["FUSE_BRIDGE_FOLDER"] = _folder;
        start.Environment["FUSE_TEST_FOLDER"] = _folder;
        start.Environment["FUSE_TEST_ADDON"] = Path.GetFullPath(Path.Combine(Here(), @"..\..\plugins\blender"));
        _blender = Process.Start(start)!;
        for (var i = 0; !await _editor.IsAvailableAsync(); i++)
        {
            Assert.True(i < 300 && !_blender.HasExited, "Blender did not start the bridge.");
            await Task.Delay(200);
        }
    }

    public async Task DisposeAsync()
    {
        if (_blender is null) return;
        _blender.Kill();
        await _blender.WaitForExitAsync();
        _blender.Dispose();
        Directory.Delete(_folder, true);
    }

    /// <summary>Does something as the user would, inside the test's own Blender.</summary>
    private async Task<string> User(string code)
    {
        var result = Path.Combine(_folder, "user.out");
        File.WriteAllText(Path.Combine(_folder, "user.new"), code);
        File.Move(Path.Combine(_folder, "user.new"), Path.Combine(_folder, "user.py"));
        for (var i = 0; !File.Exists(result); i++)
        {
            Assert.True(i < 200, "Blender did not run the user's step.");
            await Task.Delay(50);
        }
        var text = File.ReadAllText(result);
        File.Delete(result);
        Assert.DoesNotContain("ERROR", text);
        return text;
    }

    private async Task<List<EditStep>> Apply(params EditStep[] steps)
    {
        var done = new List<EditStep>();
        await foreach (var step in _editor.ApplyAsync(new EditPlan("s", DesignApp.Blender, steps))) done.Add(step);
        return done;
    }

    private Task<string> CubeX() => User("result = round(bpy.data.objects['Cube'].location.x, 3)");

    private async Task Picture(string name)
    {
        if (Environment.GetEnvironmentVariable("FUSE_LIVE_PICTURES") is not { Length: > 0 } keep) return;
        await User($"""
            s = bpy.context.scene
            s.render.engine = 'BLENDER_WORKBENCH'
            s.display.shading.color_type = 'MATERIAL'
            s.render.resolution_x, s.render.resolution_y = 640, 360
            s.render.filepath = r'{Path.Combine(keep, $"blender-{name}.png")}'
            bpy.ops.render.render(write_still=True)
            """);
    }

    [LiveFact("blender")]
    public async Task Every_action_shows_up_and_one_undo_restores_the_scene()
    {
        await Picture("before");
        var before = await _editor.DescribeAsync();
        Assert.Contains("\"Cube\" mesh; at 0, 0, 0", before);
        EditStep[] steps =
        [
            Step("move", ("object", "Cube"), ("x", "-2"), ("z", "1")),
            Step("rotate", ("object", "Cube"), ("z", "30")),
            Step("resize", ("object", "Cube"), ("width", "3")),
            Step("set_material", ("object", "Cube"), ("color", "#E58E26"), ("metallic", "0.5"), ("roughness", "0.2")),
            Step("bevel", ("object", "Cube"), ("width", "0.2"), ("segments", "4")),
            Step("add_object", ("kind", "sphere"), ("x", "2"), ("y", "0"), ("z", "1"), ("size", "1.5"), ("name", "Ball")),
            Step("set_material", ("object", "Ball"), ("color", "#0A3D62")),
            Step("smooth", ("object", "Ball"), ("on", "false")),
            Step("subdivide", ("object", "Ball"), ("levels", "1")),
            Step("resize", ("object", "Ball"), ("factor", "1.2")),
            Step("add_object", ("kind", "cone"), ("x", "0"), ("y", "3"), ("z", "1"), ("name", "Gone")),
            Step("delete", ("object", "Gone")),
            Step("add_text", ("text", "Chào"), ("x", "-1"), ("y", "-2"), ("z", "0"), ("name", "Title")),
            Step("set_text", ("object", "Title"), ("text", "Xin chào")),
            Step("add_light", ("kind", "area"), ("x", "0"), ("y", "-4"), ("z", "5"), ("power", "400"), ("name", "Key")),
            Step("set_light", ("object", "Key"), ("color", "#FFD8A0")),
            Step("aim", ("object", "Key"), ("x", "0"), ("y", "0"), ("z", "0")),
            Step("move", ("object", "Camera"), ("x", "0"), ("y", "-12"), ("z", "5")),
            Step("aim", ("object", "Camera"), ("x", "0"), ("y", "0"), ("z", "1")),
            Step("set_lens", ("object", "Camera"), ("millimeters", "40")),
            Step("set_background", ("color", "#202840"), ("strength", "0.5")),
        ];
        Assert.Equal(steps, await Apply(steps));

        var after = await _editor.DescribeAsync();
        if (Environment.GetEnvironmentVariable("FUSE_LIVE_PICTURES") is { Length: > 0 } keep) File.WriteAllText(Path.Combine(keep, "blender-after.txt"), after);
        Assert.Contains("\"Cube\" mesh; at -2, 0, 1; turned 0, 0, 30; size 3, 2, 2", after);
        Assert.Contains("#E58E26 metallic 0.5 roughness 0.2", after);
        Assert.Contains("\"Ball\" mesh; at 2, 0, 1", after);
        Assert.Contains("\"Xin chào\"", after);
        Assert.Contains("lens 40 mm", after);
        Assert.DoesNotContain("Gone", after);
        // The camera looks along its own -Z. From (0, -12, 5) towards (0, 0, 1) that is 4 down over 12 forward.
        Assert.Equal("-0.3333", await User("v = bpy.data.objects['Camera'].matrix_world.to_3x3().col[2]; result = round(-v.z / -v.y, 4)"));
        await Picture("after");

        await _editor.UndoLastPlanAsync();
        Assert.Equal(before, await _editor.DescribeAsync());
        await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync());
    }

    [LiveFact("blender")]
    public async Task Undo_skips_selection_clicks_but_keeps_the_users_later_work()
    {
        await Apply(Step("move", ("object", "Cube"), ("x", "5")));
        await User("bpy.ops.object.select_all(action='DESELECT'); bpy.ops.ed.undo_push(message='Select')");
        await _editor.UndoLastPlanAsync();
        Assert.Equal("0.0", await CubeX());

        await Apply(Step("move", ("object", "Cube"), ("x", "5")));
        await User("bpy.data.objects['Light'].location.x = 9; bpy.ops.ed.undo_push(message='Move')");
        var e = await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync());
        Assert.Contains("Ctrl+Z", e.UserMessage);
        Assert.Equal("5.0 9.0", await User("result = f\"{bpy.data.objects['Cube'].location.x} {bpy.data.objects['Light'].location.x}\""));
    }

    [LiveFact("blender")]
    public async Task Undo_puts_back_a_later_change_it_cannot_see()
    {
        await Apply(Step("move", ("object", "Cube"), ("x", "5")));
        await User("bpy.context.scene['note'] = 'mine'; bpy.ops.ed.undo_push(message='Note')");
        await Assert.ThrowsAsync<EditException>(() => _editor.UndoLastPlanAsync());
        Assert.Equal("mine", await User("result = bpy.context.scene.get('note')"));
        Assert.Equal("5.0", await CubeX());
    }

    [LiveFact("blender")]
    public async Task Cancelling_keeps_finished_steps_undoable()
    {
        using var stop = new CancellationTokenSource();
        var plan = new EditPlan("s", DesignApp.Blender, [Step("move", ("object", "Cube"), ("x", "1")), Step("move", ("object", "Cube"), ("x", "2"))]);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var _ in _editor.ApplyAsync(plan, stop.Token)) stop.Cancel();
        });
        Assert.Equal("1.0", await CubeX());
        await _editor.UndoLastPlanAsync();
        Assert.Equal("0.0", await CubeX());
    }

    [LiveFact("blender")]
    public async Task Refuses_what_it_should_not_touch()
    {
        async Task Refused(string says, params EditStep[] steps) =>
            Assert.Contains(says, (await Assert.ThrowsAsync<EditException>(() => Apply(steps))).UserMessage);

        var move = Step("move", ("object", "Cube"), ("x", "5"));
        await Refused("isn't in what you have open", move, Step("delete", ("object", "Nope")));
        await User("o = bpy.data.objects['Light']; o.keyframe_insert('location')");
        await Refused("is animated", move, Step("move", ("object", "Light"), ("x", "1")));
        Assert.Equal("0.0", await CubeX());
        await User("bpy.ops.object.mode_set(mode='EDIT')");
        await Refused("Object Mode", move);
        await User("bpy.ops.object.mode_set(mode='OBJECT')");

        // Two copies sharing one mesh and material: only the named one changes.
        await User("c = bpy.data.objects['Cube'].copy(); c.name = 'Twin'; bpy.context.scene.collection.objects.link(c)");
        await Apply(Step("set_material", ("object", "Twin"), ("color", "#FF0000")));
        Assert.DoesNotContain("#FF0000", (await _editor.DescribeAsync()).Split('\n').Single(l => l.StartsWith("\"Cube\"")));
    }

    [LiveFact("blender")]
    public async Task Refuses_a_plan_made_for_another_file()
    {
        await _editor.DescribeAsync();
        await User("bpy.app.timers.register(lambda: bpy.ops.wm.read_homefile(use_factory_startup=True) and None, first_interval=0.1)");
        await Task.Delay(2000);
        var move = Step("move", ("object", "Cube"), ("x", "5"));
        Assert.Contains("Another file", (await Assert.ThrowsAsync<EditException>(() => Apply(move))).UserMessage);
        Assert.Equal("0.0", await CubeX());
        await _editor.DescribeAsync();
        await Apply(move);
        Assert.Equal("5.0", await CubeX());
    }

    [LiveFact("blender")]
    public async Task Answers_only_to_the_token_and_the_fixed_commands()
    {
        var link = BlenderLink.Running(_folder).Single();
        async Task<string> Raw(string line)
        {
            using var client = new TcpClient();
            await client.ConnectAsync("127.0.0.1", link.Port);
            await client.GetStream().WriteAsync(Encoding.UTF8.GetBytes(line + "\n"));
            return await new StreamReader(client.GetStream()).ReadToEndAsync();
        }
        Assert.Equal("", await Raw("""{"token":"wrong","command":"describe"}"""));
        Assert.Equal("", await Raw("""{"command":"describe"}"""));
        Assert.Equal("", await Raw("GET / HTTP/1.1"));
        Task<string> Trusted(string rest) => Raw("{\"token\":\"" + link.Token + "\"," + rest);
        Assert.Contains("unknown command", await Trusted(""" "command":"exec","code":"import os"} """));
        Assert.Contains("unknown action", await Trusted(""" "command":"start","steps":[{"action":"__import__","arguments":{}}]} """));
        Assert.Contains("\"ok\": true", await Trusted(""" "command":"start","steps":[{"action":"move","arguments":{"object":"Cube","x":1}}]} """));
        Assert.Contains("must be a number", await Trusted(""" "command":"step","step":{"action":"move","arguments":{"object":"Cube","x":"1; import os"}}} """));
        Assert.Contains("\"Cube\"", await _editor.DescribeAsync());
    }

    [LiveFact("blender")]
    public async Task Strangers_cannot_stop_or_hold_the_bridge()
    {
        var link = BlenderLink.Running(_folder).Single();
        async Task Send(string line)
        {
            using var client = new TcpClient();
            await client.ConnectAsync("127.0.0.1", link.Port);
            await client.GetStream().WriteAsync(Encoding.UTF8.GetBytes(line + "\n"));
            Assert.Equal("", await new StreamReader(client.GetStream()).ReadToEndAsync());
        }
        var nested = new string('[', 100_000);
        await Send(nested);
        await Send("{\"token\":\"" + link.Token + "\",\"command\":" + nested);
        await Send("{\"command\":\"describe\",\"token\":\"" + link.Token + "\"}"); // only the first place counts
        Assert.Contains("\"Cube\"", await _editor.DescribeAsync());

        using var slow = new TcpClient();
        await slow.ConnectAsync("127.0.0.1", link.Port);
        using var stop = new CancellationTokenSource();
        var dripping = Task.Run(async () =>
        {
            while (!stop.IsCancellationRequested)
            {
                try { await slow.GetStream().WriteAsync(" "u8.ToArray()); }
                catch (IOException) { return; } // sent away
                await Task.Delay(1000);
            }
        });
        await Task.Delay(300);
        var clock = Stopwatch.StartNew();
        Assert.Contains("\"Cube\"", await _editor.DescribeAsync());
        Assert.InRange(clock.Elapsed.TotalSeconds, 0, 7);
        stop.Cancel();
        await dripping;
    }

    [LiveFact("blender")]
    public async Task A_step_fuse_stopped_waiting_for_never_lands()
    {
        var link = BlenderLink.Running(_folder).Single();
        Assert.True((bool)(await link.SendAsync("start", (JsonObject)JsonNode.Parse("""{"steps":[{"action":"move","arguments":{"object":"Cube","x":5}}]}""")!, default, default))["ok"]!);
        // Keeps Blender's main thread busy, so the step has to wait its turn.
        await User("import time; bpy.app.timers.register(lambda: time.sleep(4), first_interval=0.3)");
        await Task.Delay(800);
        using var giveUp = new CancellationTokenSource(500);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            link.SendAsync("step", (JsonObject)JsonNode.Parse("""{"step":{"action":"move","arguments":{"object":"Cube","x":5}}}""")!, default, giveUp.Token));
        await Task.Delay(5000);
        Assert.Equal("0.0", await CubeX());
    }
}

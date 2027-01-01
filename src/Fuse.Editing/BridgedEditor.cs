using System.Runtime.CompilerServices;
using System.Text.Json.Nodes;
using Fuse.Contracts;

namespace Fuse.Editing;

/// <summary>One running app with Fuse's add-on or plugin inside.</summary>
internal interface IBridge
{
    /// <summary>Different for every run, so a plan never lands in another window.</summary>
    string Id { get; }
    /// <summary>Throws <see cref="IOException"/> when the other side does not answer.</summary>
    /// <param name="ct">Takes the request back if the other side has not started it.</param>
    /// <param name="giveUp">Stops waiting even if it has.</param>
    Task<JsonObject> SendAsync(string command, JsonObject? values, CancellationToken ct, CancellationToken giveUp);
}

/// <summary>Runs plans through an add-on inside the app. The add-on checks everything again and owns the undo.</summary>
public abstract class BridgedEditor : IAppEditor
{
    /// <summary>How long a started step may go on after the user pressed Esc.</summary>
    private static readonly TimeSpan StepGrace = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan CleanupLimit = TimeSpan.FromSeconds(2);
    private readonly SemaphoreSlim _one = new(1, 1);
    private readonly TimeSpan _pause;
    private readonly ActionSet _actions;
    private (string Bridge, string Document)? _described;
    private IBridge? _last;

    private protected BridgedEditor(DesignApp app, ActionSet actions, TimeSpan? stepPause)
    {
        (App, _actions) = (app, actions);
        _pause = stepPause ?? TimeSpan.FromMilliseconds(350);
    }

    public DesignApp App { get; }
    public string ActionGuide => _actions.Guide;

    /// <summary>True when exactly one window is connected.</summary>
    public abstract Task<bool> IsAvailableAsync(CancellationToken ct = default);
    /// <summary>How many windows have Fuse's add-on or plugin connected right now. Cheap; touches nothing in the app.</summary>
    public abstract int Connections { get; }
    /// <summary>At least one window is connected. Edits still need exactly one (<see cref="IsAvailableAsync"/>).</summary>
    public bool IsConnected => Connections > 0;
    /// <summary>The connected window. Throws <see cref="EditException"/> when there is none or more than one.</summary>
    private protected abstract IBridge TheOne();
    /// <summary>Sentences for refusals only this app has.</summary>
    private protected abstract string? Sentence(string code, string name);
    private protected virtual string DescriptionNote => "";
    private protected virtual JsonNode Value(string action, string name, object value) =>
        value switch { double d => JsonValue.Create(d), bool b => JsonValue.Create(b), _ => JsonValue.Create((string)value) };

    public async Task<string> DescribeAsync(CancellationToken ct = default) => (await DescribeTargetAsync(ct).ConfigureAwait(false)).Text;

    public Task<EditTarget> DescribeTargetAsync(CancellationToken ct = default) => Locked(async () =>
    {
        var bridge = TheOne();
        var reply = await SendAsync(bridge, "describe", null, ct).ConfigureAwait(false);
        var source = bridge.Id;
        var part = (string)reply["document"]!;
        _described = (source, part);
        return new EditTarget((string)reply["text"]! + DescriptionNote, App, source, part);
    }, ct);

    public async IAsyncEnumerable<EditStep> ApplyAsync(EditPlan plan, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var steps = _actions.Check(plan);
        var wire = steps.Select(Wire).ToList();
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var bridge = TheOne();
            if (_described is { } d && d.Bridge != bridge.Id) throw Explain("moved", "", $"{d.Bridge} was described, {bridge.Id} is connected.");
            // Pictures are only needed when their step runs.
            var outline = new JsonArray([.. wire.Select(s => { var copy = s.DeepClone(); (copy["arguments"] as JsonObject)!.Remove("picture"); return copy; })]);
            await SendAsync(bridge, "start", new() { ["steps"] = outline, ["document"] = _described?.Document }, ct).ConfigureAwait(false);
            _last = bridge;
            var isComplete = false;
            try
            {
                for (var i = 0; i < steps.Count; i++)
                {
                    if (i > 0) await Task.Delay(_pause, ct).ConfigureAwait(false);
                    ct.ThrowIfCancellationRequested();
                    var isDone = await StepAsync(bridge, wire[i], ct).ConfigureAwait(false);
                    // Also one that was given up on: the app may still do it, and then it has to be there to undo.
                    yield return steps[i].Source;
                    if (!isDone) ct.ThrowIfCancellationRequested();
                }
                isComplete = true;
            }
            finally
            {
                if (isComplete) await SendAsync(bridge, "finish", null, CancellationToken.None).ConfigureAwait(false);
                else await TryFinishAsync(bridge).ConfigureAwait(false);
            }
        }
        finally { _one.Release(); }
    }

    public Task UndoLastPlanAsync(CancellationToken ct = default) => Locked(async () =>
    {
        var bridge = _last ?? throw Explain("nothing", "", "No plan was applied.");
        await SendAsync(bridge, "undo", null, CancellationToken.None).ConfigureAwait(false);
        _last = null;
        return true;
    }, ct);

    /// <summary>A started step is left to finish, so a cancel never leaves half of one, but not waited for endlessly.</summary>
    /// <returns>False when it was given up on after it had started.</returns>
    private async Task<bool> StepAsync(IBridge bridge, JsonObject step, CancellationToken ct)
    {
        using var giveUp = new CancellationTokenSource();
        await using var esc = ct.Register(() => giveUp.CancelAfter(StepGrace));
        try
        {
            await SendAsync(bridge, "step", new() { ["step"] = step }, ct, giveUp.Token).ConfigureAwait(false);
            return true;
        }
        catch (OperationCanceledException) when (giveUp.IsCancellationRequested) { return false; }
    }

    /// <summary>After a stop or a failed step. That is what the user has to hear about, so trouble here stays quiet: undo ends an open plan too.</summary>
    private async Task TryFinishAsync(IBridge bridge)
    {
        using var limit = new CancellationTokenSource(CleanupLimit);
        try { await SendAsync(bridge, "finish", null, limit.Token).ConfigureAwait(false); }
        catch (Exception e) when (e is EditException or OperationCanceledException) { }
    }

    private async Task<T> Locked<T>(Func<Task<T>> work, CancellationToken ct)
    {
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try { return await work().ConfigureAwait(false); }
        finally { _one.Release(); }
    }

    private JsonObject Wire(CheckedStep step)
    {
        var arguments = new JsonObject();
        foreach (var (name, value) in step.Values) arguments[name] = Value(step.Action, name, value);
        return new JsonObject { ["action"] = step.Action, ["arguments"] = arguments };
    }

    private Task<JsonObject> SendAsync(IBridge bridge, string command, JsonObject? values, CancellationToken ct) => SendAsync(bridge, command, values, ct, ct);

    private async Task<JsonObject> SendAsync(IBridge bridge, string command, JsonObject? values, CancellationToken ct, CancellationToken giveUp)
    {
        JsonObject reply;
        try { reply = await bridge.SendAsync(command, values, ct, giveUp).ConfigureAwait(false); }
        catch (IOException e) { throw Explain("silent", "", e.Message, e); }
        return (bool?)reply["ok"] == true ? reply : throw Explain((string?)reply["code"] ?? "", (string?)reply["name"] ?? "", $"{command}: {(string?)reply["detail"]}");
    }

    private protected EditException Explain(string code, string name, string detail, Exception? inner = null)
    {
        var message = Sentence(code, name) ?? code switch
        {
            "missing" => $"\"{name}\" isn't in what you have open, so Fuse stopped. Ask again.",
            "kind" => $"\"{name}\" is not a kind of object that can be changed this way. Pick another one.",
            "nothing" => "There is nothing to undo.",
            "changed" => "Something changed after Fuse's edit, so Fuse left it alone to keep those changes. Use Ctrl+Z in the app.",
            _ => $"{App} couldn't do this step. Earlier steps can still be undone.",
        };
        return Say.Fail(message, detail, inner);
    }
}

using System.Text.Json.Nodes;
using Fuse.Contracts;
using Fuse.Editing.Figma;
using static Fuse.Editing.Tests.ActionSetTests;

namespace Fuse.Editing.Tests;

public class BridgedEditorTests
{
    /// <summary>A plugin that never ends its first step, or never even takes it.</summary>
    private sealed class Stuck(bool takes) : IBridge
    {
        public readonly TaskCompletionSource Asked = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public string Id => "w";
        public async Task<JsonObject> SendAsync(string command, JsonObject? values, CancellationToken ct, CancellationToken giveUp)
        {
            if (command == "step")
            {
                Asked.TrySetResult();
                await Task.Delay(Timeout.Infinite, takes ? giveUp : ct);
            }
            return new() { ["ok"] = true };
        }
    }

    private sealed class Editor(IBridge bridge) : BridgedEditor(DesignApp.FigmaWeb, FigmaActions.All, TimeSpan.Zero)
    {
        public override Task<bool> IsAvailableAsync(CancellationToken ct = default) => Task.FromResult(true);
        public override int Connections => 1;
        private protected override IBridge TheOne() => bridge;
        private protected override string? Sentence(string code, string name) => null;
    }

    [Theory, InlineData(true), InlineData(false)]
    public async Task A_step_that_may_still_be_done_counts_so_that_it_can_be_undone(bool takes)
    {
        var bridge = new Stuck(takes);
        using var esc = new CancellationTokenSource();
        var done = 0;
        var plan = new EditPlan("s", DesignApp.FigmaWeb, [Step("place", ("node", "#1"), ("x", "1")), Step("place", ("node", "#1"), ("x", "2"))]);
        var work = Task.Run(async () => { await foreach (var _ in new Editor(bridge).ApplyAsync(plan, esc.Token)) done++; });
        await bridge.Asked.Task;
        esc.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => work).WaitAsync(TimeSpan.FromSeconds(20));
        Assert.Equal(takes ? 1 : 0, done);
    }
}

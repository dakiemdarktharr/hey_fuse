using System.Diagnostics;
using Fuse.Contracts;

namespace Fuse.Pointing;

/// <summary>Reads the app under the point through UI Automation. Only names and places are read, never what is typed into a field.</summary>
public sealed class ScreenReader : IScreenReader
{
    /// <summary>Reads end sooner when everything is read. The first read of a heavy page can need more, so read once when the user starts holding the keys.</summary>
    public static readonly TimeSpan RecommendedBudget = TimeSpan.FromMilliseconds(800);

    /// <summary>Reads that came back incomplete, and why. For the log; raised on a background thread.</summary>
    public event Action<string>? Diagnostic;

    private readonly int _ignoreProcess;

    public ScreenReader() : this(Environment.ProcessId) { }
    internal ScreenReader(int ignoreProcess) => _ignoreProcess = ignoreProcess;

    public async Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> ReadAsync(PixelPoint at, TimeSpan budget, CancellationToken ct = default)
    {
        ArgumentOutOfRangeException.ThrowIfLessThanOrEqual(budget, TimeSpan.Zero);
        ct.ThrowIfCancellationRequested();
        var clock = Stopwatch.StartNew();
        var (stack, monitor) = await Task.Run(() => InPhysicalPixels(() => (WindowStack.Read(_ignoreProcess), Native.MonitorAt(at))), ct).ConfigureAwait(false);
        if (stack.At(at) is not { } window) return (new ForegroundApp(0, "", "", DesignApp.Unknown, null), []);
        return await ReadAsync(stack, window, monitor, at, budget - clock.Elapsed, ct).ConfigureAwait(false);
    }

    internal async Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements)> ReadAsync(
        WindowStack stack, TopWindow window, PixelRect monitor, PixelPoint at, TimeSpan budget, CancellationToken ct)
    {
        var main = stack.Windows.FirstOrDefault(w => w.Handle == window.Owner) ?? window;
        var process = Native.ProcessName(main.Process);
        var walk = new TreeWalk(stack, stack.Family(main, monitor), monitor, AppIdentity.IsBrowser(process) || main.Class.StartsWith("Chrome_WidgetWin", StringComparison.Ordinal));
        if (budget > TimeSpan.Zero)
        {
            using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
            // A thread of its own: an app that stopped responding can hold this call until UI Automation's own timeout.
            var work = Task.Factory.StartNew(() => InPhysicalPixels(() => { walk.Run(budget, stop.Token); return true; }),
                CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
            try
            {
                await work.WaitAsync(budget, ct).ConfigureAwait(false);
            }
            catch (TimeoutException)
            {
                Diagnostic?.Invoke($"Reading {process} stopped after {budget.TotalMilliseconds:0} ms with part of its controls.");
                _ = work.ContinueWith(t => _ = t.Exception, CancellationToken.None, TaskContinuationOptions.OnlyOnFaulted, TaskScheduler.Default);
            }
            finally
            {
                stop.Cancel();
            }
        }
        var result = walk.Snapshot();
        foreach (var problem in result.Problems) Diagnostic?.Invoke($"Reading {process}: {problem}");
        var app = AppIdentity.Identify(process, main.Title, result.Url);
        return (new ForegroundApp(main.Handle, process, main.Title, app, AppIdentity.ActiveTool(app, result.SwitchedOn)) { Page = result.Page }, Order(result.Controls, at));
    }

    /// <summary>What matters most comes first, because the model is given only the start of a long list: open menus and dialogs, then controls near the pointer, then text.</summary>
    internal static IReadOnlyList<UiElement> Order(IEnumerable<FoundControl> controls, PixelPoint at) =>
        [.. controls.OrderBy(c => ControlKinds.IsReadOnly(c.Kind)).ThenBy(c => c.Window).ThenBy(c => Geometry.Distance(c.Bounds, at))
            .Select((c, i) => new UiElement(i + 1, c.Kind, c.Name, c.Bounds))];

    private static T InPhysicalPixels<T>(Func<T> work)
    {
        var previous = Native.UsePhysicalPixels();
        try { return work(); }
        finally { Native.SetThreadDpiAwarenessContext(previous); }
    }
}

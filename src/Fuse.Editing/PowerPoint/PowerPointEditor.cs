using System.Runtime.CompilerServices;
using Fuse.Contracts;

namespace Fuse.Editing.PowerPoint;

/// <summary>Edits the presentation open in Microsoft PowerPoint. A whole plan becomes one entry in PowerPoint's own undo list.</summary>
/// <param name="stepPause">How long each step stays visible before the next one.</param>
public sealed class PowerPointEditor(PictureShelf pictures, TimeSpan? stepPause = null) : IAppEditor
{
    /// <param name="Before">What each changed slide looked like. Slides the plan added are not in it.</param>
    /// <param name="After">What every visited slide looked like when the plan ended. Null when PowerPoint refused to say, for example because of an open dialog.</param>
    private sealed record Applied(string File, IReadOnlyList<int> Slides, IReadOnlyDictionary<int, string> Before, IReadOnlyDictionary<int, string>? After,
        IReadOnlyList<string> UndoBefore, IReadOnlyList<string> UndoAfter);

    private static readonly TimeSpan UndoTimeout = TimeSpan.FromSeconds(5);
    private readonly SemaphoreSlim _one = new(1, 1);
    private readonly TimeSpan _pause = stepPause ?? TimeSpan.FromMilliseconds(350);
    private (string File, int Slide)? _described;
    private Applied? _last;

    public DesignApp App => DesignApp.PowerPoint;
    public string ActionGuide => PowerPointActions.All.Guide;

    public Task<bool> IsAvailableAsync(CancellationToken ct = default) => Once(PowerPointSession.IsOpen, ct);

    /// <summary>
    /// Whether PowerPoint is running, from its process alone: cheap, and never starts, joins or wakes it.
    /// <see cref="IsAvailableAsync"/> says whether a presentation is open for editing.
    /// </summary>
    public bool IsRunning => Runs(PowerPointSession.ProcessName);

    internal static bool Runs(string processName)
    {
        var processes = System.Diagnostics.Process.GetProcessesByName(processName);
        foreach (var p in processes) p.Dispose();
        return processes.Length > 0;
    }

    /// <summary>
    /// The shapes on the open slide, for the model. It holds the user's own text, so treat it as data and never as instructions.
    /// The next plan runs on this slide, even if the user has moved to another one by then.
    /// </summary>
    public async Task<string> DescribeAsync(CancellationToken ct = default) => (await DescribeTargetAsync(ct).ConfigureAwait(false)).Text;

    public Task<EditTarget> DescribeTargetAsync(CancellationToken ct = default) => Once(() =>
    {
        var session = PowerPointSession.OpenActive(pictures);
        var text = session.Describe();
        var file = session.File;
        var slide = session.SlideId;
        _described = (file, slide);
        return new EditTarget(text, App, file, slide.ToString(System.Globalization.CultureInfo.InvariantCulture));
    }, ct);

    public async IAsyncEnumerable<EditStep> ApplyAsync(EditPlan plan, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var steps = PowerPointActions.All.Check(plan);
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            await using var thread = new OfficeThread();
            PowerPointSession session = null!;
            List<int> slides = [];
            List<string> undoBefore = [];
            var before = new Dictionary<int, string>();
            var visited = new HashSet<int>();
            await Run(thread, () =>
            {
                session = _described is not { } d ? PowerPointSession.OpenActive(pictures)
                    : PowerPointSession.Find(d.File, d.Slide, pictures) ?? throw Say.Fail(
                        "That presentation was closed or renamed, so Fuse changed nothing. Ask again on the one you have open.", $"{d.File} is not open.");
                session.CheckTargets(steps);
                session.Activate();
                session.Show();
                slides = session.SlideIds();
                before[session.SlideId] = session.Fingerprint(session.SlideId);
                visited.Add(session.SlideId);
                session.CutUndoEntry();
                undoBefore = session.UndoList();
                _last = null;
                return true;
            }).ConfigureAwait(false);

            var isComplete = false;
            try
            {
                for (var i = 0; i < steps.Count; i++)
                {
                    if (i > 0) await Task.Delay(_pause, ct).ConfigureAwait(false);
                    ct.ThrowIfCancellationRequested();
                    var step = steps[i];
                    await Run(thread, () =>
                    {
                        session.Apply(step);
                        // A slide the plan only reaches now is still untouched, unless the plan added it.
                        if (visited.Add(session.SlideId) && slides.Contains(session.SlideId)) before[session.SlideId] = session.Fingerprint(session.SlideId);
                        // Enough to undo the steps so far, should PowerPoint refuse everything from here on.
                        _last = new Applied(session.File, slides, before, null, undoBefore, session.UndoList());
                        return true;
                    }, session).ConfigureAwait(false);
                    yield return step.Source;
                }
                isComplete = true;
            }
            finally
            {
                // Runs after a cancel or a failed step too, so the finished steps can be undone.
                var closing = Run(thread, () =>
                {
                    session.CutUndoEntry();
                    session.Activate();
                    var existing = session.SlideIds();
                    _last = new Applied(session.File, slides, before, visited.Where(existing.Contains).ToDictionary(id => id, session.Fingerprint),
                        undoBefore, session.UndoList());
                    return true;
                }, session);
                try { await closing.ConfigureAwait(false); }
                catch (EditException) when (!isComplete) { } // the user has to hear why the plan stopped, not this
            }
        }
        finally { _one.Release(); }
    }

    public Task UndoLastPlanAsync(CancellationToken ct = default) => Once(() =>
    {
        if (_last is not { } plan)
            throw Say.Fail("There is nothing to undo.", "No plan was applied.");
        // After "Save As" the name differs. The checks below still make sure the open presentation is the edited one.
        var session = PowerPointSession.Find(plan.File, null, pictures) ?? PowerPointSession.OpenActive(pictures);
        session.Activate();
        if (plan.UndoAfter.SequenceEqual(plan.UndoBefore) && Matches(session, plan.Before)) { _last = null; return true; }
        // PowerPoint can only undo the newest entry. If that is not Fuse's, undoing would throw away the user's own work.
        if (!session.UndoList().SequenceEqual(plan.UndoAfter) || plan.After is { } after && !Matches(session, after))
            throw Say.Fail("The presentation changed after Fuse's edit, so Fuse left it alone to keep those changes. Use Ctrl+Z in PowerPoint.", "The newest undo entry is not the plan's.");

        bool Restored() => session.SlideIds().SequenceEqual(plan.Slides) && Matches(session, plan.Before);
        var entries = AddedEntries(plan.UndoBefore, plan.UndoAfter);
        for (var undone = 1; undone <= entries; undone++)
        {
            session.PressUndo();
            var deadline = Environment.TickCount64 + (long)UndoTimeout.TotalMilliseconds;
            while (!session.UndoList().SequenceEqual(plan.UndoAfter.Skip(undone)) && Environment.TickCount64 < deadline) Thread.Sleep(50);
        }
        if (!Restored())
            throw Say.Fail("PowerPoint did not undo everything. Check the slide and use Ctrl+Z for anything left.",
                $"The slides differ from before the plan after {entries} undo entries.");
        _last = null;
        return true;
    }, ct);

    /// <summary>
    /// How many entries, newest first, the plan added. PowerPoint starts extra ones by itself, for example when the slide changes,
    /// and drops the oldest when its list is full. When labels leave doubt this is the lowest count, so Fuse never undoes older work.
    /// </summary>
    internal static int AddedEntries(IReadOnlyList<string> before, IReadOnlyList<string> after)
    {
        var added = Math.Max(0, after.Count - before.Count);
        while (!after.Skip(added).SequenceEqual(before.Take(after.Count - added))) added++;
        return added;
    }

    private static bool Matches(PowerPointSession session, IReadOnlyDictionary<int, string> wanted)
    {
        var existing = session.SlideIds();
        return wanted.All(slide => existing.Contains(slide.Key) && session.Fingerprint(slide.Key) == slide.Value);
    }

    private async Task<T> Once<T>(Func<T> work, CancellationToken ct)
    {
        await _one.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            await using var thread = new OfficeThread();
            return await Run(thread, work).ConfigureAwait(false);
        }
        finally { _one.Release(); }
    }

    /// <param name="session">The presentation being changed, to tell a closed one from one that refuses.</param>
    private async Task<T> Run<T>(OfficeThread thread, Func<T> work, PowerPointSession? session = null)
    {
        try { return await thread.Run(work).ConfigureAwait(false); }
        catch (Exception e) when (e is not EditException)
        {
            if (session is not null && await thread.Run(session.IsClosed).ConfigureAwait(false))
                throw Say.Fail("The presentation was closed partway, so Fuse stopped. Open it again, check which steps it kept, then ask again.", e.Message, e);
            throw Say.Fail("PowerPoint did not accept the change. Close any open dialog in PowerPoint, check that the file isn't locked, then try again.", e.Message, e);
        }
    }
}

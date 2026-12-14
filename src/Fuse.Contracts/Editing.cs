namespace Fuse.Contracts;

/// <summary>One visible change. Action names and arguments are defined by the editor that will run it.</summary>
public sealed record EditStep(string Description, string Action, IReadOnlyDictionary<string, string> Arguments);
public sealed record EditPlan(string Summary, DesignApp App, IReadOnlyList<EditStep> Steps);

public interface IAppEditor
{
    DesignApp App { get; }
    /// <summary>Action names and arguments this editor runs, written for the model.</summary>
    string ActionGuide { get; }
    Task<bool> IsAvailableAsync(CancellationToken ct = default);
    /// <summary>
    /// Applies steps one at a time, yielding each after it is visible. The caller must already have the user's approval for the whole plan.
    /// Cancelling stops after the current step and leaves finished steps undoable.
    /// </summary>
    IAsyncEnumerable<EditStep> ApplyAsync(EditPlan plan, CancellationToken ct = default);
    /// <summary>Reverts everything the last <see cref="ApplyAsync"/> did.</summary>
    Task UndoLastPlanAsync(CancellationToken ct = default);
}

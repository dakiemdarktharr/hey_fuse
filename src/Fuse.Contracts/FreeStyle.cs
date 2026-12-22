namespace Fuse.Contracts;

/// <summary>Fuse marks every key and mouse event it makes itself, so its hooks can tell them from the user's.</summary>
public static class OwnInput
{
    public const nint Marker = 0x46555345;
}

public enum UserInputKind { Key, Escape, Button, Wheel, Move }

public readonly record struct UserInput(UserInputKind Kind, PixelPoint At);

/// <summary>What the user themselves does with the keyboard and mouse, never what Fuse does. Which key it was is not told, except Esc.</summary>
public interface IUserInputWatch
{
    /// <summary>Raised in order on a background thread, and only while someone listens.</summary>
    event Action<UserInput>? UserActed;
}

/// <summary>One look at the screen while FreeStyle works.</summary>
/// <param name="Goal">What to reach, in the user's or Fuse's own words.</param>
/// <param name="Screen">The screen now. Places in the answer are pixels of this image.</param>
/// <param name="Results">What became of each line of the previous turn, oldest first.</param>
/// <param name="Target">The picture the work should end up looking like, if there is one. Sent once, with the first turn.</param>
/// <param name="HasPaste">Whether the "paste" line is offered: Fuse holds a finished design to put on the canvas.</param>
/// <param name="Turn">From 1. Turn 1 starts a new conversation.</param>
public sealed record FreeStyleTurn(
    string Goal, Screenshot Screen, ForegroundApp App, IReadOnlyList<UiElement> Elements, IReadOnlyList<string> Results,
    byte[]? Target, bool HasPaste, int Turn);

/// <summary>Decides what to do next on the screen. Lines arrive one at a time, so the first is done while the rest is still being written.</summary>
public interface IFreeStyleBrain
{
    /// <exception cref="FreeStyleException">Claude could not answer.</exception>
    IAsyncEnumerable<string> PlanAsync(FreeStyleTurn turn, CancellationToken ct = default);
}

/// <summary>FreeStyle could not go on, with a message written for the user.</summary>
public sealed class FreeStyleException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

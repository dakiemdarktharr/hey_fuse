namespace Fuse.Contracts;

/// <summary>A completed loop drawn while the activation keys were held. Open loops are cancelled and never reach this type.</summary>
public sealed record LassoGesture(IReadOnlyList<PixelPoint> Points, PixelRect Bounds, PixelRect Monitor)
{
    /// <summary>From this share of the monitor, a loop opens the recreate-and-annotate board instead of suggestions.</summary>
    public const double LargeFraction = 0.60;
    public double ScreenFraction => Monitor.Area == 0 ? 0 : (double)Bounds.Area / Monitor.Area;
    public bool IsLarge => ScreenFraction >= LargeFraction;
}

/// <summary>How a hold ended. MissedLoop: a stroke was drawn and let go without closing; Cancelled: Esc, another key, or lost input.</summary>
public enum ActivationEnd { ReleasedWithoutDrawing, LassoCompleted, Cancelled, MissedLoop }

/// <summary>Global hold-to-activate input: Ctrl, then Win, then Alt held in that order, or the Menu key held.</summary>
public interface IActivationSource : IDisposable
{
    event Action<PixelPoint>? Started;
    /// <summary>Raised while drawing, for the glowing trail.</summary>
    event Action<PixelPoint>? Drawing;
    event Action<LassoGesture>? LassoCompleted;
    event Action<ActivationEnd>? Ended;
    void Start();
    /// <summary>
    /// Lets the user draw one loop with the left button alone, as if the keys were held. Raises the same events and ends after
    /// that stroke, or on Esc. Does nothing during a hold.
    /// </summary>
    void StartDrawing();
}

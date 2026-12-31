using System.Windows;
using System.Windows.Input;
using Fuse.Contracts;

namespace Fuse.Overlay.Windows;

/// <summary>Later layers stay in front.</summary>
internal enum SurfaceLayer { Canvas, Board, Glow, Tia, Panel }

/// <summary>The screen as the overlay sees it. Tests draw on an off-screen one, so nothing appears on the user's desktop.</summary>
internal interface IStage
{
    IReadOnlyList<MonitorArea> Monitors { get; }
    /// <summary>Null when Windows will not say, as on the lock screen or while a UAC prompt is up.</summary>
    PixelPoint? Cursor { get; }
    /// <summary>False when the user turned animations off in Windows.</summary>
    bool MotionEnabled { get; }
    ISurface Create(FrameworkElement content, SurfaceLayer layer);
    /// <summary>Borrows these keys from whichever app is in front until disposed. A key another program already owns is left out.</summary>
    /// <param name="alsoHeld">Modifier keys the user may be holding meanwhile, as while they call Fuse: each key is borrowed with them too.</param>
    /// <param name="taken">Told of each key, with the modifiers it was asked with, that another program already owns.</param>
    IDisposable WatchKeys(IReadOnlyList<Key> keys, Action<Key> pressed, ModifierKeys alsoHeld = ModifierKeys.None, Action<Key, ModifierKeys>? taken = null);
    /// <summary>Calls back when the user clicks anything that is not Fuse, until disposed.</summary>
    IDisposable WatchClicksElsewhere(Action clicked);
    /// <summary>The window the user is working in belongs to File Explorer or the desktop, where a drag into Fuse may start.</summary>
    bool IsExplorerInFront { get; }
    /// <summary>The middle of the window the user is working in, in screen pixels: not Fuse's own, the desktop or the taskbar. Null when there is none.</summary>
    PixelPoint? WorkingWindow { get; }
    /// <summary>The window in front fills this whole monitor without a title bar, as a game, a video or a slideshow does. A maximized window does not.</summary>
    bool IsFullscreenInFront(MonitorArea monitor);
    /// <summary>Monitors were added, removed, moved or rescaled.</summary>
    event Action? DisplayChanged;
    /// <summary>The time, its zone or format, or whether Windows animates may have changed.</summary>
    event Action? SettingsChanged;
    /// <summary>A line for the log. Said once per trouble, not each time it is met.</summary>
    event Action<string>? Noted;
}

/// <summary>One see-through window. Bounds are physical pixels.</summary>
internal interface ISurface : IDisposable
{
    bool IsVisible { get; }
    PixelRect Bounds { get; }
    /// <summary>Shows or moves without taking focus.</summary>
    void Show(PixelRect bounds);
    /// <summary>Also releases focus.</summary>
    void Hide();
    /// <summary>Gives the keyboard back to the window that had it, if this surface holds it.</summary>
    void ReleaseFocus();
    /// <summary>Takes keyboard focus. False when Windows refused; the user can still click in.</summary>
    bool Activate();
    bool IsActive { get; }
    /// <summary>Clicks reach the content while the user's own app stays in front.</summary>
    bool KeepsAppInFront { get; set; }
    event Action? Deactivated;
    /// <summary>The user closed it from outside its content, as with Alt+F4. It is hidden already.</summary>
    event Action? PutAway;
}

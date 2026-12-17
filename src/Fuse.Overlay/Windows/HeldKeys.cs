using System.Windows.Input;

namespace Fuse.Overlay.Windows;

/// <summary>
/// Shift, Ctrl and Alt as they are held now. Every key handler asks here instead of <see cref="Keyboard.Modifiers"/>,
/// so tests can pin them and never depend on what the person at the machine happens to be holding.
/// </summary>
internal static class HeldKeys
{
    public static Func<ModifierKeys> Read { get; set; } = () => Keyboard.Modifiers;
    public static ModifierKeys Now => Read();
    public static bool Shift => Now.HasFlag(ModifierKeys.Shift);
    public static bool Alt => Now.HasFlag(ModifierKeys.Alt);
}

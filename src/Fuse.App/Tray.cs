using System.Drawing;
using System.Windows.Forms;

namespace Fuse.App;

/// <summary>The icon by the clock: settings, connecting Figma and Blender, and quit.</summary>
internal sealed class Tray : IDisposable
{
    private readonly NotifyIcon _icon;

    /// <param name="text">Picks the Vietnamese or the English text.</param>
    public Tray(Func<string, string, string> text, Action openSettings, Action connectFigma, Func<string> figmaCode, Action connectBlender, Action quit)
    {
        var menu = new ContextMenuStrip();
        menu.Items.Add("…"); // an empty menu never opens
        // Filled each time it opens, so it follows the language setting.
        menu.Opening += (_, _) =>
        {
            menu.Items.Clear();
            menu.Items.Add(text("Cài đặt", "Settings"), null, (_, _) => openSettings());
            menu.Items.Add(text("Nối với Figma", "Connect Figma"), null, (_, _) => connectFigma());
            if (figmaCode() is { Length: > 0 } code)
                menu.Items.Add(text("Sao chép mã nối Figma", "Copy the Figma code"), null, (_, _) => Clipboard.SetText(code));
            menu.Items.Add(text("Nối với Blender", "Connect Blender"), null, (_, _) => connectBlender());
            menu.Items.Add(text("Thoát Fuse", "Quit Fuse"), null, (_, _) => quit());
        };
        _icon = new NotifyIcon { Icon = Icon.ExtractAssociatedIcon(Environment.ProcessPath!)!, Text = "Fuse", ContextMenuStrip = menu, Visible = true };
        _icon.DoubleClick += (_, _) => openSettings();
    }

    /// <summary>Shown when the mouse points at the icon.</summary>
    public void Describe(string text) => _icon.Text = text;

    public void Dispose()
    {
        _icon.Visible = false; // otherwise it stays by the clock until the mouse passes over it
        _icon.Dispose();
    }
}

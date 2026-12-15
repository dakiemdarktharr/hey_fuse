using System.Windows;
using System.Windows.Automation;

namespace Fuse.Overlay.Panels;

/// <summary>Stable English names for UI Automation, the same in every language, so scripts and tests never depend on translated text.</summary>
internal static class Ids
{
    public static T Id<T>(this T element, string id) where T : UIElement
    {
        AutomationProperties.SetAutomationId(element, id);
        return element;
    }
}

using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using Fuse.Contracts;

namespace Fuse.FreeStyle;

/// <summary>What FreeStyle checks right before it acts. Apart from the pictures Claude sees, because the screen may have changed since.</summary>
internal interface IEyes
{
    /// <summary>The program that owns the window at a point; 0 when there is none.</summary>
    int ProcessAt(PixelPoint at);
    /// <summary>The program whose window has the keyboard.</summary>
    int ProcessInFront();
    int ProcessOf(nint window);
    /// <summary>The title of the window that has the keyboard: a browser's says which page it shows.</summary>
    string TitleInFront();
    /// <summary>The control under the point; null when Windows does not say in time.</summary>
    Task<Control?> ControlAtAsync(PixelPoint at, CancellationToken ct);
    /// <summary>The control that has the keyboard; null when Windows does not say in time.</summary>
    Task<Control?> FocusAsync(CancellationToken ct);
}

internal sealed class WindowsEyes : IEyes
{
    /// <summary>An app that stopped answering must not hold Fuse up.</summary>
    private static readonly TimeSpan Patience = TimeSpan.FromMilliseconds(1200);

    public int ProcessAt(PixelPoint at) => ProcessOf(WindowFromPoint(new() { X = at.X, Y = at.Y }));
    public int ProcessInFront() => ProcessOf(GetForegroundWindow());

    public int ProcessOf(nint window)
    {
        if (window == 0) return 0;
        GetWindowThreadProcessId(window, out var process);
        return process;
    }

    public string TitleInFront()
    {
        var text = new System.Text.StringBuilder(512);
        return GetWindowTextW(GetForegroundWindow(), text, text.Capacity) > 0 ? text.ToString() : "";
    }

    public Task<Control?> ControlAtAsync(PixelPoint at, CancellationToken ct) => AskAsync(() => Describe(AutomationElement.FromPoint(new System.Windows.Point(at.X, at.Y)), clickable: true), ct);

    public Task<Control?> FocusAsync(CancellationToken ct) => AskAsync(() => Describe(AutomationElement.FocusedElement, clickable: false), ct);

    /// <param name="clickable">Take the nearest thing around it that can be pressed: the words on a button are often a text of their own inside it.</param>
    private static Control? Describe(AutomationElement? element, bool clickable)
    {
        if (element is null) return null;
        var (kind, name, isPassword) = (Kind(element), element.Current.Name ?? "", element.Current.IsPassword);
        var pressed = !clickable || CanPress(element);
        var inPage = false;
        // Deep enough for any page; a loop in a broken app ends too.
        var up = element;
        for (var i = 0; i < 60 && up is not null && !(pressed && inPage); i++, up = TreeWalker.ControlViewWalker.GetParent(up))
        {
            var here = Kind(up);
            inPage |= here == "Document";
            if (pressed || inPage || !CanPress(up)) continue;
            pressed = true;
            var own = up.Current.Name ?? "";
            // Something clickable without a kind of its own still counts as a button, by the words on it.
            (kind, name) = (here is "Group" or "Text" or "Image" or "Custom" or "Pane" ? "Button" : here, own.Length > 0 ? own : name);
        }
        return new(kind, name, isPassword, inPage);
    }

    private static string Kind(AutomationElement e) => e.Current.ControlType.ProgrammaticName.Replace("ControlType.", "");

    private static bool CanPress(AutomationElement e) =>
        Kind(e) is "Button" or "Hyperlink" or "MenuItem" or "SplitButton" or "ListItem" or "TabItem" or "CheckBox" or "RadioButton" || e.TryGetCurrentPattern(InvokePattern.Pattern, out _);

    private static async Task<Control?> AskAsync(Func<Control?> ask, CancellationToken ct)
    {
        var work = Task.Factory.StartNew(ask, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        try
        {
            return await work.WaitAsync(Patience, ct);
        }
        catch (Exception e) when (e is TimeoutException or ElementNotAvailableException or COMException or InvalidOperationException or ArgumentException)
        {
            _ = work.ContinueWith(t => _ = t.Exception, CancellationToken.None, TaskContinuationOptions.OnlyOnFaulted, TaskScheduler.Default);
            return null;
        }
    }

    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [DllImport("user32")] private static extern nint WindowFromPoint(Point p);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowTextW(nint hwnd, System.Text.StringBuilder text, int max);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
}

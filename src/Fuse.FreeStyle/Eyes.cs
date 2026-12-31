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
    /// <summary>The program a window belongs to. For a Store app that is the app, not the frame Windows draws around it; 0 when it cannot be told.</summary>
    int ProcessOf(nint window);
    /// <summary>Null when Windows does not tell.</summary>
    string? ProcessName(int process);
    /// <summary>The window that has the keyboard; 0 when none has.</summary>
    nint WindowInFront();
    ClipboardState Clipboard();
    /// <summary>The text on the clipboard, empty when there is none; null when it cannot be read.</summary>
    Task<string?> CopiedTextAsync();
    /// <summary>The title of the window that has the keyboard: a browser's says which page it shows.</summary>
    string TitleInFront();
    /// <summary>The control under the point; null when Windows does not say in time.</summary>
    Task<Control?> ControlAtAsync(PixelPoint at, CancellationToken ct);
    /// <summary>The control that has the keyboard; null when Windows does not say in time.</summary>
    Task<Control?> FocusAsync(CancellationToken ct);
    /// <summary>The site of the page the window shows at the point, found from the window; null when it does not say.</summary>
    /// <param name="hasAddressBar">It is a known browser, whose address bar may tell when the page does not.</param>
    Task<string?> SiteInAsync(nint window, PixelPoint at, bool hasAddressBar, CancellationToken ct);
    /// <summary>Gives the window the keyboard again. False when Windows does not allow it.</summary>
    Task<bool> BringForwardAsync(nint window, CancellationToken ct);
}

/// <summary>The clipboard without what is on it.</summary>
/// <param name="Number">Goes up with every change; 0 when Windows does not tell.</param>
/// <param name="Owner">The program that changed it last; 0 when that did not say who it is.</param>
internal readonly record struct ClipboardState(uint Number, int Owner);

/// <param name="CanInvoke">Whether it says that pressing it does something.</param>
/// <param name="Address">A page's own address, when it tells.</param>
internal readonly record struct Node(string Kind, string Name, bool IsPassword = false, bool CanInvoke = false, string? Address = null);

/// <summary>Reads a chain of elements as the one control the rules are about.</summary>
internal static class Controls
{
    /// <summary>The kind of something that can be pressed, has no words, and is not a button by itself.</summary>
    public const string Surface = "Surface";

    /// <param name="upwards">The element itself, then what it is in.</param>
    /// <param name="isPointed">Take the nearest thing around it that can be pressed: the words on a button are often a text of their own
    /// inside it. The keyboard, though, is in one element only.</param>
    public static Control? Describe(IEnumerable<Node> upwards, bool isPointed)
    {
        Control? found = null;
        bool isPressed = false, isUnderLayer = false;
        string? site = null;
        foreach (var node in upwards)
        {
            // The outermost page is the tab's; the ones inside it are frames.
            if (node.Kind == "Document") site = Site(node.Address);
            if (found is not null && (isPressed || !isPointed)) continue;
            var words = node.Name.Length > 0 ? node.Name : found?.Name ?? "";
            var pressable = PressedAs(node, words);
            if (found is null || pressable is not null) found = new(pressable ?? node.Kind, words, node.IsPassword || found?.IsPassword == true);
            isUnderLayer |= pressable == Surface;
            // A nameless layer may lie over the button it belongs to, so the way up goes on.
            isPressed = pressable is not null and not Surface;
            // What lies around a whole page is not a button the page is on.
            if (node.Kind == "Document") isPressed = true;
        }
        return found is { } control ? control with { Site = site, IsUnderLayer = isUnderLayer && control.Kind != Surface } : null;
    }

    /// <summary>What it counts as when pressing it does something, or null.</summary>
    private static string? PressedAs(Node node, string words) => node.Kind switch
    {
        "Button" or "Hyperlink" or "MenuItem" or "SplitButton" or "ListItem" or "TabItem" or "CheckBox" or "RadioButton" => node.Kind,
        "Document" or "Edit" => null,
        _ when !node.CanInvoke => null,
        // Pages make buttons out of anything. An editor's canvas is such a thing too, and it has no words on it.
        "Group" or "Text" or "Custom" or "Pane" => words.Length > 0 ? "Button" : Surface,
        "Image" => "Button",
        _ => node.Kind,
    };

    /// <summary>Null for the browser's own pages and tools, and when the page does not say where it is.</summary>
    public static string? Site(string? address) =>
        Uri.TryCreate(address, UriKind.Absolute, out var uri) && uri.Scheme is ("https" or "http") ? uri.GetLeftPart(UriPartial.Authority) : null;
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
        const uint root = 2;
        var top = GetAncestor(window, root);
        var process = ProcessId(window);
        // One program of Windows draws the frames of all Store apps, Settings among them, so the frame alone says nothing. The app's own
        // window inside it, if that is what was asked about, does.
        if (process == 0 || process != ProcessId(top) || ClassName(top) != "ApplicationFrameWindow") return process;
        var app = FindWindowExW(top, 0, "Windows.UI.Core.CoreWindow", null);
        return app == 0 ? 0 : ProcessId(app);
    }

    private static string ClassName(nint window)
    {
        var name = new System.Text.StringBuilder(256);
        return GetClassNameW(window, name, name.Capacity) > 0 ? name.ToString() : "";
    }

    public string? ProcessName(int process)
    {
        if (process == 0) return null;
        try
        {
            using var running = System.Diagnostics.Process.GetProcessById(process);
            return running.ProcessName;
        }
        catch (Exception e) when (e is ArgumentException or InvalidOperationException) { return null; } // it closed
    }

    public nint WindowInFront() => GetForegroundWindow();

    public ClipboardState Clipboard() => new(GetClipboardSequenceNumber(), ProcessOf(GetClipboardOwner()));

    public async Task<string?> CopiedTextAsync()
    {
        try
        {
            return (await WindowsHand.OnClipboard(new WindowsCopies().Read))?.Text ?? "";
        }
        catch (FreeStyleException)
        {
            return null;
        }
    }

    public string TitleInFront()
    {
        var text = new System.Text.StringBuilder(512);
        return GetWindowTextW(GetForegroundWindow(), text, text.Capacity) > 0 ? text.ToString() : "";
    }

    public Task<Control?> ControlAtAsync(PixelPoint at, CancellationToken ct) => AskAsync(() => Controls.Describe(Upwards(WhileSeenThrough(at, () => AutomationElement.FromPoint(new System.Windows.Point(at.X, at.Y)))), isPointed: true), ct);

    public Task<Control?> FocusAsync(CancellationToken ct) => AskAsync(() => Controls.Describe(Upwards(AutomationElement.FocusedElement), isPointed: false), ct);

    public Task<string?> SiteInAsync(nint window, PixelPoint at, bool hasAddressBar, CancellationToken ct) => AskAsync(() => SiteIn(window, at, hasAddressBar), ct, 3);

    private static string? SiteIn(nint window, PixelPoint at, bool hasAddressBar)
    {
        var walker = TreeWalker.ControlViewWalker;
        var next = new Queue<AutomationElement>([AutomationElement.FromHandle(window)]);
        string? bar = null;
        // A browser's own parts are few. The page itself is not gone into: what is in it may claim anything.
        for (var i = 0; i < 600 && next.TryDequeue(out var element); i++)
        {
            var type = element.Current.ControlType;
            if (type == ControlType.Document || type == ControlType.Edit)
            {
                var text = element.TryGetCurrentPattern(ValuePattern.Pattern, out var value) ? ((ValuePattern)value).Current.Value : null;
                if (type == ControlType.Document)
                {
                    if (element.Current.BoundingRectangle.Contains(at.X, at.Y) && Controls.Site(text) is { } site) return site;
                }
                // With the keyboard in it, it may hold what the user is typing instead of where the page is.
                else if (hasAddressBar && bar is null && !element.Current.HasKeyboardFocus) bar = AddressBar(text);
                continue;
            }
            for (var child = walker.GetFirstChild(element); child is not null; child = walker.GetNextSibling(child)) next.Enqueue(child);
        }
        return bar;
    }

    /// <summary>The site an address bar shows, which leaves out "https://".</summary>
    internal static string? AddressBar(string? text) => text is null || text.Any(char.IsWhiteSpace) || !text.Split('/', '?')[0].Contains('.') && !text.Contains("://") ? null
        : Controls.Site(text.Contains("://") ? text : "https://" + text);

    public async Task<bool> BringForwardAsync(nint window, CancellationToken ct) => await AskAsync(() => BringForward(window) ? "yes" : null, ct) is not null;

    private static bool BringForward(nint window)
    {
        if (!IsWindow(window)) return false;
        const int restore = 9;
        if (IsIconic(window)) ShowWindow(window, restore);
        SetForegroundWindow(window);
        if (GetForegroundWindow() == window) return true;
        // Windows only lets the app in front hand over the keyboard, so join its input queue for a moment.
        IsGUIThread(true);
        uint front = GetWindowThreadProcessId(GetForegroundWindow(), out _), own = GetCurrentThreadId();
        if (front == 0 || !AttachThreadInput(own, front, true)) return false;
        try
        {
            SetForegroundWindow(window);
        }
        finally
        {
            AttachThreadInput(own, front, false);
        }
        return GetForegroundWindow() == window;
    }

    /// <summary>
    /// What a click would reach. Windows' accessibility takes the clear part of one of Fuse's own windows for the thing at the point,
    /// although a click goes through it, unless that window says that it lets the mouse through. So it says so while Windows looks.
    /// Null when that took so long that the windows had stopped saying it: what was found may be one of them.
    /// </summary>
    internal static T? WhileSeenThrough<T>(PixelPoint at, Func<T> look) where T : class
    {
        var over = OwnClearWindowsOver(at);
        using var looked = new ManualResetEventSlim();
        foreach (var window in over) LetThrough(window, true);
        // An app that does not answer must not leave Fuse's buttons dead.
        var restored = Task.Run(() =>
        {
            var isInTime = looked.Wait(300);
            foreach (var window in over) LetThrough(window, false);
            return isInTime || over.Count == 0;
        });
        T found;
        try
        {
            found = look();
        }
        finally
        {
            looked.Set();
            restored.Wait();
        }
        return restored.Result ? found : null;
    }

    private static List<nint> OwnClearWindowsOver(PixelPoint at)
    {
        const uint root = 2;
        var hit = GetAncestor(WindowFromPoint(new() { X = at.X, Y = at.Y }), root);
        var found = new List<nint>();
        // Front to back: what lies behind the window that gets the click is not in the way.
        EnumWindows((window, _) =>
        {
            if (window == hit) return false;
            if (ProcessId(window) == Environment.ProcessId && IsWindowVisible(window) && (GetWindowLongPtrW(window, ExStyle) & ExTransparent) == 0
                && GetWindowRect(window, out var r) && at.X >= r.Left && at.X < r.Right && at.Y >= r.Top && at.Y < r.Bottom) found.Add(window);
            return true;
        }, 0);
        return found;
    }

    private static void LetThrough(nint window, bool on)
    {
        var style = GetWindowLongPtrW(window, ExStyle);
        SetWindowLongPtrW(window, ExStyle, on ? style | ExTransparent : style & ~ExTransparent);
    }

    private static int ProcessId(nint window)
    {
        GetWindowThreadProcessId(window, out var process);
        return process;
    }

    /// <summary>The element, then what it is in, up to the window. Deep enough for any page; a loop in a broken app ends too.</summary>
    private static IEnumerable<Node> Upwards(AutomationElement? element)
    {
        for (var i = 0; i < 100 && element is not null; i++, element = TreeWalker.ControlViewWalker.GetParent(element))
        {
            var kind = element.Current.ControlType.ProgrammaticName.Replace("ControlType.", "");
            var address = kind == "Document" && element.TryGetCurrentPattern(ValuePattern.Pattern, out var value) ? ((ValuePattern)value).Current.Value : null;
            yield return new(kind, element.Current.Name ?? "", element.Current.IsPassword, element.TryGetCurrentPattern(InvokePattern.Pattern, out _), address);
        }
    }

    private static async Task<T?> AskAsync<T>(Func<T?> ask, CancellationToken ct, int patience = 1)
    {
        var work = Task.Factory.StartNew(ask, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        try
        {
            return await work.WaitAsync(Patience * patience, ct);
        }
        catch (Exception e) when (e is TimeoutException or ElementNotAvailableException or COMException or InvalidOperationException or ArgumentException)
        {
            _ = work.ContinueWith(t => _ = t.Exception, CancellationToken.None, TaskContinuationOptions.OnlyOnFaulted, TaskScheduler.Default);
            return default;
        }
    }

    private const int ExStyle = -20;
    private const nint ExTransparent = 0x20;
    private delegate bool Each(nint window, nint state);
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32")] private static extern bool EnumWindows(Each each, nint state);
    [DllImport("user32")] private static extern nint GetAncestor(nint hwnd, uint which);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] private static extern bool GetWindowRect(nint hwnd, out Rect rect);
    [DllImport("user32")] private static extern nint GetWindowLongPtrW(nint hwnd, int index);
    [DllImport("user32")] private static extern nint SetWindowLongPtrW(nint hwnd, int index, nint value);
    [DllImport("user32")] private static extern nint WindowFromPoint(Point p);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32")] private static extern uint GetClipboardSequenceNumber();
    [DllImport("user32")] private static extern nint GetClipboardOwner();
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassNameW(nint hwnd, System.Text.StringBuilder name, int max);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint FindWindowExW(nint parent, nint after, string type, string? title);
    [DllImport("user32")] private static extern bool SetForegroundWindow(nint hwnd);
    [DllImport("user32")] private static extern bool ShowWindow(nint hwnd, int how);
    [DllImport("user32")] private static extern bool IsIconic(nint hwnd);
    [DllImport("user32")] private static extern bool IsWindow(nint hwnd);
    [DllImport("user32")] private static extern bool IsGUIThread(bool convert);
    [DllImport("user32")] private static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32")] private static extern uint GetCurrentThreadId();
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowTextW(nint hwnd, System.Text.StringBuilder text, int max);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
}

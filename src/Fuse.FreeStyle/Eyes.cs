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
    /// <summary>The control under the point; empty words when Windows does not say in time.</summary>
    Task<(string Kind, string Name)> ControlAtAsync(PixelPoint at, CancellationToken ct);
    /// <summary>The field that has the keyboard.</summary>
    Task<(string Name, bool IsPassword)> FocusAsync(CancellationToken ct);
}

internal sealed class WindowsEyes : IEyes
{
    /// <summary>An app that stopped answering must not hold Fuse up.</summary>
    private static readonly TimeSpan Patience = TimeSpan.FromMilliseconds(600);

    public int ProcessAt(PixelPoint at) => ProcessOf(WindowFromPoint(new() { X = at.X, Y = at.Y }));
    public int ProcessInFront() => ProcessOf(GetForegroundWindow());

    public int ProcessOf(nint window)
    {
        if (window == 0) return 0;
        GetWindowThreadProcessId(window, out var process);
        return process;
    }

    public Task<(string Kind, string Name)> ControlAtAsync(PixelPoint at, CancellationToken ct) => AskAsync(() =>
    {
        var e = AutomationElement.FromPoint(new System.Windows.Point(at.X, at.Y));
        // The words on a button are often a text of their own inside it.
        for (var i = 0; i < 3 && e.Current.ControlType is var kind && (kind == ControlType.Text || kind == ControlType.Image); i++)
        {
            if (TreeWalker.ControlViewWalker.GetParent(e) is not { } parent || parent.Current.ControlType is var above && (above == ControlType.Window || above == ControlType.Document || above == ControlType.Pane)) break;
            e = parent;
        }
        return (e.Current.ControlType.ProgrammaticName.Replace("ControlType.", ""), e.Current.Name ?? "");
    }, ("", ""), ct);

    public Task<(string Name, bool IsPassword)> FocusAsync(CancellationToken ct) => AskAsync(() =>
    {
        var e = AutomationElement.FocusedElement;
        return e is null ? ("", false) : (e.Current.Name ?? "", e.Current.IsPassword);
    }, ("", false), ct);

    private static async Task<T> AskAsync<T>(Func<T> ask, T unknown, CancellationToken ct)
    {
        var work = Task.Factory.StartNew(ask, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        try
        {
            return await work.WaitAsync(Patience, ct);
        }
        catch (Exception e) when (e is TimeoutException or ElementNotAvailableException or COMException or InvalidOperationException or ArgumentException)
        {
            _ = work.ContinueWith(t => _ = t.Exception, CancellationToken.None, TaskContinuationOptions.OnlyOnFaulted, TaskScheduler.Default);
            return unknown;
        }
    }

    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [DllImport("user32")] private static extern nint WindowFromPoint(Point p);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int process);
}

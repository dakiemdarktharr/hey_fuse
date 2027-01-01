using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using Fuse.Contracts;

namespace Fuse.FreeStyle;

/// <summary>Moves the real mouse and types on the real keyboard. Places are physical screen pixels.</summary>
internal interface IHand
{
    Task MoveAsync(PixelPoint to, CancellationToken ct);
    Task ClickAsync(PixelPoint at, MouseButton button, int count, bool shift, CancellationToken ct);
    Task DragAsync(PixelPoint from, PixelPoint to, bool shift, CancellationToken ct);
    Task ScrollAsync(PixelPoint at, int right, int down, CancellationToken ct);
    Task TypeAsync(string text, CancellationToken ct);
    Task PressAsync(IReadOnlyList<string> keys, CancellationToken ct);
    /// <summary>Puts text on the clipboard, presses Ctrl+V, and gives the user back what they had copied.</summary>
    Task PasteAsync(string text, CancellationToken ct);
    /// <summary>Lets go of everything that may still be down. Safe to call at any time.</summary>
    void LetGo();
}

/// <summary>What was copied, with the marks it had.</summary>
/// <param name="Text">Null for a picture or files.</param>
/// <param name="Marks">What each of <see cref="MarkNames"/> holds, for those that are there.</param>
/// <param name="Others">The same for <see cref="OtherNames"/>: a string, file names, or bytes.</param>
internal sealed record Copied(string? Text, IReadOnlyDictionary<string, byte[]> Marks, IReadOnlyDictionary<string, object>? Others = null)
{
    /// <summary>Formats that tell clipboard managers, Windows' own history and its cloud to leave a copy alone. Password managers set them.</summary>
    public static readonly string[] MarkNames = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];

    /// <summary>Formatting, files and whether they were cut, and pictures. Any app can read these again later, unlike an app's own formats.</summary>
    private static readonly string[] OtherNames = [DataFormats.Html, DataFormats.Rtf, DataFormats.FileDrop, "Preferred DropEffect", "PNG", DataFormats.Dib];

    /// <summary>A number of 32 bits. For the last two marks it means no; the first only has to be there.</summary>
    private static byte[] No => new byte[4];

    /// <summary>Text that nobody may keep.</summary>
    public static Copied InPassing(string text) => new(text, MarkNames.ToDictionary(name => name, _ => No));

    /// <summary>Null when nothing was copied, or nothing Fuse can put back.</summary>
    public static Copied? From(IDataObject? data)
    {
        if (data is null) return null;
        var text = data.GetDataPresent(DataFormats.UnicodeText) ? data.GetData(DataFormats.UnicodeText) as string : null;
        var others = new Dictionary<string, object>();
        foreach (var name in OtherNames)
            if (Other(data, name) is { } held) others[name] = held;
        if (text is null && others.Count == 0) return null;
        return new(text, MarkNames.Where(name => data.GetDataPresent(name, autoConvert: false)).ToDictionary(name => name, name =>
        {
            // A mark that holds no number still means that somebody wanted the copy left alone.
            var held = data.GetData(name, autoConvert: false) switch { MemoryStream stream => stream.ToArray(), byte[] bytes => bytes, _ => [] };
            return held.Length < No.Length ? No : held;
        }), others);
    }

    /// <summary>An app may be unable to deliver a format it promised. The rest is worth keeping all the same.</summary>
    private static object? Other(IDataObject data, string name)
    {
        try
        {
            if (!data.GetDataPresent(name, autoConvert: false)) return null;
            var held = data.GetData(name, autoConvert: false);
            return held is MemoryStream stream ? stream.ToArray() : held is string or string[] or byte[] ? held : null;
        }
        catch (Exception e) when (e is ExternalException or OutOfMemoryException) { return null; }
    }

    public DataObject ToData()
    {
        var data = new DataObject();
        if (Text is not null) data.SetData(DataFormats.UnicodeText, Text);
        foreach (var (name, held) in Others ?? new Dictionary<string, object>()) data.SetData(name, held is byte[] bytes ? new MemoryStream(bytes) : held, autoConvert: false);
        foreach (var (name, held) in Marks) data.SetData(name, new MemoryStream(held), autoConvert: false);
        return data;
    }
}

/// <summary>The user's clipboard. Called on a thread of the kind it wants; tests keep a clipboard of their own.</summary>
internal interface ICopies
{
    /// <summary>Null when nothing was copied, or nothing Fuse can put back.</summary>
    Copied? Read();
    void Put(Copied copied);
    void Clear();
}

internal sealed class WindowsCopies : ICopies
{
    public Copied? Read() => Copied.From(Clipboard.GetDataObject());
    public void Put(Copied copied) => Clipboard.SetDataObject(copied.ToData(), copy: true);
    public void Clear() => Clipboard.Clear();
}

/// <summary>Through SendInput, each event marked as Fuse's own. After freefall's clients/windows/src/win/input.rs (MIT).</summary>
/// <param name="send">Hands events to Windows and says how many it took; tests keep them instead.</param>
/// <param name="isSwapped">Whether the user has swapped the mouse buttons in Windows.</param>
internal sealed class WindowsHand(Func<WindowsHand.Input[], int>? send = null, Func<int, CancellationToken, Task>? pause = null, ICopies? copies = null, Func<bool>? isSwapped = null) : IHand
{
    private const uint MouseType = 0, KeyType = 1;
    private const uint MoveFlag = 0x0001, LeftDown = 0x0002, LeftUp = 0x0004, RightDown = 0x0008, RightUp = 0x0010, MiddleDown = 0x0020, MiddleUp = 0x0040,
        Wheel = 0x0800, HWheel = 0x1000, VirtualDesk = 0x4000, Absolute = 0x8000;
    private const uint ExtendedKey = 0x0001, KeyUp = 0x0002, Unicode = 0x0004;
    private const int WheelNotch = 120;
    /// <summary>How long an app may take to read the clipboard before what the user had copied goes back on it.</summary>
    private const int ClipboardReadMs = 2500;

    private readonly Func<Input[], int> _send = send ?? (i => (int)SendInput((uint)i.Length, i, Marshal.SizeOf<Input>()));
    private readonly Func<int, CancellationToken, Task> _pause = pause ?? Task.Delay;
    private readonly ICopies _copies = copies ?? new WindowsCopies();
    private readonly Func<bool> _isSwapped = isSwapped ?? (() => GetSystemMetrics(23 /* SM_SWAPBUTTON */) != 0);
    private readonly HashSet<string> _keysDown = [];
    private MouseButton? _buttonDown;

    public async Task MoveAsync(PixelPoint to, CancellationToken ct)
    {
        GetCursorPos(out var from);
        var distance = Math.Sqrt(Math.Pow(to.X - from.X, 2) + Math.Pow(to.Y - from.Y, 2));
        // Slow enough to follow with the eye, quick enough not to wait for.
        var steps = Math.Clamp((int)(distance / 45), 1, 24);
        for (var i = 1; i <= steps; i++)
        {
            ct.ThrowIfCancellationRequested();
            var t = (double)i / steps;
            var eased = t * t * (3 - 2 * t);
            Send(MoveTo(new((int)Math.Round(from.X + (to.X - from.X) * eased), (int)Math.Round(from.Y + (to.Y - from.Y) * eased))));
            if (i < steps) await _pause(12, ct);
        }
        await _pause(40, ct);
    }

    public async Task ClickAsync(PixelPoint at, MouseButton button, int count, bool shift, CancellationToken ct)
    {
        await MoveAsync(at, ct);
        if (shift) Key("shift", true);
        for (var i = 0; i < count; i++)
        {
            if (i > 0) await _pause(70, ct);
            Button(button, true);
            await _pause(35, ct);
            Button(button, false);
        }
        if (shift) Key("shift", false);
    }

    public async Task DragAsync(PixelPoint from, PixelPoint to, bool shift, CancellationToken ct)
    {
        await MoveAsync(from, ct);
        if (shift) Key("shift", true);
        Button(MouseButton.Left, true);
        await _pause(120, ct); // apps start a drag only after a short hold
        await MoveAsync(to, ct);
        await _pause(120, ct);
        Button(MouseButton.Left, false);
        if (shift) Key("shift", false);
    }

    public async Task ScrollAsync(PixelPoint at, int right, int down, CancellationToken ct)
    {
        await MoveAsync(at, ct);
        for (var i = 0; i < Math.Max(Math.Abs(right), Math.Abs(down)); i++)
        {
            ct.ThrowIfCancellationRequested();
            if (i < Math.Abs(down)) Send(MouseEvent(Wheel, -Math.Sign(down) * WheelNotch));
            if (i < Math.Abs(right)) Send(MouseEvent(HWheel, Math.Sign(right) * WheelNotch));
            await _pause(30, ct);
        }
    }

    public async Task TypeAsync(string text, CancellationToken ct)
    {
        foreach (var c in text.Replace("\r\n", "\n"))
        {
            ct.ThrowIfCancellationRequested();
            if (c is '\n' or '\t') await PressAsync([c == '\n' ? "enter" : "tab"], ct);
            else Send(new Input { Type = KeyType, Key = new() { Scan = c, Flags = Unicode, ExtraInfo = OwnInput.Marker } },
                new Input { Type = KeyType, Key = new() { Scan = c, Flags = Unicode | KeyUp, ExtraInfo = OwnInput.Marker } });
            await _pause(9, ct);
        }
    }

    public async Task PressAsync(IReadOnlyList<string> keys, CancellationToken ct)
    {
        foreach (var key in keys) Key(key, true);
        await _pause(35, ct);
        foreach (var key in keys.Reverse()) Key(key, false);
    }

    public async Task PasteAsync(string text, CancellationToken ct)
    {
        var before = await OnClipboard(_copies.Read);
        await OnClipboard(() => { _copies.Put(Copied.InPassing(text)); return true; });
        var since = Stopwatch.GetTimestamp();
        try
        {
            await PressAsync(["ctrl", "v"], ct);
            await _pause(ClipboardReadMs, ct);
        }
        catch (OperationCanceledException)
        {
            // The keys were pressed. Put back now, the app might paste what the user had copied into the design instead.
            LetGo();
            await _pause(Math.Max(0, ClipboardReadMs - (int)Stopwatch.GetElapsedTime(since).TotalMilliseconds), CancellationToken.None);
            throw;
        }
        finally
        {
            await OnClipboard(() =>
            {
                if (_copies.Read()?.Text != text) return false; // they copied something since
                if (before is not null) _copies.Put(before);
                else _copies.Clear();
                return true;
            });
        }
    }

    public void LetGo()
    {
        if (_buttonDown is { } button) TryLetGo(() => Button(button, false));
        foreach (var key in _keysDown.ToArray()) TryLetGo(() => Key(key, false));
        _buttonDown = null;
        _keysDown.Clear();

        // Windows refusing here leaves nothing better to do; the next key the user presses clears it.
        static void TryLetGo(Action up)
        {
            try { up(); } catch (FreeStyleException) { }
        }
    }

    /// <summary>The clipboard belongs to one program at a time and wants a thread of its own kind.</summary>
    internal static Task<T> OnClipboard<T>(Func<T> use)
    {
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        var thread = new Thread(() =>
        {
            for (var i = 0; ; i++)
            {
                try
                {
                    done.SetResult(use());
                    return;
                }
                catch (ExternalException) when (i < 8)
                {
                    Thread.Sleep(60);
                }
                catch (Exception e)
                {
                    done.SetException(new FreeStyleException("Another app is holding the clipboard, so Fuse couldn't paste. Try again.", e.Message, e));
                    return;
                }
            }
        }) { IsBackground = true, Name = "Fuse clipboard" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return done.Task;
    }

    private void Button(MouseButton button, bool down)
    {
        if (down) _buttonDown = button;
        // SendInput names the buttons as they are before the user's swap.
        var sent = button switch { MouseButton.Left when _isSwapped() => MouseButton.Right, MouseButton.Right when _isSwapped() => MouseButton.Left, _ => button };
        Send(MouseEvent(sent switch
        {
            MouseButton.Right => down ? RightDown : RightUp,
            MouseButton.Middle => down ? MiddleDown : MiddleUp,
            _ => down ? LeftDown : LeftUp,
        }, 0));
        if (!down) _buttonDown = null;
    }

    private void Key(string name, bool down)
    {
        if (down) _keysDown.Add(name);
        var code = Keys.Code(name);
        Send(new Input
        {
            Type = KeyType,
            Key = new() { Vk = code, Scan = (ushort)MapVirtualKey(code, 0), Flags = (Keys.IsExtended(name) ? ExtendedKey : 0) | (down ? 0 : KeyUp), ExtraInfo = OwnInput.Marker },
        });
        if (!down) _keysDown.Remove(name);
    }

    private static Input MouseEvent(uint flags, int data) => new() { Type = MouseType, Mouse = new() { Data = data, Flags = flags, ExtraInfo = OwnInput.Marker } };

    private static Input MoveTo(PixelPoint at)
    {
        var (x, y) = ToAbsolute(at, new(GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)));
        return new() { Type = MouseType, Mouse = new() { Dx = x, Dy = y, Flags = MoveFlag | Absolute | VirtualDesk, ExtraInfo = OwnInput.Marker } };
    }

    /// <summary>Windows takes places as parts of 65536 of the whole desktop and rounds down, so this rounds up to land on the same pixel.</summary>
    internal static (int X, int Y) ToAbsolute(PixelPoint at, PixelRect desktop)
    {
        static int Part(int value, int start, int size) => (int)(((long)Math.Clamp(value - start, 0, size - 1) * 65536 + size - 1) / size);
        return (Part(at.X, desktop.X, desktop.Width), Part(at.Y, desktop.Y, desktop.Height));
    }

    private void Send(params Input[] inputs)
    {
        if (_send(inputs) == inputs.Length) return;
        throw new FreeStyleException("Windows didn't let Fuse use the mouse and keyboard here. If the app runs as administrator, open it normally, then try again.",
            $"SendInput took fewer than {inputs.Length} events (error {Marshal.GetLastPInvokeError()})");
    }

    [StructLayout(LayoutKind.Sequential)] internal struct KeyboardInput { public ushort Vk, Scan; public uint Flags, Time; public nint ExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] internal struct MouseInput { public int Dx, Dy, Data; public uint Flags, Time; public nint ExtraInfo; }
    /// <summary>INPUT on 64-bit Windows.</summary>
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    internal struct Input
    {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public KeyboardInput Key;
        [FieldOffset(8)] public MouseInput Mouse;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }

    [DllImport("user32", SetLastError = true)] private static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32")] private static extern bool GetCursorPos(out Point p);
    [DllImport("user32")] private static extern int GetSystemMetrics(int index);
    [DllImport("user32", EntryPoint = "MapVirtualKeyW")] private static extern uint MapVirtualKey(uint code, uint kind);
}

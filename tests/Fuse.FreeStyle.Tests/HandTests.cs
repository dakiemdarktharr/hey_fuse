using Fuse.Contracts;

namespace Fuse.FreeStyle.Tests;

/// <summary>What would go to Windows. Nothing is sent, so the user's mouse and keyboard stay theirs.</summary>
public class HandTests
{
    private readonly List<WindowsHand.Input> _sent = [];
    private readonly WindowsHand _hand;
    public HandTests() => _hand = new(i => { _sent.AddRange(i); return i.Length; }, (_, ct) => { ct.ThrowIfCancellationRequested(); return Task.CompletedTask; });

    [Fact]
    public async Task Every_event_is_marked_as_fuses_own()
    {
        await _hand.ClickAsync(new(10, 10), MouseButton.Left, 2, true, default);
        await _hand.TypeAsync("Xin chào\n", default);
        await _hand.PressAsync(["ctrl", "v"], default);
        Assert.NotEmpty(_sent);
        Assert.All(_sent, i => Assert.Equal(OwnInput.Marker, i.Type == 0 ? i.Mouse.ExtraInfo : i.Key.ExtraInfo));
    }

    [Fact]
    public async Task A_stopped_drag_lets_go_of_the_button_and_the_key()
    {
        using var stop = new CancellationTokenSource();
        var hand = new WindowsHand(i => { _sent.AddRange(i); if (i.Any(e => e is { Type: 0, Mouse.Flags: 0x0002 })) stop.Cancel(); return i.Length; }, (_, ct) => { ct.ThrowIfCancellationRequested(); return Task.CompletedTask; });
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => hand.DragAsync(new(1, 1), new(500, 500), true, stop.Token));
        hand.LetGo();
        Assert.Equal((0u, 0x0004u), (_sent[^2].Type, _sent[^2].Mouse.Flags));
        Assert.Equal((1u, (ushort)0x10, 0x0002u), (_sent[^1].Type, _sent[^1].Key.Vk, _sent[^1].Key.Flags));
        var count = _sent.Count;
        hand.LetGo();
        Assert.Equal(count, _sent.Count);
    }

    [Fact]
    public async Task Windows_refusing_is_said_plainly() =>
        Assert.Contains("administrator", (await Assert.ThrowsAsync<FreeStyleException>(() => new WindowsHand(_ => 0).PressAsync(["a"], default))).UserMessage);

    /// <summary>A clipboard of its own, so the user's stays as it is.</summary>
    private sealed class Copies(Copied? held) : ICopies
    {
        public Copied? Held = held;
        public Copied? Read() => Held;
        public void Put(Copied copied) => Held = copied;
    }

    private static Copied Unmarked(string text) => new(text, new Dictionary<string, byte[]>());

    [Fact]
    public async Task A_paste_gives_the_user_their_own_text_back()
    {
        var theirs = Unmarked("theirs");
        var copies = new Copies(theirs);
        // Also when stopped half-way.
        foreach (var isStopped in (bool[])[false, true])
        {
            var hand = new WindowsHand(i => i.Length, (_, _) => isStopped ? Task.FromCanceled(new(true)) : Task.CompletedTask, copies);
            var paste = hand.PasteAsync("<svg/>", default);
            if (isStopped) await Assert.ThrowsAnyAsync<OperationCanceledException>(() => paste);
            else await paste;
            Assert.Same(theirs, copies.Held);
        }
        // But not over something they copied since.
        var newer = Unmarked("newer");
        await new WindowsHand(i => i.Length, (_, _) => { copies.Held = newer; return Task.CompletedTask; }, copies).PasteAsync("<svg/>", default);
        Assert.Same(newer, copies.Held);
    }

    [Fact]
    public async Task A_secret_copy_stays_out_of_the_clipboard_history_and_so_does_what_fuse_pastes()
    {
        var secret = Copied.InPassing("hunter2");
        var copies = new Copies(secret);
        Copied? pasted = null;
        await new WindowsHand(i => { pasted ??= copies.Held; return i.Length; }, (_, _) => Task.CompletedTask, copies).PasteAsync("<svg/>", default);
        Assert.Equal("<svg/>", pasted!.Text);
        Assert.Equal(Copied.MarkNames.Order(), pasted.Marks.Keys.Order());
        Assert.All(pasted.Marks.Values, held => Assert.Equal(new byte[4], held));
        Assert.Same(secret, copies.Held);
    }

    [Fact]
    public void The_marks_of_a_copy_survive_the_trip_through_a_data_object()
    {
        var copied = new Copied("chào 😀", new Dictionary<string, byte[]> { [Copied.MarkNames[0]] = [], [Copied.MarkNames[2]] = [1, 0, 0, 0] });
        var back = Copied.From(copied.ToData())!;
        Assert.Equal("chào 😀", back.Text);
        Assert.Equal([Copied.MarkNames[0], Copied.MarkNames[2]], back.Marks.Keys);
        // One without a number is still a mark.
        Assert.Equal(new byte[4], back.Marks[Copied.MarkNames[0]]);
        Assert.Equal([1, 0, 0, 0], back.Marks[Copied.MarkNames[2]]);
        Assert.Empty(Copied.From(Unmarked("x").ToData())!.Marks);
        Assert.Null(Copied.From(new System.Windows.DataObject("some picture", new byte[1])));
    }

    [Theory]
    [InlineData(0, 0, 1920, 1200)]
    [InlineData(-1280, -200, 3200, 1400)]
    public void Places_survive_the_trip_through_windows_units(int x, int y, int width, int height)
    {
        var desktop = new PixelRect(x, y, width, height);
        for (var i = 0; i < width; i += 7)
            for (var j = 0; j < height; j += 101)
            {
                var (ax, ay) = WindowsHand.ToAbsolute(new(x + i, y + j), desktop);
                Assert.Equal((i, j), ((int)((long)ax * width / 65536), (int)((long)ay * height / 65536)));
            }
    }
}

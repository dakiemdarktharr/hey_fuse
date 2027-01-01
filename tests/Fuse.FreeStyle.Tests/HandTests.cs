using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Windows;
using Fuse.Contracts;
using IComData = System.Runtime.InteropServices.ComTypes.IDataObject;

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

    [Theory]
    [InlineData(false, 0x0002u, 0x0004u, 0x0008u, 0x0010u)]
    [InlineData(true, 0x0008u, 0x0010u, 0x0002u, 0x0004u)]
    public async Task A_click_is_the_button_meant_also_when_the_user_has_swapped_them(bool isSwapped, uint leftDown, uint leftUp, uint rightDown, uint rightUp)
    {
        var hand = new WindowsHand(i => { _sent.AddRange(i); return i.Length; }, (_, _) => Task.CompletedTask, isSwapped: () => isSwapped);
        await hand.ClickAsync(new(10, 10), MouseButton.Left, 1, false, default);
        await hand.ClickAsync(new(10, 10), MouseButton.Right, 1, false, default);
        await hand.ClickAsync(new(10, 10), MouseButton.Middle, 1, false, default);
        const uint move = 0x0001;
        Assert.Equal([leftDown, leftUp, rightDown, rightUp, 0x0020u, 0x0040u], _sent.Select(i => i.Mouse.Flags).Where(f => (f & move) == 0));
    }

    [Fact]
    public async Task A_stopped_drag_lets_go_of_the_button_and_the_key()
    {
        using var stop = new CancellationTokenSource();
        var hand = new WindowsHand(i => { _sent.AddRange(i); if (i.Any(e => e is { Type: 0, Mouse.Flags: 0x0002 })) stop.Cancel(); return i.Length; }, (_, ct) => { ct.ThrowIfCancellationRequested(); return Task.CompletedTask; }, isSwapped: () => false);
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
        public void Clear() => Held = null;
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
    public async Task A_paste_the_user_interrupts_still_reaches_an_app_that_reads_late()
    {
        var theirs = Unmarked("theirs");
        var copies = new Copies(theirs);
        var waits = new List<(int Ms, string? Held, bool IsUpToV)>();
        // Stopped while the keys are down, or while the app may still be reading.
        foreach (var at in (int[])[35, 2500])
        {
            using var taken = new CancellationTokenSource();
            _sent.Clear();
            waits.Clear();
            var hand = new WindowsHand(i => { _sent.AddRange(i); return i.Length; }, (ms, ct) =>
            {
                if (ms == at) taken.Cancel();
                ct.ThrowIfCancellationRequested();
                if (ms > 35) waits.Add((ms, copies.Held?.Text, _sent.Count(e => (e.Key.Flags & 2) != 0) == 2));
                return Task.CompletedTask;
            }, copies);
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => hand.PasteAsync("<svg/>", taken.Token));
            var (ms, held, isLetGo) = Assert.Single(waits);
            Assert.InRange(ms, 1500, 2500);
            Assert.Equal(("<svg/>", true), (held, isLetGo));
            Assert.Same(theirs, copies.Held);
        }
    }

    [Fact]
    public async Task What_fuse_pastes_does_not_stay_when_nothing_can_be_put_back()
    {
        var copies = new Copies(null);
        await new WindowsHand(i => i.Length, (_, _) => Task.CompletedTask, copies).PasteAsync("<svg/>", default);
        Assert.Null(copies.Held);
    }

    /// <summary>Goes through the memory Windows would hold it in, but not through the clipboard.</summary>
    private static Copied? Passed(Copied copied) => Copied.From(new DataObject(new Elsewhere(copied.ToData())));

    [Fact]
    public void A_copied_picture_comes_back_as_it_was()
    {
        byte[] bitmap = [40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0, .. new byte[24], 1, 2, 3, 0], png = [137, 80, 78, 71, 5];
        var data = new DataObject();
        data.SetData(DataFormats.Dib, new MemoryStream(bitmap), autoConvert: false);
        data.SetData("PNG", new MemoryStream(png), autoConvert: false);
        var back = Passed(Passed(Copied.From(new DataObject(new Elsewhere(data)))!)!)!;
        Assert.Null(back.Text);
        // Windows may hand out a little more memory than was asked for.
        Assert.Equal(bitmap, ((byte[])back.Others![DataFormats.Dib])[..bitmap.Length]);
        Assert.Equal(png, ((byte[])back.Others["PNG"])[..png.Length]);
    }

    [Fact]
    public void Copied_files_come_back_and_stay_cut_when_they_were()
    {
        var data = new DataObject();
        data.SetData(DataFormats.FileDrop, (string[])[@"C:\a\Ảnh 1.png", @"C:\b.txt"]);
        data.SetData("Preferred DropEffect", new MemoryStream([2, 0, 0, 0]), autoConvert: false);
        var back = Passed(Copied.From(new DataObject(new Elsewhere(data)))!)!;
        Assert.Equal([@"C:\a\Ảnh 1.png", @"C:\b.txt"], (string[])back.Others![DataFormats.FileDrop]);
        Assert.Equal([2, 0, 0, 0], ((byte[])back.Others["Preferred DropEffect"])[..4]);
    }

    [Fact]
    public void Copied_text_keeps_its_formatting()
    {
        const string html = "Version:0.9\r\nStartHTML:00000097\r\nEndHTML:00000170\r\n<html><!--StartFragment--><b>chào 😀</b><!--EndFragment--></html>", rtf = @"{\rtf1\ansi {\b ch\'e0o}}";
        var data = new DataObject(DataFormats.UnicodeText, "chào 😀");
        data.SetData(DataFormats.Html, html);
        data.SetData(DataFormats.Rtf, rtf);
        var back = Passed(Copied.From(new DataObject(new Elsewhere(data)))!)!;
        Assert.Equal(("chào 😀", html, rtf), (back.Text, back.Others![DataFormats.Html], back.Others[DataFormats.Rtf]));
    }

    [Fact]
    public void A_format_its_app_cannot_deliver_costs_only_itself()
    {
        var data = new DataObject(DataFormats.UnicodeText, "theirs");
        data.SetData(DataFormats.Html, "<b>theirs</b>");
        var copied = Copied.From(new DataObject(new Elsewhere(data, broken: DataFormats.Html)))!;
        Assert.Equal("theirs", copied.Text);
        Assert.DoesNotContain(DataFormats.Html, copied.Others!.Keys);
    }

    /// <summary>What another program put on the clipboard: it can only be asked through Windows' own interface.</summary>
    private sealed class Elsewhere(DataObject data, string? broken = null) : IComData
    {
        private readonly IComData _data = data;
        public void GetData(ref FORMATETC format, out STGMEDIUM medium)
        {
            if (broken is not null && (ushort)format.cfFormat == (ushort)DataFormats.GetDataFormat(broken).Id) throw new COMException("The app is gone.", unchecked((int)0x800401D0));
            _data.GetData(ref format, out medium);
        }
        public void GetDataHere(ref FORMATETC format, ref STGMEDIUM medium) => _data.GetDataHere(ref format, ref medium);
        public int QueryGetData(ref FORMATETC format) => _data.QueryGetData(ref format);
        public int GetCanonicalFormatEtc(ref FORMATETC from, out FORMATETC to) => _data.GetCanonicalFormatEtc(ref from, out to);
        public void SetData(ref FORMATETC format, ref STGMEDIUM medium, bool isReleased) => _data.SetData(ref format, ref medium, isReleased);
        public IEnumFORMATETC EnumFormatEtc(DATADIR direction) => _data.EnumFormatEtc(direction);
        public int DAdvise(ref FORMATETC format, ADVF advice, IAdviseSink sink, out int connection) => _data.DAdvise(ref format, advice, sink, out connection);
        public void DUnadvise(int connection) => _data.DUnadvise(connection);
        public int EnumDAdvise(out IEnumSTATDATA? advises) => _data.EnumDAdvise(out advises);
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

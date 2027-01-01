using System.Net;
using System.Security.Cryptography;
using Fuse.Contracts;

namespace Fuse.Voice.Tests;

public class DetectionTests
{
    [Theory]
    [InlineData("Hey Fuse.", true)]
    [InlineData(" hey, fuze make this blue", true)]
    [InlineData("Heyfuse!", true)]
    [InlineData("Hey FU's make this blue.", true)]
    [InlineData("Hey, did you see that?", false)]
    [InlineData("The fuse blew again.", false)]
    [InlineData("They use it daily.", false)]
    [InlineData("", false)]
    public void WakePhraseMatches(string heard, bool expected) => Assert.Equal(expected, WakePhrase.Matches(heard));

    [Fact]
    public void SpeechGateIgnoresSteadyNoiseAndHearsSpeech()
    {
        var gate = new SpeechGate();
        for (var i = 0; i < 200; i++) Assert.False(gate.IsSpeech(0.008f));
        Assert.True(gate.IsSpeech(0.1f));
        Assert.False(gate.IsSpeech(0.008f));
    }

    [Fact]
    public void OwnEchoDoesNotInterrupt()
    {
        var barge = new BargeIn();
        for (var i = 0; i < 300; i++) Assert.False(barge.Heard(mic: 0.05f, playing: 0.2f));
    }

    [Fact]
    public void UserTalkingOverSpeechInterruptsQuickly()
    {
        var barge = new BargeIn();
        for (var i = 0; i < 30; i++) barge.Heard(0.05f, 0.2f);
        var frames = 1;
        while (!barge.Heard(0.25f, 0.2f)) Assert.True(++frames < 10);
        Assert.Equal(6, frames);
    }
}

public sealed class WakeCarryOverTests : IAsyncLifetime
{
    private sealed class Mic : IMicrophone
    {
        public event Action<float[]>? Frame;
        public event Action<Exception>? Failed { add { } remove { } }
        public void Start() { }
        public void Dispose() { }

        public void Feed(float level, double seconds)
        {
            for (var i = 0; i < (int)(seconds * 16000 / 480); i++) Frame?.Invoke(Enumerable.Repeat(level, 480).ToArray());
        }
    }

    private sealed class Fake : IRecognizer
    {
        public volatile string Text = "";
        public readonly List<int> Lengths = [];

        public Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null)
        {
            lock (Lengths) Lengths.Add(samples.Length);
            return Task.FromResult(Text);
        }

        public int Calls { get { lock (Lengths) return Lengths.Count; } }
        public void Dispose() { }
    }

    private sealed class NoVoice : ISynthesizer
    {
        public int SampleRate => 16000;
        public float[] Synthesize(string chunk, string language, CancellationToken ct, int steps, float speed) => [];
        public void Dispose() { }
    }

    private readonly Mic _mic = new();
    private readonly Fake _accurate = new(), _quick = new() { Text = "Hey Fuse." };
    private readonly LocalVoice _voice;
    private int _wakes, _ends;

    public WakeCarryOverTests()
    {
        _voice = new(new ModelStore(Path.GetTempPath(), []), null, () => _mic, null!, () => (_accurate, _quick, new NoVoice()));
        _voice.WakeWordHeard += () => Interlocked.Increment(ref _wakes);
        _voice.SpeechEnded += () => Interlocked.Increment(ref _ends);
    }

    public Task InitializeAsync() => _voice.EnableAsync();
    public async Task DisposeAsync() => await _voice.DisposeAsync();

    private static async Task Until(Func<bool> done)
    {
        for (var i = 0; i < 200 && !done(); i++) await Task.Delay(10);
        Assert.True(done());
    }

    private async Task SayWakePhrase(double seconds = 0.8)
    {
        var before = _wakes;
        _mic.Feed(0.2f, seconds);
        _mic.Feed(0, 0.6);
        await Until(() => _wakes > before);
    }

    [Fact]
    public async Task KeyHoldStartsEmpty()
    {
        _quick.Text = "something else";
        _mic.Feed(0.2f, 0.8);
        _mic.Feed(0, 0.6);
        await Until(() => _quick.Calls == 1);
        await Task.Delay(50);
        await _voice.StartListeningAsync();
        Assert.Equal("", await _voice.StopListeningAsync());
        Assert.Equal(0, _accurate.Calls);
    }

    [Fact]
    public async Task ALateStartAfterTheWakePhraseStartsEmpty()
    {
        await SayWakePhrase();
        _mic.Feed(0, 2);
        await _voice.StartListeningAsync();
        Assert.Equal("", await _voice.StopListeningAsync());
        Assert.Equal(0, _accurate.Calls);
    }

    [Theory]
    [InlineData("Hey Fuse, make this blue.", "make this blue.")]
    [InlineData("Hey Fuse.", "")]
    [InlineData("Hey Fuse. Hey Fuse!", "")]
    public async Task WakePhraseIsLeftOutOfTheTranscript(string heard, string expected)
    {
        _accurate.Text = heard;
        await SayWakePhrase();
        await _voice.StartListeningAsync();
        Assert.Equal(expected, await _voice.StopListeningAsync());
        Assert.True(_accurate.Lengths[0] > 16000, "the words said before listening started were not kept");
    }

    [Fact]
    public async Task TheWakePhraseAloneDoesNotEndTheRequest()
    {
        _accurate.Text = "Hey Fuse.";
        await SayWakePhrase();
        await _voice.StartListeningAsync();
        _mic.Feed(0, 3);
        await Until(() => _accurate.Calls == 1);
        await Task.Delay(100);
        _mic.Feed(0, 1);
        Assert.Equal(0, _ends);
        Assert.Equal(1, _accurate.Calls);

        _accurate.Text = "Hey Fuse. Make it blue.";
        _mic.Feed(0.2f, 1);
        _mic.Feed(0, 1.5);
        await Until(() => _ends == 1);
        Assert.Equal("Make it blue.", await _voice.StopListeningAsync());
    }

    [Fact]
    public async Task SpeechFinishedBeforeListeningStartedStillEnds()
    {
        _accurate.Text = "Hey Fuse, make this blue.";
        await SayWakePhrase(1.8);
        _mic.Feed(0, 0.8);
        await _voice.StartListeningAsync();
        _mic.Feed(0, 0.3);
        await Until(() => _ends == 1);
        Assert.Equal("make this blue.", await _voice.StopListeningAsync());
        Assert.Equal(1, _accurate.Calls);
    }
}

public class TextTests
{
    [Fact]
    public void SplitsSentencesAndCapsLongOnes()
    {
        var chunks = Supertonic.Split("Xin chào. Bạn khỏe không?\n\n- " + string.Join(' ', Enumerable.Repeat("word", 100))).ToList();
        Assert.Equal(["Xin chào.", "Bạn khỏe không?"], chunks[..2]);
        Assert.True(chunks.Count >= 5);
        Assert.All(chunks, c => Assert.InRange(c.Length, 1, 200));
    }

    [Fact]
    public void AWordLongerThanAChunkIsCutBetweenCharacters()
    {
        var text = string.Concat(Enumerable.Repeat("a😀", 150));
        var chunks = Supertonic.Split(text).ToList();
        Assert.Equal(text, string.Concat(chunks));
        foreach (var chunk in chunks) Assert.NotEmpty(Supertonic.Clean(chunk));
        Assert.Equal(199, chunks[0].Length);
    }

    [Fact]
    public void NothingReadableGivesNoChunks() => Assert.Empty(Supertonic.Split(" ... \n --- "));

    [Fact]
    public void CleanRemovesMarkupAndEndsTheSentence() =>
        Assert.Equal("Use FF5733 here.", Supertonic.Clean("**Use** `#FF5733` here"));

    [Fact]
    public void ShortClipsGetAShorterEncoderContext()
    {
        Assert.Equal(768, Recognizer.ContextFor(16000 * 3));
        Assert.Equal(1500, Recognizer.ContextFor(16000 * 60));
    }
}

public sealed class ModelStoreTests : IDisposable
{
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "fuse-voice-" + Guid.NewGuid().ToString("N"));
    private readonly byte[] _content = Enumerable.Range(0, 5000).Select(i => (byte)i).ToArray();

    private ModelFile File(string? hash = null) =>
        new("m/model.bin", "https://example.test/model.bin", _content.Length, hash ?? Convert.ToHexStringLower(SHA256.HashData(_content)));

    private sealed class Server(Func<HttpRequestMessage, HttpResponseMessage> answer) : HttpMessageHandler
    {
        public int Requests;
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            Requests++;
            return Task.FromResult(answer(request));
        }
    }

    private sealed class Collect(List<VoiceDownload> into) : IProgress<VoiceDownload>
    {
        public void Report(VoiceDownload value) => into.Add(value);
    }

    private Server Serving() => new(_ => new(HttpStatusCode.OK) { Content = new ByteArrayContent(_content) });

    [Fact]
    public async Task DownloadsOnceReportsProgressThenReuses()
    {
        var server = Serving();
        var seen = new List<VoiceDownload>();
        var store = new ModelStore(_folder, [File()], server);
        await store.EnsureAsync(new Collect(seen), default);
        await store.EnsureAsync(null, default);
        Assert.Equal(1, server.Requests);
        Assert.Equal(_content.Length, seen[^1].BytesDone);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));
    }

    [Fact]
    public async Task ResumesAPartialFile()
    {
        var store = new ModelStore(_folder, [File()], new Server(request =>
        {
            var from = (int)request.Headers.Range!.Ranges.Single().From!;
            return new(HttpStatusCode.PartialContent) { Content = new ByteArrayContent(_content[from..]) };
        }));
        Directory.CreateDirectory(Path.Combine(_folder, "m"));
        System.IO.File.WriteAllBytes(store.PathOf("m/model.bin") + ".part", _content[..2000]);
        await store.EnsureAsync(null, default);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));
    }

    [Fact]
    public async Task ADownloadThatEndsAlwaysSaysSo()
    {
        var seen = new List<VoiceDownload>();
        var stalled = new Server(_ => new(HttpStatusCode.OK) { Content = new StreamContent(new Stalls(_content[..2000])) });
        await Assert.ThrowsAsync<VoiceException>(() => new ModelStore(_folder, [File()], stalled, TimeSpan.FromMilliseconds(300)).EnsureAsync(new Collect(seen), default)).WaitAsync(TimeSpan.FromSeconds(10));
        Assert.True(seen[^1].HasStopped);

        // Turned off meanwhile.
        using var off = new CancellationTokenSource(TimeSpan.FromMilliseconds(100));
        seen.Clear();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => new ModelStore(_folder, [File()], stalled).EnsureAsync(new Collect(seen), off.Token)).WaitAsync(TimeSpan.FromSeconds(10));
        Assert.True(seen[^1].HasStopped);

        // Everything was here but for the name.
        seen.Clear();
        var store = new ModelStore(_folder, [File()], Serving());
        System.IO.File.WriteAllBytes(store.PathOf("m/model.bin") + ".part", _content);
        await store.EnsureAsync(new Collect(seen), default);
        Assert.Equal(seen[^1].TotalBytes, seen[^1].BytesDone);
        Assert.DoesNotContain(seen, d => d.HasStopped);
    }

    [Fact]
    public async Task AFinishedDownloadThatOnlyMissedItsNameIsNotDownloadedAgain()
    {
        var server = Serving();
        var store = new ModelStore(_folder, [File()], server);
        var part = store.PathOf("m/model.bin") + ".part";
        Directory.CreateDirectory(Path.Combine(_folder, "m"));
        System.IO.File.WriteAllBytes(part, _content);
        await store.EnsureAsync(null, default);
        Assert.Equal(0, server.Requests);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));

        // As long as the right one, but damaged.
        System.IO.File.Delete(store.PathOf("m/model.bin"));
        System.IO.File.WriteAllBytes(part, new byte[_content.Length]);
        await store.EnsureAsync(null, default);
        Assert.Equal(1, server.Requests);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));
    }

    private sealed class Stalls(byte[] first) : Stream
    {
        private int _sent;
        public override bool CanRead => true;
        public override bool CanSeek => false;
        public override bool CanWrite => false;
        public override long Length => throw new NotSupportedException();
        public override long Position { get => throw new NotSupportedException(); set => throw new NotSupportedException(); }
        public override void Flush() { }
        public override int Read(byte[] buffer, int offset, int count) => throw new NotSupportedException();
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();

        public override async ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken ct = default)
        {
            if (_sent < first.Length)
            {
                var n = Math.Min(buffer.Length, first.Length - _sent);
                first.AsMemory(_sent, n).CopyTo(buffer);
                _sent += n;
                return n;
            }
            await Task.Delay(Timeout.Infinite, ct); // the connection goes silent
            return 0;
        }
    }

    [Fact]
    public async Task ASilentConnectionEndsWithAMessageAndTheNextTryContinues()
    {
        var stalled = new Server(_ => new(HttpStatusCode.OK) { Content = new StreamContent(new Stalls(_content[..2000])) });
        var store = new ModelStore(_folder, [File()], stalled, TimeSpan.FromMilliseconds(300));
        var error = await Assert.ThrowsAsync<VoiceException>(() => store.EnsureAsync(null, default)).WaitAsync(TimeSpan.FromSeconds(10));
        Assert.Contains("network", error.Message);
        Assert.Equal(2000, new FileInfo(store.PathOf("m/model.bin") + ".part").Length);

        var from = -1L;
        var healthy = new ModelStore(_folder, [File()], new Server(request =>
        {
            from = request.Headers.Range!.Ranges.Single().From!.Value;
            return new(HttpStatusCode.PartialContent) { Content = new ByteArrayContent(_content[(int)from..]) };
        }));
        await healthy.EnsureAsync(null, default);
        Assert.Equal(2000, from);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));
    }

    [Fact]
    public async Task TheCallersOwnCancellationIsNotReportedAsASilentNetwork()
    {
        var store = new ModelStore(_folder, [File()], new Server(_ => new(HttpStatusCode.OK) { Content = new StreamContent(new Stalls([])) }), TimeSpan.FromSeconds(30));
        using var cancel = new CancellationTokenSource(200);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => store.EnsureAsync(null, cancel.Token));
    }

    [Fact]
    public async Task WrongHashIsRejectedAndRemoved()
    {
        var store = new ModelStore(_folder, [File(new string('0', 64))], Serving());
        var error = await Assert.ThrowsAsync<VoiceException>(() => store.EnsureAsync(null, default));
        Assert.Contains("damaged", error.Message);
        Assert.False(System.IO.File.Exists(store.PathOf("m/model.bin")));
        Assert.False(System.IO.File.Exists(store.PathOf("m/model.bin") + ".part"));
    }

    [Fact]
    public async Task NetworkFailureGivesAPlainMessage()
    {
        var store = new ModelStore(_folder, [File()], new Server(_ => throw new HttpRequestException("offline")));
        var error = await Assert.ThrowsAsync<VoiceException>(() => store.EnsureAsync(null, default));
        Assert.Contains("Check the network", error.Message);
    }

    [Fact]
    public void ShippedManifestIsPinned()
    {
        Assert.All(Models.All, f =>
        {
            Assert.StartsWith("https://huggingface.co/", f.Url);
            Assert.DoesNotContain("/main/", f.Url);
            Assert.Matches("^[0-9a-f]{64}$", f.Sha256);
        });
    }

    public void Dispose()
    {
        if (Directory.Exists(_folder)) Directory.Delete(_folder, true);
    }
}

public sealed class VoiceOffTests
{
    [Fact]
    public async Task NothingIsDownloadedOpenedOrLoadedWhileOff()
    {
        var folder = Path.Combine(Path.GetTempPath(), "fuse-voice-off-" + Guid.NewGuid().ToString("N"));
        var opened = false;
        await using var voice = new LocalVoice(new ModelStore(folder, Models.All), null,
            () => { opened = true; throw new InvalidOperationException(); }, null!);

        await Assert.ThrowsAsync<VoiceException>(() => voice.StartListeningAsync());
        await Assert.ThrowsAsync<VoiceException>(() => voice.StopListeningAsync());
        await Assert.ThrowsAsync<VoiceException>(() => voice.SpeakAsync("hello"));
        await voice.DisableAsync();

        Assert.False(opened);
        Assert.False(Directory.Exists(folder));
    }
}

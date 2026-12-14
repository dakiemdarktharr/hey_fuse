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
        await store.EnsureAsync(UiLanguage.English, new Collect(seen), default);
        await store.EnsureAsync(UiLanguage.English, null, default);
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
        await store.EnsureAsync(UiLanguage.English, null, default);
        Assert.Equal(_content, System.IO.File.ReadAllBytes(store.PathOf("m/model.bin")));
    }

    [Fact]
    public async Task WrongHashIsRejectedAndRemoved()
    {
        var store = new ModelStore(_folder, [File(new string('0', 64))], Serving());
        var error = await Assert.ThrowsAsync<VoiceException>(() => store.EnsureAsync(UiLanguage.Vietnamese, null, default));
        Assert.Equal(error.Vietnamese, error.Message);
        Assert.False(System.IO.File.Exists(store.PathOf("m/model.bin")));
        Assert.False(System.IO.File.Exists(store.PathOf("m/model.bin") + ".part"));
    }

    [Fact]
    public async Task NetworkFailureGivesAPlainMessage()
    {
        var store = new ModelStore(_folder, [File()], new Server(_ => throw new HttpRequestException("offline")));
        var error = await Assert.ThrowsAsync<VoiceException>(() => store.EnsureAsync(UiLanguage.English, null, default));
        Assert.Equal(error.English, error.Message);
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

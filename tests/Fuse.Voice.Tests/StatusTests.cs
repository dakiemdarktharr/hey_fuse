using System.Net;
using System.Security.Cryptography;
using Fuse.Contracts;

namespace Fuse.Voice.Tests;

public sealed class StatusTests : IDisposable
{
    private readonly string _folder = Path.Combine(Path.GetTempPath(), "fuse-voice-status-" + Guid.NewGuid().ToString("N"));
    private readonly byte[] _small = Enumerable.Range(0, 3000).Select(i => (byte)i).ToArray();
    private readonly byte[] _large = Enumerable.Range(0, 9000).Select(i => (byte)(i * 7)).ToArray();

    private static ModelFile File(string name, byte[] content) =>
        new(name, "https://example.test/" + name, content.Length, Convert.ToHexStringLower(SHA256.HashData(content)));

    /// <summary>Serves the small file; the large one hangs until released, or fails.</summary>
    private sealed class Server(byte[] small, byte[] large) : HttpMessageHandler
    {
        public readonly TaskCompletionSource Release = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public readonly TaskCompletionSource Asked = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public bool Fail;

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            if (request.RequestUri!.AbsolutePath.EndsWith("small.bin")) return new(HttpStatusCode.OK) { Content = new ByteArrayContent(small) };
            if (Fail) return new(HttpStatusCode.NotFound);
            Asked.TrySetResult();
            await Release.Task.WaitAsync(ct);
            return new(HttpStatusCode.OK) { Content = new ByteArrayContent(large) };
        }
    }

    /// <summary>A microphone that sends frames of a known level as soon as it starts, and again on demand.</summary>
    private sealed class Mic(float level) : IMicrophone
    {
        public float Level = level;
        public event Action<float[]>? Frame;
        public event Action<Exception>? Failed;
        public bool Started, Disposed, Refuse;

        public void Start()
        {
            if (Refuse) throw new InvalidOperationException("No device.");
            Started = true;
            Send(3);
        }

        public void Send(int frames)
        {
            for (var i = 0; i < frames; i++) Frame?.Invoke(Enumerable.Repeat(Level, 480).ToArray());
        }

        public void Break() => Failed?.Invoke(new InvalidOperationException("Unplugged."));
        public void Dispose() => Disposed = true;
    }

    private sealed class Quiet : IRecognizer
    {
        public Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null) => Task.FromResult("");
        public void Dispose() { }
    }

    private sealed class Mute : ISynthesizer
    {
        public int SampleRate => 16000;
        public float[] Synthesize(string chunk, string language, CancellationToken ct, int steps, float speed) => [];
        public void Dispose() { }
    }

    private LocalVoice Voice(Server server, Mic mic, Func<(IRecognizer, IRecognizer, ISynthesizer)>? load = null) =>
        new(new ModelStore(_folder, [File("small.bin", _small), File("large.bin", _large)], server), null, () => mic, null!,
            load ?? (() => (new Quiet(), new Quiet(), new Mute())));

    private static async Task Until(Func<bool> done)
    {
        for (var i = 0; i < 300 && !done(); i++) await Task.Delay(10);
        Assert.True(done());
    }

    [Fact]
    public async Task GoesFromOffThroughDownloadingAndLoadingToReadyAndBackToOff()
    {
        var server = new Server(_small, _large);
        var loading = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var load = new ManualResetEventSlim();
        await using var voice = Voice(server, new Mic(0), () =>
        {
            loading.TrySetResult();
            load.Wait();
            return (new Quiet(), new Quiet(), new Mute());
        });
        Assert.Equal(new VoiceStatus(VoiceState.Off, null, null), voice.Status);

        var enabling = voice.EnableAsync();
        await server.Asked.Task;
        var downloading = voice.Status;
        Assert.Equal(VoiceState.Downloading, downloading.State);
        // The small file is done, the large one is still coming.
        Assert.Equal(100.0 * _small.Length / (_small.Length + _large.Length), downloading.Percent!.Value, 3);

        server.Release.SetResult();
        await loading.Task;
        Assert.Equal(VoiceState.Loading, voice.Status.State);
        load.Set();
        await enabling;
        Assert.Equal(new VoiceStatus(VoiceState.Ready, null, null), voice.Status);

        await voice.DisableAsync();
        Assert.Equal(VoiceState.Off, voice.Status.State);
    }

    [Fact]
    public async Task TurnedOffWhileLoadingItNeverOpensTheMicrophone()
    {
        var server = new Server(_small, _large);
        server.Release.SetResult();
        var loading = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var load = new ManualResetEventSlim();
        var mic = new Mic(0);
        await using var voice = Voice(server, mic, () =>
        {
            loading.TrySetResult();
            load.Wait();
            return (new Quiet(), new Quiet(), new Mute());
        });
        using var off = new CancellationTokenSource();
        var enabling = voice.EnableAsync(off.Token);
        await loading.Task;
        off.Cancel();
        load.Set();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => enabling);
        Assert.False(mic.Started);
        Assert.Equal(VoiceState.Off, voice.Status.State);
        // Turned on again, it listens.
        await voice.EnableAsync();
        Assert.True(mic.Started);
    }

    [Fact]
    public async Task AFailedDownloadIsReportedWithTheUsersMessage()
    {
        await using var voice = Voice(new Server(_small, _large) { Fail = true }, new Mic(0));
        var e = await Assert.ThrowsAsync<VoiceException>(() => voice.EnableAsync());

        Assert.Equal(VoiceState.Failed, voice.Status.State);
        Assert.Equal(e.Message, voice.Status.Problem);
        Assert.Contains("large.bin", voice.Status.Problem);
    }

    [Fact]
    public async Task CancellingTheDownloadLeavesVoiceOff()
    {
        var server = new Server(_small, _large);
        await using var voice = Voice(server, new Mic(0));
        using var cancel = new CancellationTokenSource();
        var enabling = voice.EnableAsync(cancel.Token);
        await server.Asked.Task;
        cancel.Cancel();

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => enabling);
        Assert.Equal(VoiceState.Off, voice.Status.State);
    }

    [Fact]
    public async Task MicLevelWithVoiceOffOpensAMicrophoneOnlyForTheTest()
    {
        var mic = new Mic(0.25f);
        var server = new Server(_small, _large);
        await using var voice = Voice(server, mic);
        var live = new List<float>();

        var level = await voice.MicLevelAsync(TimeSpan.FromMilliseconds(50), new Collect(live));

        Assert.Equal(0.25f, level, 4);
        Assert.True(level > LocalVoice.SpeechLevel);
        Assert.Equal(3, live.Count);
        Assert.True(mic.Started);
        Assert.True(mic.Disposed);
        // Nothing was downloaded or loaded for the test.
        Assert.False(Directory.Exists(_folder));
        Assert.Equal(VoiceState.Off, voice.Status.State);
    }

    [Fact]
    public async Task MicLevelDoesNotWaitForTheDownload()
    {
        var server = new Server(_small, _large);
        await using var voice = Voice(server, new Mic(0.25f));
        using var cancel = new CancellationTokenSource();
        var enabling = voice.EnableAsync(cancel.Token);
        await server.Asked.Task;
        try
        {
            Assert.Equal(0.25f, await voice.MicLevelAsync(TimeSpan.FromMilliseconds(50)).WaitAsync(TimeSpan.FromSeconds(5)), 4);
            Assert.Equal(VoiceState.Downloading, voice.Status.State);
        }
        finally
        {
            cancel.Cancel();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => enabling);
        }
    }

    [Fact]
    public async Task MicLevelOfSilenceIsBelowSpeech()
    {
        await using var voice = Voice(new Server(_small, _large), new Mic(0.002f));
        var level = await voice.MicLevelAsync(TimeSpan.FromMilliseconds(20));
        Assert.True(level < LocalVoice.SpeechLevel);
    }

    [Fact]
    public async Task MicLevelWithVoiceOnListensToTheOpenMicrophoneAndLeavesItOpen()
    {
        var mic = new Mic(0);
        var server = new Server(_small, _large);
        server.Release.SetResult();
        await using var voice = Voice(server, mic);
        await voice.EnableAsync();

        var testing = voice.MicLevelAsync(TimeSpan.FromMilliseconds(300));
        mic.Level = 0.5f;
        while (!testing.IsCompleted)
        {
            mic.Send(2);
            await Task.Delay(20);
        }
        Assert.Equal(0.5f, await testing, 4);
        Assert.False(mic.Disposed);
        Assert.Equal(VoiceState.Ready, voice.Status.State);
    }

    [Fact]
    public async Task AMicrophoneThatWillNotOpenFailsWithAPlainMessage()
    {
        await using var voice = Voice(new Server(_small, _large), new Mic(0) { Refuse = true });
        var e = await Assert.ThrowsAsync<VoiceException>(() => voice.MicLevelAsync(TimeSpan.FromSeconds(2)));
        Assert.Contains("microphone", e.Message);
    }

    [Fact]
    public async Task AMicrophoneThatBreaksDuringTheTestFailsAtOnce()
    {
        var mic = new Mic(0.1f);
        await using var voice = Voice(new Server(_small, _large), mic);
        var testing = voice.MicLevelAsync(TimeSpan.FromSeconds(30));
        await Until(() => mic.Started);
        mic.Break();

        await Assert.ThrowsAsync<VoiceException>(() => testing.WaitAsync(TimeSpan.FromSeconds(5)));
        Assert.True(mic.Disposed);
    }

    private sealed class Collect(List<float> into) : IProgress<float>
    {
        public void Report(float value) => into.Add(value);
    }

    public void Dispose()
    {
        if (Directory.Exists(_folder)) Directory.Delete(_folder, true);
    }
}

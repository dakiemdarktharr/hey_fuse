using Fuse.Contracts;

namespace Fuse.Voice.Tests;

/// <summary>A second hold right after a spoken one must not wait for, or lose words to, the first one's recognition.</summary>
public sealed class BackToBackTests : IAsyncLifetime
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

    /// <summary>The first recognition waits until the test lets it go, like Whisper on a busy PC.</summary>
    private sealed class Slow : IRecognizer
    {
        public readonly TaskCompletionSource Release = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public readonly List<int> Lengths = [];

        public async Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null)
        {
            int call;
            lock (Lengths)
            {
                Lengths.Add(samples.Length);
                call = Lengths.Count;
            }
            if (call == 1) await Release.Task.WaitAsync(ct);
            return call == 1 ? "first question" : "second question";
        }

        public int Calls { get { lock (Lengths) return Lengths.Count; } }
        public void Dispose() { }
    }

    private sealed class Idle : IRecognizer
    {
        public Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null) => Task.FromResult("");
        public void Dispose() { }
    }

    private sealed class NoVoice : ISynthesizer
    {
        public int SampleRate => 16000;
        public float[] Synthesize(string chunk, string language, CancellationToken ct, int steps, float speed) => [];
        public void Dispose() { }
    }

    private readonly Mic _mic = new();
    private readonly Slow _slow = new();
    private readonly LocalVoice _voice;

    public BackToBackTests() =>
        _voice = new(new ModelStore(Path.GetTempPath(), []), null, () => _mic, null!, () => (_slow, new Idle(), new NoVoice()));

    public Task InitializeAsync() => _voice.EnableAsync(UiLanguage.English);

    public async Task DisposeAsync()
    {
        _slow.Release.TrySetResult();
        await _voice.DisposeAsync();
    }

    [Fact]
    public async Task TheSecondHoldKeepsEveryWordWhileTheFirstIsStillBeingRecognized()
    {
        await _voice.StartListeningAsync();
        _mic.Feed(0.2f, 0.9);
        var first = _voice.StopListeningAsync();
        while (_slow.Calls == 0) await Task.Delay(5);

        // The recognition of the first is stuck. Starting again must not wait for it.
        var start = _voice.StartListeningAsync();
        Assert.True(start.IsCompletedSuccessfully);
        _mic.Feed(0.2f, 1.2);
        Assert.False(first.IsCompleted);

        var second = _voice.StopListeningAsync();
        _slow.Release.SetResult();
        Assert.Equal("first question", await first);
        Assert.Equal("second question", await second);

        // Each recognition got exactly the audio fed during its own hold: no frame lost, none shared.
        Assert.Equal([0.9, 1.2], _slow.Lengths.Select(n => Math.Round(n / 16000.0, 1)));
    }

    [Fact]
    public async Task TheAudioIsTakenWhenStopIsCalledNotWhenItIsAwaited()
    {
        await _voice.StartListeningAsync();
        _mic.Feed(0.2f, 0.9);
        var first = _voice.StopListeningAsync(); // not awaited: the next hold starts at once
        await _voice.StartListeningAsync();
        _mic.Feed(0.2f, 1.2);
        _slow.Release.SetResult();
        await first;
        Assert.Equal(0.9, Math.Round(_slow.Lengths[0] / 16000.0, 1));
        Assert.Equal("second question", await _voice.StopListeningAsync());
    }
}

/// <summary>Turning voice off while a recognition is running must neither crash nor free a model in use.</summary>
public sealed class DisableDuringRecognitionTests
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

    private sealed class Model(bool honorsCancel) : IRecognizer
    {
        public readonly TaskCompletionSource Started = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public readonly TaskCompletionSource Finish = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public volatile bool Running, Disposed, FreedWhileRunning;

        public async Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null)
        {
            Running = true;
            Started.TrySetResult();
            try
            {
                await (honorsCancel ? Finish.Task.WaitAsync(ct) : Finish.Task);
                return "heard";
            }
            finally
            {
                Running = false;
            }
        }

        public void Dispose()
        {
            if (Running) FreedWhileRunning = true;
            Disposed = true;
        }
    }

    private sealed class Idle : IRecognizer
    {
        public Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null) => Task.FromResult("");
        public void Dispose() { }
    }

    private sealed class NoVoice : ISynthesizer
    {
        public int SampleRate => 16000;
        public float[] Synthesize(string chunk, string language, CancellationToken ct, int steps, float speed) => [];
        public void Dispose() { }
    }

    private static async Task<(LocalVoice Voice, Task<string> Stop)> StopWhileRecognizing(Model model)
    {
        var mic = new Mic();
        var voice = new LocalVoice(new ModelStore(Path.GetTempPath(), []), null, () => mic, null!, () => (model, new Idle(), new NoVoice()));
        await voice.EnableAsync(UiLanguage.English);
        await voice.StartListeningAsync();
        mic.Feed(0.2f, 1);
        var stop = voice.StopListeningAsync();
        await model.Started.Task.WaitAsync(TimeSpan.FromSeconds(5));
        return (voice, stop);
    }

    [Fact]
    public async Task ARecognitionThatHonorsCancellationIsCutAndTheModelFreedAfterwards()
    {
        var model = new Model(honorsCancel: true);
        var (voice, stop) = await StopWhileRecognizing(model);
        await voice.DisableAsync().WaitAsync(TimeSpan.FromSeconds(5));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => stop);
        Assert.True(model.Disposed);
        Assert.False(model.FreedWhileRunning);
    }

    [Fact]
    public async Task ARecognitionThatCannotBeCutIsWaitedForBeforeTheModelIsFreed()
    {
        var model = new Model(honorsCancel: false);
        var (voice, stop) = await StopWhileRecognizing(model);
        var disabling = voice.DisableAsync();
        await Task.Delay(200);
        Assert.False(disabling.IsCompleted);
        Assert.False(model.Disposed);

        model.Finish.SetResult();
        await disabling.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.True(model.Disposed);
        Assert.False(model.FreedWhileRunning);
        try { await stop; } catch (OperationCanceledException) { }
    }

    [Fact]
    public async Task ListeningAfterVoiceIsOffSaysSoPlainly()
    {
        var model = new Model(honorsCancel: true);
        var (voice, stop) = await StopWhileRecognizing(model);
        await voice.DisableAsync();
        await Assert.ThrowsAsync<VoiceException>(() => voice.StartListeningAsync());
        try { await stop; } catch (OperationCanceledException) { }
    }
}

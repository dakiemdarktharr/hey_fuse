using System.Diagnostics;
using Fuse.Contracts;

namespace Fuse.Voice;

/// <summary>
/// Local speech. The constructor touches nothing: models are downloaded and loaded, and the microphone is
/// opened, only by <see cref="EnableAsync"/>. Events are raised on background threads.
/// </summary>
public sealed class LocalVoice : IVoice
{
    private const int Rate = WinMicrophone.Rate;
    private const int MaxListen = Rate * 60;

    private readonly ModelStore _store;
    private readonly IProgress<VoiceDownload>? _progress;
    private readonly Func<IMicrophone> _openMicrophone;
    private readonly ISpeaker _speaker;

    private readonly SemaphoreSlim _lifecycle = new(1, 1);
    private readonly SemaphoreSlim _speaking = new(1, 1);
    private readonly Lock _state = new();
    private Session? _session;
    private UiLanguage _language;

    public event Action? WakeWordHeard;
    public event Action<string>? PartialTranscript;

    /// <summary>While listening: the user spoke and has now been quiet, so a hands-free request can be ended.</summary>
    public event Action? SpeechEnded;

    /// <summary>A background failure, such as the microphone being unplugged. Voice stays enabled but deaf.</summary>
    public event Action<VoiceException>? Failed;

    public LocalVoice(string modelFolder, IProgress<VoiceDownload>? progress = null)
        : this(new ModelStore(modelFolder, Models.All), progress, () => new WinMicrophone(), new WinSpeaker())
    {
    }

    internal LocalVoice(ModelStore store, IProgress<VoiceDownload>? progress, Func<IMicrophone> openMicrophone, ISpeaker speaker)
    {
        _store = store;
        _progress = progress;
        _openMicrophone = openMicrophone;
        _speaker = speaker;
    }

    public async Task EnableAsync(UiLanguage language, CancellationToken ct = default)
    {
        await _lifecycle.WaitAsync(ct);
        try
        {
            _language = language;
            if (_session is not null) return;
            await _store.EnsureAsync(language, _progress, ct);
            var session = await Task.Run(() => Load(language), ct);
            try
            {
                var microphone = session.Microphone = _openMicrophone();
                microphone.Frame += frame => OnFrame(session, frame);
                microphone.Failed += e => Failed?.Invoke(NoMicrophone(e));
                lock (_state) _session = session;
                microphone.Start();
            }
            catch (Exception e)
            {
                lock (_state) _session = null;
                session.Dispose();
                throw NoMicrophone(e);
            }
        }
        finally
        {
            _lifecycle.Release();
        }
    }

    private Session Load(UiLanguage language)
    {
        var threads = Math.Clamp(Environment.ProcessorCount / 2, 2, 8);
        Recognizer? accurate = null, quick = null;
        try
        {
            accurate = new(_store.PathOf("whisper/ggml-small.bin"), threads);
            quick = new(_store.PathOf("whisper/ggml-tiny.bin"), 2);
            var voice = new Supertonic(_store.PathOf("supertonic"), "F1", threads);
            return new(accurate, quick, voice);
        }
        catch (Exception e)
        {
            accurate?.Dispose();
            quick?.Dispose();
            throw new VoiceException(language,
                "Không nạp được model giọng nói. Đóng bớt ứng dụng để có thêm bộ nhớ rồi bật lại. Bạn vẫn gõ chữ được.",
                "Could not load the voice models. Close some apps to free memory and turn voice on again. You can still type.", e);
        }
    }

    public async Task DisableAsync()
    {
        await _lifecycle.WaitAsync();
        try
        {
            Session? session;
            lock (_state)
            {
                session = _session;
                _session = null;
                session?.Closing.Cancel();
            }
            if (session is null) return;
            session.Microphone?.Dispose();
            // Wait for speech and recognition to leave the native code before freeing it.
            await _speaking.WaitAsync();
            try
            {
                await Task.Run(session.Dispose);
            }
            finally
            {
                _speaking.Release();
            }
        }
        finally
        {
            _lifecycle.Release();
        }
    }

    public Task StartListeningAsync(CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        lock (_state)
        {
            var session = Require();
            session.Speech?.Cancel();
            session.Partial?.Cancel();
            session.Partial = CancellationTokenSource.CreateLinkedTokenSource(session.Closing.Token);
            session.Recording = [];
            session.Voiced = 0;
            session.Quiet = 0;
            session.Ended = false;
            session.PartialAt = Rate * 2;
            session.Window.Clear();
            session.Lead.Clear();
        }
        return Task.CompletedTask;
    }

    public async Task<string> StopListeningAsync(CancellationToken ct = default)
    {
        Session session;
        float[] audio;
        bool voiced;
        lock (_state)
        {
            session = Require();
            if (session.Recording is null) return "";
            audio = [.. session.Recording];
            voiced = session.Voiced >= 5;
            session.Recording = null;
            session.Partial?.Cancel();
        }
        // Whisper invents sentences from silence, so silence is never sent to it.
        if (!voiced) return "";
        using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct, session.Closing.Token);
        var code = Code;
        try
        {
            return await Task.Run(() => session.Accurate.TranscribeAsync(audio, code, linked.Token), linked.Token);
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            throw new VoiceException(_language,
                "Không nhận dạng được giọng nói. Thử nói lại hoặc gõ chữ.",
                "Speech recognition failed. Say it again or type it.", e);
        }
    }

    public async Task SpeakAsync(string text, CancellationToken ct = default)
    {
        Session session;
        CancellationTokenSource speech;
        lock (_state)
        {
            session = Require();
            // Holding the key means the user has the floor.
            if (session.Recording is not null) return;
            session.Speech?.Cancel();
            speech = session.Speech = CancellationTokenSource.CreateLinkedTokenSource(ct, session.Closing.Token);
        }
        var held = false;
        Task<float[]>? next = null;
        try
        {
            await _speaking.WaitAsync(speech.Token);
            held = true;
            session.BargeIn = new();
            var chunks = Supertonic.Split(text).ToList();
            var code = Code;
            Task<float[]> Make(int i) => i < chunks.Count
                ? Task.Run(() => session.Voice.Synthesize(chunks[i], code, speech.Token), speech.Token)
                : Task.FromResult(Array.Empty<float>());

            next = Make(0);
            for (var i = 0; i < chunks.Count; i++)
            {
                var samples = await next;
                // Make the following sentence while this one plays.
                next = Make(i + 1);
                session.Playing = new(samples, session.Voice.SampleRate, Stopwatch.StartNew());
                await _speaker.PlayAsync(samples, session.Voice.SampleRate, speech.Token);
                session.Playing = null;
            }
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            // Interrupted by the user or by voice being turned off.
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            throw new VoiceException(_language,
                "Không đọc được câu trả lời. Kiểm tra loa hoặc tai nghe; chữ trên màn hình vẫn đầy đủ.",
                "Could not read the answer aloud. Check your speakers or headphones; the full text is on screen.", e);
        }
        finally
        {
            lock (_state)
            {
                if (session.Speech == speech) session.Speech = null;
            }
            if (held)
            {
                // A sentence still being synthesized must finish before the model can be freed.
                speech.Cancel();
                if (next is not null) await next.ContinueWith(_ => { }, TaskScheduler.Default);
                session.Playing = null;
                _speaking.Release();
            }
        }
    }

    private void OnFrame(Session session, float[] frame)
    {
        var level = SpeechGate.Level(frame);
        Action? notify = null;
        lock (_state)
        {
            if (_session != session) return;
            var speech = session.Gate.IsSpeech(level);
            if (session.Recording is { } recording)
                notify = Record(session, recording, frame, speech);
            else if (session.Speech is { } speaking)
            {
                if (session.Playing is { } playing && session.BargeIn.Heard(level, playing.RecentLevel()))
                    speaking.Cancel();
            }
            else
                Watch(session, frame, speech);
        }
        notify?.Invoke();
    }

    private Action? Record(Session session, List<float> recording, float[] frame, bool speech)
    {
        if (recording.Count < MaxListen) recording.AddRange(frame);
        if (speech)
        {
            session.Voiced++;
            session.Quiet = 0;
        }
        else session.Quiet += frame.Length;

        if (PartialTranscript is not null && session.Voiced >= 5 && recording.Count >= session.PartialAt
            && session.PartialTask.IsCompleted)
        {
            session.PartialAt = recording.Count + Rate * 2;
            float[] audio = [.. recording];
            var token = session.Partial!.Token;
            var code = Code;
            session.PartialTask = Task.Run(async () =>
            {
                try
                {
                    var text = await session.Accurate.TranscribeAsync(audio, code, token);
                    if (text.Length > 0 && !token.IsCancellationRequested) PartialTranscript?.Invoke(text);
                }
                catch (OperationCanceledException)
                {
                }
                catch (Exception e)
                {
                    Failed?.Invoke(Deaf(e));
                }
            });
        }

        if (session.Ended || session.Voiced < 5 || session.Quiet < Rate * 12 / 10) return null;
        session.Ended = true;
        return SpeechEnded;
    }

    /// <summary>Collects the start of each utterance and checks it for the wake phrase with the small model.</summary>
    private void Watch(Session session, float[] frame, bool speech)
    {
        var window = session.Window;
        session.Silence = speech ? 0 : session.Silence + frame.Length;
        if (session.Skipping)
        {
            session.Skipping = session.Silence < Rate / 2;
            return;
        }
        if (window.Count == 0 && !speech)
        {
            // Keep a little lead-in so the first consonant is not clipped.
            session.Lead.AddRange(frame);
            if (session.Lead.Count > Rate / 4) session.Lead.RemoveRange(0, session.Lead.Count - Rate / 4);
            return;
        }
        if (window.Count == 0) window.AddRange(session.Lead);
        window.AddRange(frame);
        var finished = session.Silence >= Rate / 2;
        if (!finished && window.Count < Rate * 2) return;

        float[] audio = [.. window];
        window.Clear();
        session.Lead.Clear();
        session.Skipping = !finished;
        if (audio.Length < Rate / 2 || !session.WakeTask.IsCompleted) return;
        session.WakeTask = Task.Run(async () =>
        {
            try
            {
                var text = await session.Quick.TranscribeAsync(audio, "en", session.Closing.Token);
                if (WakePhrase.Matches(text)) WakeWordHeard?.Invoke();
            }
            catch (OperationCanceledException)
            {
            }
            catch (Exception e)
            {
                Failed?.Invoke(Deaf(e));
            }
        });
    }

    private string Code => _language == UiLanguage.Vietnamese ? "vi" : "en";

    private Session Require() => _session ?? throw new VoiceException(_language,
        "Giọng nói chưa bật. Bật trong Cài đặt, hoặc gõ chữ.",
        "Voice is off. Turn it on in Settings, or type instead.");

    private VoiceException NoMicrophone(Exception e) => new(_language,
        "Không dùng được micro. Cắm micro và cho phép ứng dụng dùng micro trong Cài đặt Windows, rồi bật lại giọng nói.",
        "The microphone is not available. Plug one in and allow microphone access in Windows Settings, then turn voice on again.", e);

    private VoiceException Deaf(Exception e) => new(_language,
        "Nhận dạng giọng nói bị lỗi. Tắt rồi bật lại giọng nói.",
        "Speech recognition stopped working. Turn voice off and on again.", e);

    public async ValueTask DisposeAsync() => await DisableAsync();

    private sealed record Playback(float[] Samples, int SampleRate, Stopwatch Clock)
    {
        public float RecentLevel()
        {
            var at = (int)(Clock.Elapsed.TotalSeconds * SampleRate);
            var from = Math.Clamp(at - SampleRate * 3 / 10, 0, Samples.Length);
            var to = Math.Clamp(at, from, Samples.Length);
            var peak = 0f;
            var step = SampleRate * 3 / 100;
            for (var i = from; i < to; i += step)
                peak = Math.Max(peak, SpeechGate.Level(Samples.AsSpan(i, Math.Min(step, to - i))));
            return peak;
        }
    }

    private sealed class Session(Recognizer accurate, Recognizer quick, Supertonic voice) : IDisposable
    {
        public readonly Recognizer Accurate = accurate, Quick = quick;
        public readonly Supertonic Voice = voice;
        public readonly CancellationTokenSource Closing = new();
        public readonly SpeechGate Gate = new();
        public readonly List<float> Window = [], Lead = [];
        public IMicrophone? Microphone;
        public BargeIn BargeIn = new();
        public CancellationTokenSource? Speech, Partial;
        public Task PartialTask = Task.CompletedTask, WakeTask = Task.CompletedTask;
        public volatile Playback? Playing;
        public List<float>? Recording;
        public int Voiced, Quiet, PartialAt, Silence;
        public bool Ended, Skipping;

        public void Dispose()
        {
            Microphone?.Dispose();
            Accurate.Dispose();
            Quick.Dispose();
            Voice.Dispose();
        }
    }
}

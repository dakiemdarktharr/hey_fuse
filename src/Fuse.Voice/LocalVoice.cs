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
    // How long after the wake phrase StartListeningAsync still takes over what was already said.
    private const int CarryFor = Rate * 3 / 2;
    // Makes the recognizer spell the wake phrase the same way every time, so it can be cut off.
    private const string WakePrompt = "Hey Fuse,";
    private const int WakeHead = Rate * 3 / 2;

    private readonly ModelStore _store;
    private readonly IProgress<VoiceDownload>? _progress;
    private readonly Func<IMicrophone> _openMicrophone;
    private readonly Func<(IRecognizer Accurate, IRecognizer Quick, ISynthesizer Voice)> _loadEngines;
    private readonly ISpeaker _speaker;

    private readonly SemaphoreSlim _lifecycle = new(1, 1);
    private readonly SemaphoreSlim _speaking = new(1, 1);
    private readonly Lock _state = new();
    private Session? _session;
    private UiLanguage _language;
    private VoiceStatus _status = new(VoiceState.Off, null, null);

    public event Action? WakeWordHeard;
    public event Action<string>? PartialTranscript;

    /// <summary>While listening: the user spoke and has now been quiet, so a hands-free request can be ended.</summary>
    public event Action? SpeechEnded;

    /// <summary>A background failure, such as the microphone being unplugged. Voice stays enabled but deaf.</summary>
    public event Action<VoiceException>? Failed;

    /// <summary>Where the voice models stand: off, downloading (with a percentage once bytes flow), loading, ready or failed.</summary>
    public VoiceStatus Status
    {
        get { lock (_state) return _status; }
        private set { lock (_state) _status = value; }
    }

    /// <summary>The level <see cref="MicLevelAsync"/> must reach for the microphone to count as hearing speech.</summary>
    public const float SpeechLevel = SpeechGate.Floor;

    public LocalVoice(string modelFolder, IProgress<VoiceDownload>? progress = null)
        : this(new ModelStore(modelFolder, Models.All), progress, () => new WinMicrophone(), new WinSpeaker())
    {
    }

    internal LocalVoice(ModelStore store, IProgress<VoiceDownload>? progress, Func<IMicrophone> openMicrophone, ISpeaker speaker,
        Func<(IRecognizer, IRecognizer, ISynthesizer)>? loadEngines = null)
    {
        _loadEngines = loadEngines ?? LoadModels;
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
            try
            {
                Status = new(VoiceState.Downloading, null, null);
                await _store.EnsureAsync(language, new Tracked(this, _progress), ct);
                Status = new(VoiceState.Loading, null, null);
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
                Status = new(VoiceState.Ready, null, null);
            }
            catch (OperationCanceledException)
            {
                Status = new(VoiceState.Off, null, null);
                throw;
            }
            catch (Exception e)
            {
                Status = new(VoiceState.Failed, null, e.Message);
                throw;
            }
        }
        finally
        {
            _lifecycle.Release();
        }
    }

    private Session Load(UiLanguage language)
    {
        try
        {
            var (accurate, quick, voice) = _loadEngines();
            return new(accurate, quick, voice);
        }
        catch (Exception e)
        {
            throw new VoiceException(language,
                "Không nạp được model giọng nói. Đóng bớt ứng dụng để có thêm bộ nhớ rồi bật lại. Bạn vẫn gõ chữ được.",
                "Could not load the voice models. Close some apps to free memory and turn voice on again. You can still type.", e);
        }
    }

    private (IRecognizer, IRecognizer, ISynthesizer) LoadModels()
    {
        var threads = Math.Clamp(Environment.ProcessorCount / 2, 2, 8);
        Recognizer? accurate = null, quick = null;
        try
        {
            accurate = new(_store.PathOf("whisper/ggml-small.bin"), threads);
            quick = new(_store.PathOf("whisper/ggml-tiny.bin"), 2);
            return (accurate, quick, new Supertonic(_store.PathOf("supertonic"), "F1", threads));
        }
        catch
        {
            accurate?.Dispose();
            quick?.Dispose();
            throw;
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
                _status = new(VoiceState.Off, null, null);
            }
            if (session is null) return;
            session.Microphone?.Dispose();
            // Wait for speech and recognition to leave the native code before freeing it.
            await _speaking.WaitAsync();
            try
            {
                // Recognitions were told to stop; none may still be using a model when it is freed.
                await Task.WhenAll(session.Pending().Select(t => t.ContinueWith(static _ => { }, TaskScheduler.Default)));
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

    /// <summary>
    /// Listens for <paramref name="duration"/> and returns the loudest moment heard (0 to 1; compare with
    /// <see cref="SpeechLevel"/>). Uses the open microphone when voice is on, otherwise opens one just for the
    /// test. <paramref name="live"/> gets each 30 ms level, for a moving bar. Nothing is recorded or kept.
    /// </summary>
    public async Task<float> MicLevelAsync(TimeSpan duration, IProgress<float>? live = null, CancellationToken ct = default)
    {
        await _lifecycle.WaitAsync(ct);
        IMicrophone? own = null;
        IMicrophone microphone;
        var peak = 0f;
        var failed = new TaskCompletionSource<Exception>(TaskCreationOptions.RunContinuationsAsynchronously);
        void Heard(float[] frame)
        {
            var level = SpeechGate.Level(frame);
            lock (failed) peak = Math.Max(peak, level);
            live?.Report(level);
        }
        void Broke(Exception e) => failed.TrySetResult(e);
        try
        {
            microphone = _session?.Microphone ?? (own = _openMicrophone());
            microphone.Frame += Heard;
            microphone.Failed += Broke;
            try
            {
                if (own is not null)
                {
                    try
                    {
                        own.Start();
                    }
                    catch (Exception e)
                    {
                        throw NoMicrophone(e);
                    }
                }
                var done = await Task.WhenAny(Task.Delay(duration, ct), failed.Task);
                if (done == failed.Task) throw NoMicrophone(await failed.Task);
                await done;
            }
            finally
            {
                microphone.Frame -= Heard;
                microphone.Failed -= Broke;
            }
        }
        catch (Exception e) when (e is not (VoiceException or OperationCanceledException))
        {
            throw NoMicrophone(e);
        }
        finally
        {
            own?.Dispose();
            _lifecycle.Release();
        }
        lock (failed) return peak;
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
            // Only right after the wake phrase is there anything to take over; a held key starts empty.
            var woke = session.Candidate is { SinceWake: >= 0 } candidate ? candidate : null;
            session.Candidate = null;
            session.Recording = woke?.Audio ?? [];
            session.FromWake = woke is not null;
            session.Voiced = woke?.Voiced ?? 0;
            session.Quiet = woke?.Quiet ?? 0;
            session.Checked = 0;
            session.Result = null;
            session.Ended = false;
            session.PartialAt = Rate * 2;
            session.Window.Clear();
            session.Lead.Clear();
        }
        return Task.CompletedTask;
    }

    /// <summary>
    /// Ends the listen and recognizes it. The audio is taken when this is called, not when the result is awaited:
    /// a later <see cref="StartListeningAsync"/> never waits for the recognition and loses none of the words that
    /// follow, so a caller may start the next listen at once without awaiting this one. Returns "" when nothing was
    /// said; a recognition that is still running when voice is turned off throws <see cref="OperationCanceledException"/>.
    /// </summary>
    public async Task<string> StopListeningAsync(CancellationToken ct = default)
    {
        Task<string> work;
        CancellationTokenSource linked;
        lock (_state)
        {
            var session = Require();
            if (session.Recording is null) return "";
            float[] audio = [.. session.Recording];
            var fromWake = session.FromWake;
            // Already recognized while checking for the end of speech, and nothing was said since.
            var known = session.Checked == session.Voiced ? session.Result : null;
            var voiced = session.Voiced >= 5;
            session.Recording = null;
            session.Partial?.Cancel();
            // Whisper invents sentences from silence, so silence is never sent to it.
            if (!voiced) return "";
            if (known is not null) return known;
            // Started here, under the lock, so turning voice off cannot slip in between and free the model.
            linked = CancellationTokenSource.CreateLinkedTokenSource(ct, session.Closing.Token);
            var code = Code;
            var token = linked.Token;
            work = session.Track(Task.Run(() => TranscribeAsync(session, audio, code, fromWake, token), token));
        }
        try
        {
            return await work;
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            throw new VoiceException(_language,
                "Không nhận dạng được giọng nói. Thử nói lại hoặc gõ chữ.",
                "Speech recognition failed. Say it again or type it.", e);
        }
        finally
        {
            linked.Dispose();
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
            session.Candidate = null;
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
            {
                if (session.Candidate is { } candidate)
                {
                    candidate.Add(frame, speech);
                    if (candidate.SinceWake >= 0 && (candidate.SinceWake += frame.Length) > CarryFor) session.Candidate = null;
                }
                if (session.Candidate is not { SinceWake: >= 0 }) Watch(session, frame, speech);
            }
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

        var quiet = !session.Ended && session.Voiced >= 5 && session.Quiet >= Rate * 12 / 10;
        if (quiet && !session.FromWake)
        {
            session.Ended = true;
            return SpeechEnded;
        }

        if (!session.PartialTask.IsCompleted) return null;
        if (quiet && session.Voiced > session.Checked)
            CheckEnd(session, recording);
        else if (PartialTranscript is not null && !quiet && session.Voiced >= 5 && recording.Count >= session.PartialAt)
        {
            session.PartialAt = recording.Count + Rate * 2;
            float[] audio = [.. recording];
            var token = session.Partial!.Token;
            var (code, fromWake) = (Code, session.FromWake);
            session.PartialTask = Background(session, async () =>
            {
                var text = await TranscribeAsync(session, audio, code, fromWake, token);
                if (text.Length > 0 && !token.IsCancellationRequested) PartialTranscript?.Invoke(text);
            });
        }
        return null;
    }

    /// <summary>
    /// After the wake phrase, silence alone does not mean the request is over: the phrase may have been all
    /// that was said so far. The audio is recognized first, and the end is reported only if words follow it.
    /// </summary>
    private void CheckEnd(Session session, List<float> recording)
    {
        var voiced = session.Checked = session.Voiced;
        session.Result = null;
        float[] audio = [.. recording];
        var token = session.Partial!.Token;
        var code = Code;
        session.PartialTask = Background(session, async () =>
        {
            var text = await TranscribeAsync(session, audio, code, true, token);
            lock (_state)
            {
                if (token.IsCancellationRequested || session.Recording != recording || session.Voiced != voiced) return;
                session.Result = text;
                if (text.Length == 0) return;
                session.Ended = true;
            }
            SpeechEnded?.Invoke();
        });
    }

    private static async Task<string> TranscribeAsync(Session session, float[] audio, string language, bool fromWake, CancellationToken ct)
    {
        var text = await session.Accurate.TranscribeAsync(audio, language, ct, fromWake ? WakePrompt : null);
        return fromWake ? WakePhrase.Strip(text) : text;
    }

    private Task Background(Session session, Func<Task> work) => session.Track(Task.Run(async () =>
    {
        try
        {
            await work();
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception e)
        {
            Failed?.Invoke(Deaf(e));
        }
    }));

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
        if (window.Count == 0)
        {
            window.AddRange(session.Lead);
            session.WindowVoiced = 0;
        }
        window.AddRange(frame);
        if (speech) session.WindowVoiced++;
        var finished = session.Silence >= Rate / 2;
        if (!finished && window.Count < Rate * 2) return;

        float[] audio = [.. window];
        window.Clear();
        session.Lead.Clear();
        session.Skipping = !finished;
        if (audio.Length < Rate / 2 || !session.WakeTask.IsCompleted) return;
        // Everything said from here on is kept until the check is done, so nothing is lost.
        var candidate = session.Candidate = new Utterance([.. audio], session.WindowVoiced, session.Silence);
        session.WakeTask = Background(session, async () =>
        {
            var woke = await HasWakePhrase(session, audio);
            // What follows the phrase can confuse the small model, so the opening is also checked on its own.
            if (!woke && audio.Length > WakeHead) woke = await HasWakePhrase(session, audio[..WakeHead]);
            lock (_state)
            {
                if (!woke)
                {
                    if (session.Candidate == candidate) session.Candidate = null;
                    return;
                }
                if (session.Recording is not null) return;
                candidate.SinceWake = 0;
                session.Window.Clear();
                session.Skipping = false;
            }
            WakeWordHeard?.Invoke();
        });
    }

    private static async Task<bool> HasWakePhrase(Session session, float[] audio) =>
        WakePhrase.Matches(await session.Quick.TranscribeAsync(audio, "en", session.Closing.Token));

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

    /// <summary>Passes download progress on and keeps the percentage for <see cref="Status"/>.</summary>
    private sealed class Tracked(LocalVoice voice, IProgress<VoiceDownload>? next) : IProgress<VoiceDownload>
    {
        public void Report(VoiceDownload value)
        {
            var percent = value.TotalBytes == 0 ? 0 : Math.Min(100, value.BytesDone * 100.0 / value.TotalBytes);
            voice.Status = new(VoiceState.Downloading, percent, null);
            next?.Report(value);
        }
    }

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

    /// <summary>Speech that may turn out to have started with the wake phrase.</summary>
    private sealed class Utterance(List<float> audio, int voiced, int quiet)
    {
        public readonly List<float> Audio = audio;
        public int Voiced = voiced, Quiet = quiet;
        /// <summary>Samples heard since the phrase was recognized; negative while still checking.</summary>
        public int SinceWake = -1;

        public void Add(float[] frame, bool speech)
        {
            if (Audio.Count < MaxListen) Audio.AddRange(frame);
            if (speech) Voiced++;
            Quiet = speech ? 0 : Quiet + frame.Length;
        }
    }

    private sealed class Session(IRecognizer accurate, IRecognizer quick, ISynthesizer voice) : IDisposable
    {
        public readonly IRecognizer Accurate = accurate, Quick = quick;
        public readonly ISynthesizer Voice = voice;
        public readonly CancellationTokenSource Closing = new();
        public readonly SpeechGate Gate = new();
        public readonly List<float> Window = [], Lead = [];
        public IMicrophone? Microphone;
        public BargeIn BargeIn = new();
        public CancellationTokenSource? Speech, Partial;
        public Task PartialTask = Task.CompletedTask, WakeTask = Task.CompletedTask;
        public volatile Playback? Playing;
        public List<float>? Recording;
        public Utterance? Candidate;
        public string? Result;
        public int Voiced, Quiet, PartialAt, Silence, WindowVoiced, Checked;
        public bool Ended, Skipping, FromWake;
        private readonly HashSet<Task> _work = [];

        /// <summary>Remembers a background recognition so that turning voice off can wait for it.</summary>
        public T Track<T>(T task) where T : Task
        {
            lock (_work) _work.Add(task);
            task.ContinueWith(t => { lock (_work) _work.Remove(t); }, TaskScheduler.Default);
            return task;
        }

        public Task[] Pending()
        {
            lock (_work) return [.. _work];
        }

        public void Dispose()
        {
            Microphone?.Dispose();
            Accurate.Dispose();
            Quick.Dispose();
            Voice.Dispose();
        }
    }
}

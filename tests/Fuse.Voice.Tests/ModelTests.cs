using System.Diagnostics;
using System.Globalization;
using System.Text;
using Fuse.Contracts;
using NAudio.Wave;
using Xunit.Abstractions;

namespace Fuse.Voice.Tests;

/// <summary>Runs only when FUSE_VOICE_MODELS points at a folder holding the downloaded models.</summary>
public sealed class ModelFactAttribute : FactAttribute
{
    public static string? Folder => Environment.GetEnvironmentVariable("FUSE_VOICE_MODELS");

    public ModelFactAttribute()
    {
        if (Folder is null) Skip = "Set FUSE_VOICE_MODELS to the model folder to run the real models.";
    }
}

/// <summary>
/// The whole path with real models, sample audio in place of the microphone and a silent speaker.
/// Numbers go to report.txt next to the models.
/// </summary>
public class ModelTests(ITestOutputHelper output)
{
    private sealed class FileMicrophone : IMicrophone
    {
        public event Action<float[]>? Frame;
        public event Action<Exception>? Failed { add { } remove { } }
        public void Start() { }
        public void Dispose() { }

        public void Feed(float[] samples, int silenceFrames = 0)
        {
            for (var i = 0; i < samples.Length; i += 480) Frame?.Invoke(samples[i..Math.Min(samples.Length, i + 480)]);
            for (var i = 0; i < silenceFrames; i++) Frame?.Invoke(new float[480]);
        }
    }

    private sealed class SilentSpeaker : ISpeaker
    {
        public readonly List<(float[] Samples, int Rate)> Played = [];
        public readonly TaskCompletionSource Started = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public bool Hold;

        public async Task PlayAsync(float[] samples, int sampleRate, CancellationToken ct)
        {
            Played.Add((samples, sampleRate));
            Started.TrySetResult();
            if (Hold) await Task.Delay(Timeout.Infinite, ct);
        }
    }

    private static readonly (string Id, string Language, string Text)[] Sentences =
    [
        ("vi1", "vi", "Làm cho tiêu đề to hơn và căn nó theo mép trái của bức ảnh."),
        ("vi2", "vi", "Cho tôi ba bảng màu cho áp phích quán cà phê."),
        ("vi3", "vi", "Vì sao trang này trông chật chội, và tôi nên bỏ bớt cái gì?"),
        ("vi4", "vi", "Chưa đúng, kéo dài cái nút này ra một chút."),
        ("en1", "en", "Make the title bigger and align it with the left edge of the picture."),
        ("en2", "en", "Give me three color palettes for a coffee shop poster."),
        ("en3", "en", "Why does this slide feel crowded, and what should I remove?"),
    ];

    [ModelFact]
    public async Task MeasuresLatencyMemoryAndErrors()
    {
        var folder = ModelFactAttribute.Folder!;
        var samples = Directory.CreateDirectory(Path.Combine(folder, "samples")).FullName;
        var report = new StringBuilder();
        void Log(string line)
        {
            report.AppendLine(line);
            output.WriteLine(line);
            File.WriteAllText(Path.Combine(folder, "report.txt"), report.ToString());
        }
        var process = Process.GetCurrentProcess();
        long Memory()
        {
            process.Refresh();
            return process.PrivateMemorySize64 / 1024 / 1024;
        }

        Log($"cores={Environment.ProcessorCount}, private MB before enable={Memory()}");
        var microphone = new FileMicrophone();
        var speaker = new SilentSpeaker();
        await using var voice = new LocalVoice(new ModelStore(folder, Models.All), null, () => microphone, speaker);

        var clock = Stopwatch.StartNew();
        await voice.EnableAsync(UiLanguage.Vietnamese);
        Log($"enable (hash check + load): {clock.ElapsedMilliseconds} ms, private MB={Memory()}");

        // Text to speech, both languages, two voices.
        var clips = new List<(string Source, string Id, string Language, string Text, float[] Audio)>();
        foreach (var style in new[] { "F1", "M1" })
        {
            using var tts = new Supertonic(Path.Combine(folder, "supertonic"), style, 6);
            foreach (var (id, language, text) in Sentences)
            {
                clock.Restart();
                var audio = tts.Synthesize(text, language, default);
                Log($"tts {style} {id}: {clock.ElapsedMilliseconds} ms for {audio.Length / (double)tts.SampleRate:F1} s of audio");
                Save(Path.Combine(samples, $"tts-{style}-{id}.wav"), audio, tts.SampleRate);
                clips.Add((style, id, language, text, To16k(audio, tts.SampleRate)));
            }
            foreach (var (id, text) in new[] { ("wake1", "Hey Fuse."), ("wake2", "Hey Fuse, make this blue."), ("not1", "The view from here is beautiful."), ("not2", "Hey, did you see that?") })
                Save(Path.Combine(samples, $"tts-{style}-{id}.wav"), tts.Synthesize(text, "en", default), tts.SampleRate);
        }
        foreach (var name in new[] { "David", "Zira" })
            foreach (var (id, language, text) in Sentences.Where(s => s.Language == "en"))
                clips.Add((name, id, language, text, Load(Path.Combine(samples, $"sapi-{name}-{id}.wav"))));

        // Speech to text through the same calls the app uses.
        foreach (var language in new[] { UiLanguage.Vietnamese, UiLanguage.English })
        {
            await voice.DisableAsync();
            await voice.EnableAsync(language);
            var code = language == UiLanguage.Vietnamese ? "vi" : "en";
            foreach (var noise in new[] { 0f, 10f })
            {
                int errors = 0, words = 0;
                var times = new List<long>();
                foreach (var clip in clips.Where(c => c.Language == code))
                {
                    var audio = noise == 0 ? clip.Audio : AddNoise(clip.Audio, noise);
                    await voice.StartListeningAsync();
                    microphone.Feed(audio, silenceFrames: 10);
                    clock.Restart();
                    var heard = await voice.StopListeningAsync();
                    times.Add(clock.ElapsedMilliseconds);
                    var (wrong, total) = WordErrors(clip.Text, heard);
                    errors += wrong;
                    words += total;
                    if (wrong > 0) Log($"  {clip.Source} {clip.Id} snr={noise}: \"{heard}\" ({wrong}/{total})");
                }
                Log($"stt {code} {(noise == 0 ? "clean" : "10 dB noise")}: word errors {errors}/{words} = {100.0 * errors / words:F1}%, " +
                    $"latency mean {times.Average():F0} ms, max {times.Max()} ms");
            }
        }
        Log($"private MB after recognition={Memory()}");

        // Silence must not turn into invented text.
        await voice.StartListeningAsync();
        microphone.Feed([], silenceFrames: 100);
        Assert.Equal("", await voice.StopListeningAsync());

        // Wake phrase.
        var woke = 0;
        voice.WakeWordHeard += () => Interlocked.Increment(ref woke);
        int hits = 0, positives = 0, falseAlarms = 0, negatives = 0;
        foreach (var file in Directory.GetFiles(samples, "*.wav").Order())
        {
            var positive = file.Contains("-wake");
            if (!positive && !file.Contains("-not") && !file.Contains("-en") && !file.Contains("-vi")) continue;
            var before = woke;
            clock.Restart();
            microphone.Feed(Load(file), silenceFrames: 40);
            while (woke == before && clock.ElapsedMilliseconds < 2500) await Task.Delay(20);
            var fired = woke > before;
            // Outlast the carry-over, which would otherwise swallow the start of the next clip.
            microphone.Feed([], silenceFrames: 80);
            if (positive)
            {
                positives++;
                if (fired) hits++;
                Log($"  wake {Path.GetFileName(file)}: {(fired ? $"heard after {clock.ElapsedMilliseconds} ms" : "MISSED")}");
            }
            else
            {
                negatives++;
                if (fired) falseAlarms++;
            }
        }
        Log($"wake phrase: {hits}/{positives} heard, {falseAlarms}/{negatives} false alarms");

        // "Hey Fuse, do X" in one breath: what follows the phrase is kept, the phrase is not.
        static string[] Clip(string folder, string name) => [Path.Combine(folder, name + ".wav")];
        foreach (var (name, parts) in new[]
        {
            ("David wake+command", Clip(samples, "sapi-David-wake2")),
            ("Zira wake+command", Clip(samples, "sapi-Zira-wake2")),
            ("David wake alone", Clip(samples, "sapi-David-wake1")),
            ("Zira wake alone", Clip(samples, "sapi-Zira-wake1")),
        })
        {
            var before = woke;
            microphone.Feed(Load(parts[0]), silenceFrames: 20);
            clock.Restart();
            while (woke == before && clock.ElapsedMilliseconds < 5000) await Task.Delay(20);
            Assert.True(woke > before, name);
            await voice.StartListeningAsync();
            var heard = await voice.StopListeningAsync();
            Log($"one breath {name}: \"{heard}\"");
            if (name.EndsWith("alone")) Assert.Equal("", heard);
            else Assert.Contains("blue", heard);
            Assert.DoesNotContain("Fuse", heard);
            microphone.Feed([], silenceFrames: 40);
        }

        {
            await voice.DisableAsync();
            await voice.EnableAsync(UiLanguage.Vietnamese);
            var before = woke;
            static float[] Trim(float[] a) => a[Array.FindIndex(a, x => Math.Abs(x) > 0.02f)..(Array.FindLastIndex(a, x => Math.Abs(x) > 0.02f) + 1)];
            microphone.Feed([.. Trim(Load(Path.Combine(samples, "sapi-David-wake1.wav"))), .. Trim(Load(Path.Combine(samples, "tts-F1-vi2.wav")))], silenceFrames: 20);
            clock.Restart();
            while (woke == before && clock.ElapsedMilliseconds < 5000) await Task.Delay(20);
            Assert.True(woke > before, "Vietnamese one breath");
            await voice.StartListeningAsync();
            var heard = await voice.StopListeningAsync();
            Log($"one breath David wake + Vietnamese: \"{heard}\"");
            Assert.Contains("quán", heard);
            Assert.DoesNotContain("Fuse", heard);
        }

        // Speaking, then holding the key stops it.
        clock.Restart();
        var first = voice.SpeakAsync("Here are three ideas. Make the title larger. Remove one picture.");
        await speaker.Started.Task;
        Log($"speak: first audio after {clock.ElapsedMilliseconds} ms");
        await first;
        Assert.Equal(3, speaker.Played.Count);
        speaker.Played.Clear();
        speaker.Hold = true;
        var speaking = voice.SpeakAsync("This sentence is interrupted. This one is never heard.");
        while (speaker.Played.Count == 0) await Task.Delay(10);
        clock.Restart();
        await voice.StartListeningAsync();
        await speaking;
        Log($"holding the key stopped speech in {clock.ElapsedMilliseconds} ms");
        Assert.Single(speaker.Played);

        // Turning voice off in the middle of speech must be safe.
        await voice.StopListeningAsync();
        speaking = voice.SpeakAsync("Turning voice off now. Another sentence.");
        await voice.DisableAsync();
        await speaking;
        process.Refresh();
        Log($"private MB after disable={Memory()}, peak working set MB={process.PeakWorkingSet64 / 1024 / 1024}");
    }

    [ModelFact]
    public async Task TurningVoiceOffInTheMiddleOfARealRecognitionIsSafe()
    {
        var folder = ModelFactAttribute.Folder!;
        var microphone = new FileMicrophone();
        await using var voice = new LocalVoice(new ModelStore(folder, Models.All), null, () => microphone, new SilentSpeaker());
        await voice.EnableAsync(UiLanguage.English);
        await voice.StartListeningAsync();
        microphone.Feed(Load(Path.Combine(folder, "samples", "sapi-David-en1.wav")), silenceFrames: 10);
        var stop = voice.StopListeningAsync();
        await Task.Delay(300);
        var clock = Stopwatch.StartNew();
        await voice.DisableAsync();
        output.WriteLine($"disable during recognition took {clock.ElapsedMilliseconds} ms");
        try
        {
            Assert.NotNull(await stop);
        }
        catch (OperationCanceledException)
        {
        }
        await Assert.ThrowsAsync<VoiceException>(() => voice.StartListeningAsync());
    }

    private static void Save(string path, float[] audio, int rate)
    {
        using var writer = new WaveFileWriter(path, new WaveFormat(rate, 16, 1));
        writer.WriteSamples(audio, 0, audio.Length);
    }

    private static float[] Load(string path)
    {
        using var reader = new WaveFileReader(path);
        var audio = new List<float>();
        while (reader.ReadNextSampleFrame() is { } frame) audio.Add(frame[0]);
        return To16k([.. audio], reader.WaveFormat.SampleRate);
    }

    /// <summary>Windowed-sinc resampling, so downsampled speech is not aliased.</summary>
    private static float[] To16k(float[] audio, int rate)
    {
        if (rate == 16000) return audio;
        var step = rate / 16000.0;
        const int half = 24;
        var result = new float[(int)(audio.Length / step)];
        for (var i = 0; i < result.Length; i++)
        {
            var centre = i * step;
            double sum = 0, weight = 0;
            for (var j = (int)centre - half; j <= (int)centre + half; j++)
            {
                if (j < 0 || j >= audio.Length) continue;
                var x = (j - centre) / step;
                var w = (x == 0 ? 1 : Math.Sin(Math.PI * x) / (Math.PI * x)) * (0.54 + 0.46 * Math.Cos(Math.PI * (j - centre) / (half + 1)));
                sum += audio[j] * w;
                weight += w;
            }
            result[i] = (float)(sum / weight);
        }
        return result;
    }

    private static float[] AddNoise(float[] audio, float snrDb)
    {
        var random = new Random(1);
        var amplitude = SpeechGate.Level(audio) / Math.Pow(10, snrDb / 20) * Math.Sqrt(3);
        return audio.Select(s => (float)(s + (random.NextDouble() * 2 - 1) * amplitude)).ToArray();
    }

    private static (int Errors, int Words) WordErrors(string expected, string heard)
    {
        static string[] Words(string text) => new string(text.Normalize().ToLower(CultureInfo.InvariantCulture)
                .Select(c => char.IsLetterOrDigit(c) ? c : ' ').ToArray())
            .Replace("colour", "color").Split(' ', StringSplitOptions.RemoveEmptyEntries);

        var a = Words(expected);
        var b = Words(heard);
        var row = Enumerable.Range(0, b.Length + 1).ToArray();
        for (var i = 1; i <= a.Length; i++)
        {
            var diagonal = row[0];
            row[0] = i;
            for (var j = 1; j <= b.Length; j++)
            {
                var above = row[j];
                row[j] = Math.Min(Math.Min(row[j] + 1, row[j - 1] + 1), diagonal + (a[i - 1] == b[j - 1] ? 0 : 1));
                diagonal = above;
            }
        }
        return (row[b.Length], a.Length);
    }
}

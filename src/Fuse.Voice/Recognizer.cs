using System.Text;
using System.Text.RegularExpressions;
using Whisper.net;

namespace Fuse.Voice;

internal interface IRecognizer : IDisposable
{
    Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null);
}

/// <summary>One Whisper model. Calls are serialized; input is 16 kHz mono.</summary>
internal sealed partial class Recognizer : IRecognizer
{
    private readonly WhisperFactory _factory;
    private readonly SemaphoreSlim _gate = new(1, 1);
    private readonly int _threads;

    public Recognizer(string modelPath, int threads)
    {
        _factory = WhisperFactory.FromPath(modelPath);
        // The model loads lazily; fail at enable time rather than at the first sentence.
        using var probe = _factory.CreateBuilder().WithLanguage("en").Build();
        _threads = threads;
    }

    /// <summary>The audio encoder length for a clip. Whisper always encodes 30 s unless told otherwise.</summary>
    internal static int ContextFor(int samples) => Math.Clamp(samples / WinMicrophone.Rate * 50 + 256, 768, 1500);

    public async Task<string> TranscribeAsync(float[] samples, string language, CancellationToken ct, string? prompt = null)
    {
        await _gate.WaitAsync(ct);
        try
        {
            var builder = _factory.CreateBuilder()
                .WithLanguage(language).WithThreads(_threads).WithAudioContextSize(ContextFor(samples.Length));
            if (prompt is not null) builder.WithPrompt(prompt);
            await using var processor = builder.Build();
            // Whisper needs at least a second of audio.
            var minimum = WinMicrophone.Rate * 11 / 10;
            var input = samples;
            if (samples.Length < minimum)
            {
                input = new float[minimum];
                samples.CopyTo(input, 0);
            }
            var text = new StringBuilder();
            await foreach (var segment in processor.ProcessAsync(input, ct)) text.Append(segment.Text);
            return Annotations().Replace(text.ToString(), "").Trim().Normalize();
        }
        finally
        {
            _gate.Release();
        }
    }

    /// <summary>Waits for a running transcription before freeing the model.</summary>
    public void Dispose()
    {
        _gate.Wait();
        _factory.Dispose();
    }

    [GeneratedRegex(@"\[[^\]]*\]|\([^)]*\)|♪")]
    private static partial Regex Annotations();
}

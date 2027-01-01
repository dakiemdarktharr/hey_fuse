// Adapted from csharp/Helper.cs in https://github.com/supertone-inc/supertonic
// Copyright (c) 2025 Supertone Inc. MIT License. The model weights are OpenRAIL-M and are not part of this repository.
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.ML.OnnxRuntime;
using Microsoft.ML.OnnxRuntime.Tensors;

namespace Fuse.Voice;

internal interface ISynthesizer : IDisposable
{
    int SampleRate { get; }
    float[] Synthesize(string chunk, string language, CancellationToken ct, int steps = 8, float speed = 1.05f);
}

/// <summary>Text to speech on the CPU. Handles Vietnamese and English with one set of weights.</summary>
internal sealed partial class Supertonic : ISynthesizer
{
    private readonly InferenceSession _duration, _encoder, _estimator, _vocoder;
    private readonly long[] _indexer;
    private readonly DenseTensor<float> _styleTtl, _styleDp;
    private readonly int _chunkSize, _latentDim;

    public int SampleRate { get; }

    public Supertonic(string folder, string voice, int threads)
    {
        using var options = new SessionOptions { IntraOpNumThreads = threads };
        InferenceSession Load(string name) => new(Path.Combine(folder, "onnx", name), options);

        using var config = JsonDocument.Parse(File.ReadAllText(Path.Combine(folder, "onnx", "tts.json")));
        var ae = config.RootElement.GetProperty("ae");
        var ttl = config.RootElement.GetProperty("ttl");
        SampleRate = ae.GetProperty("sample_rate").GetInt32();
        var compress = ttl.GetProperty("chunk_compress_factor").GetInt32();
        _chunkSize = ae.GetProperty("base_chunk_size").GetInt32() * compress;
        _latentDim = ttl.GetProperty("latent_dim").GetInt32() * compress;
        _indexer = JsonSerializer.Deserialize<long[]>(File.ReadAllText(Path.Combine(folder, "onnx", "unicode_indexer.json")))!;

        using var style = JsonDocument.Parse(File.ReadAllText(Path.Combine(folder, "voice_styles", voice + ".json")));
        _styleTtl = ReadStyle(style.RootElement.GetProperty("style_ttl"));
        _styleDp = ReadStyle(style.RootElement.GetProperty("style_dp"));

        _duration = Load("duration_predictor.onnx");
        _encoder = Load("text_encoder.onnx");
        _estimator = Load("vector_estimator.onnx");
        _vocoder = Load("vocoder.onnx");
    }

    private static DenseTensor<float> ReadStyle(JsonElement element)
    {
        var dims = element.GetProperty("dims").EnumerateArray().Select(d => d.GetInt32()).ToArray();
        var data = element.GetProperty("data").EnumerateArray()
            .SelectMany(b => b.EnumerateArray()).SelectMany(r => r.EnumerateArray()).Select(v => v.GetSingle()).ToArray();
        return new(data, dims);
    }

    /// <summary>Synthesizes one chunk from <see cref="Split"/>. Returns mono samples at <see cref="SampleRate"/>.</summary>
    public float[] Synthesize(string chunk, string language, CancellationToken ct, int steps = 8, float speed = 1.05f)
    {
        var tagged = $"<{language}>{Clean(chunk)}</{language}>";
        var ids = tagged.Select(c => c < _indexer.Length ? _indexer[c] : -1).Where(i => i >= 0).ToArray();
        var text = new DenseTensor<long>(ids, [1, ids.Length]);
        var mask = Ones(1, 1, ids.Length);

        using var predicted = _duration.Run([
            NamedOnnxValue.CreateFromTensor("text_ids", text),
            NamedOnnxValue.CreateFromTensor("style_dp", _styleDp),
            NamedOnnxValue.CreateFromTensor("text_mask", mask)]);
        var samples = (int)(predicted.First().AsTensor<float>().First() / speed * SampleRate);

        using var encoded = _encoder.Run([
            NamedOnnxValue.CreateFromTensor("text_ids", text),
            NamedOnnxValue.CreateFromTensor("style_ttl", _styleTtl),
            NamedOnnxValue.CreateFromTensor("text_mask", mask)]);
        var embedding = encoded.First().AsTensor<float>();

        var length = Math.Max(1, (samples + _chunkSize - 1) / _chunkSize);
        var latent = new DenseTensor<float>(Noise(_latentDim * length), [1, _latentDim, length]);
        var latentMask = Ones(1, 1, length);

        for (var step = 0; step < steps; step++)
        {
            ct.ThrowIfCancellationRequested();
            using var output = _estimator.Run([
                NamedOnnxValue.CreateFromTensor("noisy_latent", latent),
                NamedOnnxValue.CreateFromTensor("text_emb", embedding),
                NamedOnnxValue.CreateFromTensor("style_ttl", _styleTtl),
                NamedOnnxValue.CreateFromTensor("text_mask", mask),
                NamedOnnxValue.CreateFromTensor("latent_mask", latentMask),
                NamedOnnxValue.CreateFromTensor("total_step", new DenseTensor<float>(new float[] { steps }, [1])),
                NamedOnnxValue.CreateFromTensor("current_step", new DenseTensor<float>(new float[] { step }, [1]))]);
            latent = output.First().AsTensor<float>().ToDenseTensor();
        }

        ct.ThrowIfCancellationRequested();
        using var wave = _vocoder.Run([NamedOnnxValue.CreateFromTensor("latent", latent)]);
        var audio = wave.First().AsTensor<float>().ToArray();
        return audio.Length > samples ? audio[..samples] : audio;
    }

    private static DenseTensor<float> Ones(params int[] dims)
    {
        var tensor = new DenseTensor<float>(dims);
        tensor.Fill(1);
        return tensor;
    }

    private static float[] Noise(int count)
    {
        var values = new float[count];
        for (var i = 0; i < count; i++)
            values[i] = (float)(Math.Sqrt(-2 * Math.Log(1 - Random.Shared.NextDouble())) * Math.Cos(2 * Math.PI * Random.Shared.NextDouble()));
        return values;
    }

    /// <summary>Strips markdown and symbols that would be read aloud or are unknown to the model.</summary>
    internal static string Clean(string text)
    {
        text = Markdown().Replace(text.Normalize(NormalizationForm.FormKD), " ");
        text = text.Replace('–', '-').Replace('—', '-').Replace('‑', '-')
            .Replace('“', '"').Replace('”', '"').Replace('‘', '\'').Replace('’', '\'').Replace("@", " at ");
        text = Spaces().Replace(text, " ").Trim();
        return text.Length > 0 && !".!?;:,\"')".Contains(text[^1]) ? text + "." : text;
    }

    /// <summary>Sentence-sized chunks, so the first one plays while the rest is still being made.</summary>
    internal static IEnumerable<string> Split(string text, int limit = 200)
    {
        foreach (var sentence in Sentences().Split(text))
        {
            var rest = sentence.Trim();
            while (rest.Length > limit)
            {
                var cut = rest.LastIndexOfAny([',', ';', ' '], limit - 1);
                if (cut <= 0) cut = limit - 1;
                // Keep a surrogate pair together, even for a one-unit limit.
                if (char.IsSurrogatePair(rest, cut)) cut += cut == 0 ? 1 : -1;
                yield return rest[..(cut + 1)].Trim();
                rest = rest[(cut + 1)..].Trim();
            }
            if (rest.Any(char.IsLetterOrDigit)) yield return rest;
        }
    }

    [GeneratedRegex(@"[*_#`\[\]|<>\\→←♥☆♡©]|\p{Cs}|\p{So}")]
    private static partial Regex Markdown();

    [GeneratedRegex(@"\s+")]
    private static partial Regex Spaces();

    [GeneratedRegex(@"(?<=[.!?…])\s+|\n+")]
    private static partial Regex Sentences();

    public void Dispose()
    {
        _duration.Dispose();
        _encoder.Dispose();
        _estimator.Dispose();
        _vocoder.Dispose();
    }
}

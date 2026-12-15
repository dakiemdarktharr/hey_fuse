using System.Globalization;
using System.Text.RegularExpressions;

namespace Fuse.Voice;

/// <summary>Energy-based speech detection that follows the room's noise level.</summary>
internal sealed class SpeechGate
{
    /// <summary>Nothing quieter than this counts as speech, however quiet the room.</summary>
    public const float Floor = 0.012f;

    private float _noise = 0.003f;

    public static float Level(ReadOnlySpan<float> samples)
    {
        if (samples.Length == 0) return 0;
        var sum = 0f;
        foreach (var s in samples) sum += s * s;
        return MathF.Sqrt(sum / samples.Length);
    }

    public bool IsSpeech(float level)
    {
        var speech = level > Math.Max(Floor, _noise * 3);
        // The floor drops quickly and rises slowly, so speech does not become the floor.
        _noise = level < _noise ? level : _noise + (level - _noise) * (speech ? 0.001f : 0.05f);
        return speech;
    }
}

/// <summary>
/// Tells the user talking over Fuse from Fuse's own voice reaching the microphone. It learns how loud the
/// echo is during the first moments of playback, then needs a clearly louder signal for several frames.
/// </summary>
internal sealed class BargeIn
{
    private const int Learn = 15, Need = 6;
    private float _coupling;
    private int _seen, _loud;

    /// <param name="mic">Microphone level of one 30 ms frame.</param>
    /// <param name="playing">Highest level sent to the speaker over the last few hundred milliseconds.</param>
    public bool Heard(float mic, float playing)
    {
        if (_seen < Learn && playing > 0.01f)
        {
            _seen++;
            _coupling = Math.Max(_coupling, mic / playing);
            return false;
        }
        var expected = _coupling * playing;
        _loud = mic > Math.Max(0.03f, expected * 2) ? _loud + 1 : 0;
        return _loud >= Need;
    }
}

internal static class WakePhrase
{
    // Spellings the speech model produces for "Hey Fuse".
    private static readonly string[] Greetings = ["hey", "hay", "hi", "hei", "he"];
    private static readonly string[] Names = ["fuse", "fuze", "fuse's", "fu's", "fus", "fused", "fuz", "fuss", "fews", "fius", "phuse", "views"];

    public static bool Matches(string transcript) => Length(transcript) > 0;

    /// <summary>What was said after the wake phrase; empty when it was said alone.</summary>
    public static string Strip(string transcript)
    {
        while (Length(transcript) is var length and > 0)
            transcript = transcript[length..].TrimStart(' ', ',', '.', '!', '?', ';', ':', '-', '\u2026');
        return transcript;
    }

    /// <summary>Characters taken by a wake phrase at the start of the text, or 0.</summary>
    private static int Length(string transcript)
    {
        var words = Words.Matches(transcript);
        if (words.Count == 0) return 0;
        string Word(int i) => words[i].Value.ToLower(CultureInfo.InvariantCulture);
        if (Word(0) is "heyfuse" or "hayfuse" or "heyfews" or "heyfuze") return words[0].Index + words[0].Length;
        return words.Count > 1 && Greetings.Contains(Word(0)) && Names.Contains(Word(1)) ? words[1].Index + words[1].Length : 0;
    }

    private static readonly Regex Words = new(@"[\p{L}\p{M}']+", RegexOptions.Compiled);
}

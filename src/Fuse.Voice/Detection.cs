using System.Globalization;
using System.Text;

namespace Fuse.Voice;

/// <summary>Energy-based speech detection that follows the room's noise level.</summary>
internal sealed class SpeechGate
{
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
        var speech = level > Math.Max(0.012f, _noise * 3);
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

    public static bool Matches(string transcript)
    {
        var letters = new StringBuilder();
        foreach (var c in transcript.ToLower(CultureInfo.InvariantCulture))
            letters.Append(char.IsLetter(c) || c == '\'' ? c : ' ');
        var words = letters.ToString().Split(' ', StringSplitOptions.RemoveEmptyEntries);
        if (words.Length == 0) return false;
        if (words[0] is "heyfuse" or "hayfuse") return true;
        return words.Length > 1 && Greetings.Contains(words[0]) && Names.Contains(words[1]);
    }
}

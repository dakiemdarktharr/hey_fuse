using System.IO;
using System.Reflection;

namespace Fuse.Overlay.Sounds;

/// <summary>The nine sounds Fuse has. Their files are <c>Sounds/&lt;name&gt;.wav</c>, named as in <see cref="SoundFiles.Name"/>.</summary>
internal enum SoundId { IslandPeek, IslandOpen, IslandExpand, IslandClose, SummonHold, MenuKey, AnalyzeDone, ChatSend, ChatReply }

/// <summary>Everything that happens on screen that could make a sound. Most of it stays silent, by the user's choice.</summary>
internal enum UiMoment
{
    /// <summary>The pointer enters the island and "Ask Fuse" shows.</summary>
    IslandHovered,
    /// <summary>The pointer leaves the island.</summary>
    IslandLeft,
    /// <summary>The island opens into the menu.</summary>
    MenuOpened,
    /// <summary>The island grows into the review.</summary>
    ReviewOpened,
    /// <summary>The island takes the shape of any other panel: the wait, an answer, a guide step, done, hello.</summary>
    PanelOpened,
    /// <summary>A panel on the island changes size.</summary>
    PanelResized,
    /// <summary>The island shrinks back to rest.</summary>
    IslandClosed,
    /// <summary>Enough keys are held and the pointer lights up.</summary>
    KeysHeld,
    /// <summary>A keycap or any button is pressed.</summary>
    ButtonPressed,
    /// <summary>A review result arrives.</summary>
    ReviewArrived,
    /// <summary>The words of an answer arrive.</summary>
    AnswerArrived,
    /// <summary>The user sends an objection to the review.</summary>
    ObjectionSent,
    /// <summary>Fuse answers an objection.</summary>
    ObjectionAnswered,
    /// <summary>The brush paints a guide step's target.</summary>
    StepPainted,
    /// <summary>Marks are drawn on the screen.</summary>
    MarksShown,
    /// <summary>Something failed and the user is told.</summary>
    ErrorShown,
}

internal static class SoundFiles
{
    public static string Name(SoundId id) => id switch
    {
        SoundId.IslandPeek => "island_peek",
        SoundId.IslandOpen => "island_open",
        SoundId.IslandExpand => "island_expand",
        SoundId.IslandClose => "island_close",
        SoundId.SummonHold => "summon_hold",
        SoundId.MenuKey => "menu_key",
        SoundId.AnalyzeDone => "analyze_done",
        SoundId.ChatSend => "chat_send",
        SoundId.ChatReply => "chat_reply",
        _ => throw new ArgumentOutOfRangeException(nameof(id), id, null),
    };

    /// <summary>Which sound a moment makes. Null: it is silent.</summary>
    public static SoundId? For(UiMoment moment) => moment switch
    {
        UiMoment.IslandHovered => SoundId.IslandPeek,
        UiMoment.MenuOpened => SoundId.IslandOpen,
        UiMoment.ReviewOpened => SoundId.IslandExpand,
        UiMoment.IslandClosed => SoundId.IslandClose,
        UiMoment.KeysHeld => SoundId.SummonHold,
        UiMoment.ButtonPressed => SoundId.MenuKey,
        UiMoment.ReviewArrived => SoundId.AnalyzeDone,
        UiMoment.ObjectionSent => SoundId.ChatSend,
        UiMoment.ObjectionAnswered => SoundId.ChatReply,
        _ => null,
    };
}

/// <summary>Plays a sound and returns at once; it never waits for the sound to finish.</summary>
internal interface ISoundPlayer
{
    void Play(SoundId id, double volume);
}

/// <summary>Makes no sound. Only for an overlay drawn off screen, as in tests and the demo sheets.</summary>
internal sealed class NoSound : ISoundPlayer
{
    public void Play(SoundId id, double volume) { }
}

/// <summary>Whether Fuse makes sounds, and how loud, 0 to 1.</summary>
internal readonly record struct SoundSettings(bool On, double Volume);

/// <summary>Turns what happens on screen into sounds, as the user set them.</summary>
internal sealed class Sounds(ISoundPlayer player, Func<SoundSettings> settings)
{
    public void Play(UiMoment moment)
    {
        if (SoundFiles.For(moment) is not { } id) return;
        var (on, volume) = settings();
        if (!on || volume <= 0) return;
        player.Play(id, Math.Clamp(volume, 0, 1));
    }
}

/// <summary>
/// The nine WAV files built into Fuse, played through Windows Media without blocking. Sounds overlap, as when a review arrives
/// and the island grows into it a moment later; each new one does not cut the last.
/// Each is checked when Fuse starts: a missing or unreadable one is named in <see cref="Problems"/>, never skipped quietly.
/// </summary>
internal sealed class WavPlayer : ISoundPlayer
{
    private readonly Dictionary<SoundId, Uri> _files = [];
    private readonly HashSet<System.Windows.Media.MediaPlayer> _playing = [];

    /// <param name="open">Finds a sound's file by name; null when it is not there. The built-in files by default.</param>
    /// <param name="folder">Where the checked files are put for Windows Media to play; a folder under the user's temp folder by default.</param>
    public WavPlayer(Func<string, Stream?>? open = null, string? folder = null)
    {
        open ??= name => Assembly.GetExecutingAssembly().GetManifestResourceStream($"sound.{name}.wav");
        folder ??= Path.Combine(Path.GetTempPath(), "Fuse", "sounds");
        var problems = new List<string>();
        foreach (var id in Enum.GetValues<SoundId>())
        {
            var name = SoundFiles.Name(id);
            try
            {
                using var stream = open(name);
                if (stream is null)
                {
                    problems.Add($"{name}.wav is missing");
                    continue;
                }
                using var bytes = new MemoryStream();
                stream.CopyTo(bytes);
                bytes.Position = 0;
                Pcm.Read(bytes);
                Directory.CreateDirectory(folder);
                var path = Path.Combine(folder, name + ".wav");
                File.WriteAllBytes(path, bytes.ToArray());
                _files[id] = new Uri(path);
            }
            catch (InvalidDataException e)
            {
                problems.Add($"{name}.wav cannot be read: {e.Message}");
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                problems.Add($"{name}.wav cannot be put in {folder}: {e.Message}");
            }
        }
        Problems = problems;
    }

    public IReadOnlyList<string> Problems { get; }

    /// <summary>Windows Media could not play a sound; said in the log.</summary>
    public event Action<string>? Failed;

    public void Play(SoundId id, double volume)
    {
        if (!_files.TryGetValue(id, out var file) || volume <= 0) return;
        var player = new System.Windows.Media.MediaPlayer { Volume = Math.Clamp(volume, 0, 1) };
        // Held until it has played, or it could be collected mid-sound.
        _playing.Add(player);
        void Done()
        {
            player.Close();
            _playing.Remove(player);
        }
        player.MediaEnded += (_, _) => Done();
        player.MediaFailed += (_, e) =>
        {
            Done();
            Failed?.Invoke($"{SoundFiles.Name(id)}.wav did not play: {e.ErrorException.Message}");
        };
        player.Open(file);
        player.Play();
    }

    /// <summary>16-bit PCM samples and the format they came in.</summary>
    internal sealed record Pcm(byte[] Format, short[] Samples)
    {
        public static Pcm Read(Stream stream)
        {
            using var reader = new BinaryReader(stream);
            if (stream.Length < 12 || new string(reader.ReadChars(4)) != "RIFF") throw new InvalidDataException("it is not a WAV file");
            reader.ReadInt32();
            if (new string(reader.ReadChars(4)) != "WAVE") throw new InvalidDataException("it is not a WAV file");
            byte[]? format = null;
            while (stream.Position + 8 <= stream.Length)
            {
                var chunk = new string(reader.ReadChars(4));
                var size = reader.ReadInt32();
                if (size < 0 || stream.Position + size > stream.Length) throw new InvalidDataException($"its {chunk.Trim()} part is cut short");
                if (chunk == "fmt ")
                {
                    format = reader.ReadBytes(size);
                    if (BitConverter.ToInt16(format, 0) != 1 || BitConverter.ToInt16(format, 14) != 16) throw new InvalidDataException("it is not 16-bit PCM");
                }
                else if (chunk == "data")
                {
                    if (format is null) throw new InvalidDataException("its sound comes before its format");
                    var samples = new short[size / 2];
                    for (var i = 0; i < samples.Length; i++) samples[i] = reader.ReadInt16();
                    return new(format, samples);
                }
                else stream.Position += size;
                if ((size & 1) == 1 && stream.Position < stream.Length) stream.Position++;
            }
            throw new InvalidDataException("it has no sound in it");
        }

        public byte[] Wav(double volume)
        {
            using var memory = new MemoryStream();
            using var writer = new BinaryWriter(memory);
            writer.Write("RIFF"u8);
            writer.Write(4 + 8 + Format.Length + 8 + Samples.Length * 2);
            writer.Write("WAVE"u8);
            writer.Write("fmt "u8);
            writer.Write(Format.Length);
            writer.Write(Format);
            writer.Write("data"u8);
            writer.Write(Samples.Length * 2);
            foreach (var sample in Samples) writer.Write((short)Math.Round(sample * volume));
            writer.Flush();
            return memory.ToArray();
        }
    }
}

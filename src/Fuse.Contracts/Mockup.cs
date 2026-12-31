namespace Fuse.Contracts;

/// <summary>What an element of a rebuilt screen is, so the editor draws and moves it the right way.</summary>
public enum MockupKind { Box, Title, Text, Button, Input, Image, Icon, Line }

/// <summary>A short entrance animation the user can give an element and play back in the editor.</summary>
public enum MockupMotion { None, Fade, SlideUp, SlideLeft, Scale, Pop }

/// <summary>One element of a rebuilt screen.</summary>
/// <param name="Id">Stable within one mockup and kept by a revision, so the editor can follow each element across changes.</param>
/// <param name="Bounds">In image pixels of the mockup's source picture, the top-left at 0, 0.</param>
/// <param name="Text">What it says, for titles, text, buttons and inputs.</param>
/// <param name="FillHex">Background such as "#1F6FEB", or null for none.</param>
/// <param name="TextHex">Text colour, or null for the editor's choice.</param>
/// <param name="FontSize">In image pixels; 0 when the element has no text.</param>
/// <param name="CornerRadius">In image pixels.</param>
/// <param name="Bold">Whether the text looks bold.</param>
/// <param name="UsesSourcePixels">For images, icons and logos: the editor shows that part of the source picture instead of drawing it, so real graphics stay as they are. A revision that moves the element keeps the pixels; one that changes the element's look sets it to false and describes it with <paramref name="Text"/>.</param>
/// <param name="Z">Drawing order, higher on top.</param>
public sealed record MockupElement(
    string Id, MockupKind Kind, PixelRect Bounds, string? Text = null, string? FillHex = null, string? TextHex = null,
    double FontSize = 0, double CornerRadius = 0, bool Bold = false, bool UsesSourcePixels = false, int Z = 0,
    MockupMotion Motion = MockupMotion.None)
{
    /// <summary>Degrees it is turned around its middle, clockwise. <see cref="Bounds"/> is its box before turning. Only in a live page.</summary>
    public double Angle { get; init; }
    /// <summary>What it does on the live page, such as "button", "link" or "field"; null for what is only looked at.</summary>
    public string? Control { get; init; }
}

/// <summary>Things the user put side by side, or one under another, in one step.</summary>
/// <param name="Was">Where each of them was before, so switching back brings back the very layout it had.</param>
public sealed record MockupArrangement(IReadOnlyList<string> Ids, bool IsColumn, IReadOnlyList<PixelRect> Was)
{
    /// <summary>The things of the row or column, each made of one or more of <see cref="Ids"/>, such as a picture with its words under it.</summary>
    public IReadOnlyList<IReadOnlyList<string>> Groups { get; init; } = [];
    /// <summary>Where each of them was put, as if what it lies on had never moved. Anywhere else, the user moved it there afterwards.</summary>
    public IReadOnlyList<PixelPoint> Put { get; init; } = [];
}

/// <summary>What the user wrote about a spot of a live page.</summary>
/// <param name="Area">In image pixels; null for a note about the whole page.</param>
/// <param name="Pictures">Pictures they added as an example, as file paths.</param>
public sealed record MockupNote(string Text, PixelRect? Area, IReadOnlyList<string> Pictures)
{
    /// <summary>The line they drew round the spot, in image pixels, so the copied picture shows it as they drew it.</summary>
    public IReadOnlyList<PixelPoint> Loop { get; init; } = [];
}

/// <summary>An editable copy of what Fuse saw: the user moves, resizes and retypes elements, and asks Fuse to change them.</summary>
/// <param name="Source">The picture it was rebuilt from; element bounds are in its image pixels.</param>
/// <param name="Brand">What makes the design theirs and must survive changes, in English, such as "Logo xanh #1F6FEB, góc bo 12 px".</param>
public sealed record Mockup(Screenshot Source, string BackgroundHex, IReadOnlyList<MockupElement> Elements, IReadOnlyList<string> Brand)
{
    /// <summary>
    /// The page itself, taken apart without any AI: every element shows its own source pixels over the source picture, and
    /// <see cref="MockupElement.FillHex"/> and <see cref="MockupElement.TextHex"/> are the colours measured there.
    /// </summary>
    public bool IsLive { get; init; }
    /// <summary>
    /// The title of the window a live page was in, to tell it from another document that looks alike. Kept in memory with the page's own
    /// picture for as long as that is; never in a brief, the log or the usage stats.
    /// </summary>
    public string? WindowTitle { get; init; }
    public IReadOnlyList<MockupArrangement> Arranged { get; init; } = [];
    public IReadOnlyList<MockupNote> Notes { get; init; } = [];
}

/// <summary>What the user asked to change in the editor.</summary>
/// <param name="Current">The mockup as it is now, after the user's own moves.</param>
/// <param name="CurrentPng">The editor's picture of <paramref name="Current"/>, the size of its source picture.</param>
/// <param name="Note">What they typed in the note box.</param>
/// <param name="Focus">The area they circled, in image pixels. A hint about where to look, never a crop: the brain still sees everything.</param>
/// <param name="FocusIds">Elements inside or touching the circled area.</param>
/// <param name="References">Pictures they pasted or dropped, as file paths, to take ideas from.</param>
public sealed record MockupRevision(
    Mockup Current, byte[] CurrentPng, string Note, PixelRect? Focus, IReadOnlyList<string> FocusIds, IReadOnlyList<string> References);

/// <param name="Summary">One or two sentences in English saying what changed and what was kept for the brand.</param>
public sealed record MockupChange(Mockup Result, string Summary);

/// <summary>Turns a picture into an editable mockup and changes it on request. Failures throw <see cref="MockupException"/>.</summary>
public interface IMockupBrain
{
    /// <param name="focus">The circled area in image pixels, if any: rebuild everything, but take most care there.</param>
    /// <param name="references">Pasted pictures: the first rebuild already follows them, keeping the brand.</param>
    Task<Mockup> RebuildAsync(Screenshot source, PixelRect? focus, string note, IReadOnlyList<string> references, CancellationToken ct = default);

    /// <param name="knownBrand">The project's brand as remembered from earlier work; the rebuild's <see cref="Mockup.Brand"/> starts from it.</param>
    Task<Mockup> RebuildAsync(Screenshot source, PixelRect? focus, string note, IReadOnlyList<string> references, IReadOnlyList<string> knownBrand, CancellationToken ct = default)
        => RebuildAsync(source, focus, note, references, ct);

    Task<MockupChange> ReviseAsync(MockupRevision revision, CancellationToken ct = default);
}

/// <summary>A rebuild or revision that failed, with a message written for the user.</summary>
public sealed class MockupException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

/// <summary>
/// For usage stats only: how one editor was used, as counts, raised once when it closes. Never what it showed or said.
/// </summary>
/// <param name="Copies">How often it was put on the clipboard. Not whether it was pasted, nor whether anything was changed after it.</param>
public sealed record MockupSession(int Moves, int Resizes, int Retypes, int MotionsSet, int Notes, int PinsDone, int Copies, TimeSpan Open);

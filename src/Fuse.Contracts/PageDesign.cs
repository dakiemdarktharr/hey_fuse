namespace Fuse.Contracts;

/// <param name="Request">What the page is for, as the user said it.</param>
/// <param name="Guidelines">What the user said about how it should be, such as "don't make it slop", oldest first.</param>
public sealed record PageBrief(string Request, IReadOnlyList<string> Guidelines);

public abstract record PageIdea
{
    /// <summary>What to look for on design sites. Comes first, so the sites can open while the layouts are drawn.</summary>
    public sealed record Search(string Query) : PageIdea;
    public sealed record Layout(LayoutIdea Idea) : PageIdea;
}

/// <summary>What the user chose to go by. Exactly one is set.</summary>
/// <param name="Layout">One of the layouts Fuse drew.</param>
/// <param name="Picture">A PNG: something the user pasted, or a part of a design site.</param>
/// <param name="IsTheirs">The user pasted the picture, so it is followed closely. A site's picture only gives the direction.</param>
public sealed record PageDirection(LayoutIdea? Layout, byte[]? Picture, bool IsTheirs);

/// <summary>A finished page as a drawing that design apps open as shapes and text.</summary>
/// <param name="Svg">Already checked: only shapes, text and plain attributes.</param>
/// <param name="Summary">One short line for the user: what it is, or what changed.</param>
public sealed record PageDesign(string Svg, int Width, int Height, string Summary);

/// <param name="CurrentPng">The current page, drawn by Fuse.</param>
/// <param name="Notes">What to change, oldest first.</param>
/// <param name="Circled">The part of the screen the user circled, where the first note belongs.</param>
/// <param name="Reference">What the page should be like, to compare with.</param>
/// <param name="AddFuse">Put Fuse's own mascot and name on the page; Fuse draws them itself where the page leaves room.</param>
public sealed record PageChange(PageBrief Brief, PageDesign Current, byte[] CurrentPng, IReadOnlyList<string> Notes, Screenshot? Circled = null, PageDirection? Reference = null, bool AddFuse = false);

/// <summary>Draws whole pages. Every method throws <see cref="PageDesignException"/> when Claude could not answer usefully.</summary>
public interface IPageDesigner
{
    IAsyncEnumerable<PageIdea> IdeasAsync(PageBrief brief, CancellationToken ct = default);
    Task<PageDesign> DrawAsync(PageBrief brief, PageDirection direction, CancellationToken ct = default);
    Task<PageDesign> ReviseAsync(PageChange change, CancellationToken ct = default);
}

/// <summary>A page could not be designed, with a message written for the user.</summary>
public sealed class PageDesignException(string userMessage, string detail, Exception? inner = null) : Exception(detail, inner)
{
    public string UserMessage { get; } = userMessage;
}

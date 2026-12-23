namespace Fuse.Contracts;

/// <param name="Request">What the page is for, as the user said it.</param>
/// <param name="Guidelines">What the user said about how it should be, such as "don't make it slop", oldest first.</param>
/// <param name="Open">A PNG of the window the user had in front, when the request is about it.</param>
public sealed record PageBrief(string Request, IReadOnlyList<string> Guidelines, byte[]? Open = null);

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
public sealed record PageDirection(LayoutIdea? Layout, byte[]? Picture, bool IsTheirs)
{
    /// <summary>The colours and the font they picked beside it, in their voice. What they left alone is not in here, and is Fuse's to choose.</summary>
    public IReadOnlyList<string> Wishes { get; init; } = [];
}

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

/// <summary>
/// The window with design ideas, three fifths of the screen wide and high: Fuse's own layouts, and design sites opened for what the user
/// is making. Safe to call from any thread.
/// </summary>
public interface IIdeasWindow
{
    /// <summary>Opens it empty, over the monitor at this place, or empties the one that is open.</summary>
    void Open(PixelPoint near);
    void AddLayout(LayoutIdea idea);
    /// <summary>Opens the design sites on these words.</summary>
    void Search(string query);
    /// <summary>No more layouts will come. Null when all went well.</summary>
    void EndLayouts(string? problem);
    void Close();
    /// <summary>Picks what lies in this part of the screen, as if the user had pasted a picture from there.</summary>
    void Pick(PixelRect region);
    /// <summary>Where it is on the screen, or null while it is closed: a loop drawn in there picks what is in it.</summary>
    PixelRect? Bounds { get; }

    /// <summary>The user picked a layout, the page they were looking at, or a picture of their own. The window has closed.</summary>
    event Action<PageDirection>? Chosen;
    /// <summary>The user closed it without choosing.</summary>
    event Action? Dismissed;
}

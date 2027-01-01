using System.Diagnostics;
using System.Runtime.InteropServices;
using Fuse.Contracts;

namespace Fuse.Pointing;

/// <param name="Window">0 for the app's topmost window.</param>
internal sealed record FoundControl(int Window, string Kind, string Name, PixelRect Bounds);

internal static class ControlKinds
{
    /// <summary>Control types that are things a person points at. Everything else is structure.</summary>
    private static readonly Dictionary<int, string> Names = new()
    {
        [50000] = "Button", [50002] = "CheckBox", [50003] = "ComboBox", [50004] = "Edit", [50005] = "Link", [50006] = "Image", [50007] = "ListItem",
        [50011] = "MenuItem", [50013] = "RadioButton", [50015] = "Slider", [50016] = "Spinner", [50019] = "Tab", [50020] = "Text", [50024] = "TreeItem",
        [50025] = "Custom", [50029] = "DataItem", [50031] = "SplitButton", [50035] = "HeaderItem",
    };

    public const int Document = 50030, Text = 50020;
    private static readonly HashSet<string> Leaves = ["Button", "CheckBox", "Link", "Image", "RadioButton", "Slider", "Text", "Edit"];

    public static string? Name(int type) => Names.GetValueOrDefault(type);
    public static bool IsReadOnly(string kind) => kind is "Text" or "Image" or "Custom";
    /// <summary>Parts inside these only repeat the control's name, so they are not worth a call to the app.</summary>
    public static bool IsLeaf(string? kind) => kind is not null && Leaves.Contains(kind);
}

/// <summary>
/// Walks an app's control tree level by level, one call per parent, so toolbars come before deep page content and stopping early keeps what was read.
/// <see cref="Run"/> blocks on the other app; <see cref="Snapshot"/> may be called at any time from another thread.
/// </summary>
internal sealed class TreeWalk(WindowStack stack, IReadOnlyList<TopWindow> windows, PixelRect monitor, bool hostsPage)
{
    private const int RetryMs = 40, MaxProblems = 5;
    /// <summary>Thinner parts are window edges and dividers, not something to point at.</summary>
    private const int MinSide = 6;
    /// <summary>Unnamed pictures smaller than this are mostly spacers and trackers.</summary>
    private const int PictureSide = 16;

    /// <param name="Label">Name of the nearest listed ancestor, whose text parts would repeat it.</param>
    /// <param name="Page">What is visible of the page or frame it is in, or that it is. Null outside a page.</param>
    /// <param name="IsAwaited">A page that may not be built yet when nothing is in it.</param>
    private readonly record struct Node(IUiaElement Element, int Window, PixelRect Visible, string? Label, PixelRect? Page, bool IsAwaited = false);

    private readonly Lock _gate = new();
    private readonly List<FoundControl> _controls = [];
    /// <summary>A browser window may be walked twice.</summary>
    private readonly HashSet<FoundControl> _seen = [];
    private readonly List<(string Kind, string Name)> _switchedOn = [];
    private readonly List<string> _problems = [];
    private bool _pageSeen;
    private (PixelRect Place, string? Url)? _page;
    /// <summary>A browser window may be walked twice.</summary>
    private readonly HashSet<PixelRect> _pictures = [];
    private readonly HashSet<(string Kind, PixelRect Bounds)> _unnamedControls = [];

    public (IReadOnlyList<FoundControl> Controls, IReadOnlyList<(string Kind, string Name)> SwitchedOn, string? Url, IReadOnlyList<string> Problems, WebPage? Page) Snapshot()
    {
        lock (_gate) return ([.. _controls], [.. _switchedOn], _page?.Url, [.. _problems], _page is { Place: { Width: > 0 } place }
            ? new(place, [.. _pictures]) { UnnamedControls = [.. _unnamedControls] } : null);
    }

    /// <param name="uia">Tests give a tree of their own.</param>
    public void Run(TimeSpan budget, CancellationToken stop, IUiAutomation? uia = null)
    {
        var clock = Stopwatch.StartNew();
        uia ??= Uia.Create(budget);
        var cache = uia.CreateCacheRequest();
        foreach (var property in (int[])[Uia.BoundingRectangle, Uia.ControlType, Uia.Name, Uia.IsOffscreen, Uia.IsSelected, Uia.ToggleState]) cache.AddProperty(property);
        var all = uia.ControlViewCondition;

        var queue = new Queue<Node>();
        void AddWindows()
        {
            for (var i = 0; i < windows.Count; i++)
            {
                var window = windows[i];
                if (Geometry.Intersect(window.Bounds, monitor) is not { } visible) continue;
                if (Try(() => uia.ElementFromHandleBuildCache(window.Handle, cache)) is { } root) queue.Enqueue(new(root, i, visible, null, null));
            }
        }

        // Chromium builds a page's tree only once something asks the page's own child window for it, and until then leaves the page out of the main window.
        var pages = hostsPage ? windows.SelectMany(w => Native.PageWindows(w.Handle)).Select(h => Try(() => uia.ElementFromHandleBuildCache(h, cache))).OfType<IUiaElement>().ToList() : [];
        AddWindows();
        var emptyPages = new List<Node>();

        while (!stop.IsCancellationRequested && clock.Elapsed < budget)
        {
            if (!queue.TryDequeue(out var node))
            {
                if (!_pageSeen && pages.Count > 0)
                {
                    if (pages.Any(p => Try(() => p.FindAllBuildCache(Uia.ScopeChildren, all, cache)) is { } ready && Try(() => ready.Length) > 0))
                    {
                        pages.Clear();
                        AddWindows();
                        continue;
                    }
                }
                else if (emptyPages.Count == 0) return;
                if (stop.WaitHandle.WaitOne(RetryMs)) return;
                foreach (var page in emptyPages) queue.Enqueue(page);
                emptyPages.Clear();
                continue;
            }
            var children = Try(() => node.Element.FindAllBuildCache(Uia.ScopeChildren, all, cache));
            var count = children is null ? 0 : Try(() => children.Length);
            if (count == 0 && node.IsAwaited) emptyPages.Add(node);
            for (var i = 0; i < count && !stop.IsCancellationRequested; i++)
            {
                var index = i;
                if (Try(() => children!.GetElement(index)) is { } child && Visit(child, node) is { } next) queue.Enqueue(next);
            }
        }
    }

    /// <summary>
    /// The part the user sees, or null for none. In a browser's page things hang out of their container, such as a menu below its bar, and the browser
    /// itself says what scrolling hides. A part that only sticks out is still cut, since the container may clip it.
    /// </summary>
    private PixelRect? Shown(PixelRect bounds, Node parent, bool isOffscreen) =>
        Geometry.Intersect(bounds, parent.Visible) ?? (hostsPage && parent.Page is { } page && !isOffscreen ? Geometry.Intersect(bounds, page) : null);

    /// <summary>The page the user works on: the largest, since a side panel is a page too, but never the developer tools around it.</summary>
    private static bool IsRather((PixelRect Place, string? Url) page, (PixelRect Place, string? Url) known) =>
        IsTools(page.Url) == IsTools(known.Url) ? page.Place.Area > known.Place.Area : IsTools(known.Url);

    private static bool IsTools(string? url) => url?.StartsWith("devtools:", StringComparison.OrdinalIgnoreCase) == true;

    /// <summary>Lists the element if it is a control, and returns it if its children should be read.</summary>
    private Node? Visit(IUiaElement element, Node parent)
    {
        var type = Try(() => element.CachedControlType);
        var bounds = Try(() => Native.ToPixelRect(element.CachedBoundingRectangle));
        var hasSize = bounds.Width > 0 && bounds.Height > 0;
        var isOffscreen = Try(() => element.CachedIsOffscreen) != 0;
        var shown = hasSize ? Shown(bounds, parent, isOffscreen) : null;
        // Some containers report no size although their children have one.
        if (hasSize && shown is null)
            // What flows over a box as tall as the window is still in view when the box itself has scrolled away.
            return hostsPage && parent.Page is { } around && bounds.Height * 2L >= around.Height && !ControlKinds.IsLeaf(ControlKinds.Name(type))
                ? new Node(element, parent.Window, around, parent.Label, around) : null;

        var isDocument = type == ControlKinds.Document;
        var page = isDocument ? shown ?? parent.Page ?? parent.Visible : parent.Page;
        var isTopPage = isDocument && parent.Page is null && hostsPage;
        if (isTopPage)
        {
            _pageSeen = true;
            (PixelRect, string?) found = (shown ?? default, ReadAddress(element));
            lock (_gate)
                if (_page is not { } known || IsRather(found, known)) _page = found;
        }

        var kind = ControlKinds.Name(type);
        var reportedName = Try(() => element.CachedName);
        var name = (reportedName ?? "").Trim();
        var label = parent.Label;
        if (kind is not null && name.Length > 0 && shown is { Width: >= MinSide, Height: >= MinSide } area && !isOffscreen)
        {
            var repeats = type == ControlKinds.Text && label is not null && label.Contains(name, StringComparison.CurrentCultureIgnoreCase);
            if (!repeats && stack.IsVisibleAt(windows[parent.Window], area.Center))
            {
                var isOn = Try(() => element.GetCachedPropertyValue(Uia.IsSelected)) is true || Try(() => element.GetCachedPropertyValue(Uia.ToggleState)) is 1;
                lock (_gate)
                {
                    var control = new FoundControl(parent.Window, kind, name, area);
                    if (_seen.Add(control)) _controls.Add(control);
                    // A browser's own selected tab says nothing about the tool used in the page.
                    if (isOn && (page is not null) == hostsPage) _switchedOn.Add((kind, name));
                }
            }
            label = name;
        }
        else if (kind == "Image" && page is not null && shown is { Width: >= PictureSide, Height: >= PictureSide } picture && !isOffscreen && stack.IsVisibleAt(windows[parent.Window], picture.Center))
        {
            lock (_gate) _pictures.Add(picture);
        }
        else if (page is not null && reportedName is not null && name.Length == 0 && !isOffscreen
            && kind is "Button" or "SplitButton" or "Link" or "Edit" or "ComboBox" or "Spinner" or "CheckBox" or "RadioButton" or "Slider" or "Tab" or "MenuItem"
            && shown is { Width: >= MinSide, Height: >= MinSide } blank && stack.IsVisibleAt(windows[parent.Window], blank.Center))
        {
            lock (_gate) _unnamedControls.Add((kind, blank));
        }
        return ControlKinds.IsLeaf(kind) ? null : new Node(element, parent.Window, shown ?? parent.Visible, label, page, isTopPage || isDocument && IsMostOf(shown, parent.Page));
    }

    /// <summary>A frame this large holds what the user works on. Smaller ones are often advertisements and trackers that stay empty.</summary>
    private static bool IsMostOf(PixelRect? frame, PixelRect? page) => frame?.Area * 2 >= page?.Area;

    private string? ReadAddress(IUiaElement page) => Try(() => page.GetCurrentPropertyValue(Uia.ValueValue)) as string;

    /// <summary>Controls come and go while they are read, so one that fails is skipped and reported instead of ending the read.</summary>
    private T? Try<T>(Func<T> call)
    {
        try
        {
            return call();
        }
        catch (Exception e) when (e is COMException or InvalidCastException or UnauthorizedAccessException or TimeoutException)
        {
            lock (_gate) if (_problems.Count < MaxProblems) _problems.Add($"{e.GetType().Name} 0x{e.HResult:X8} {e.Message}");
            return default;
        }
    }
}

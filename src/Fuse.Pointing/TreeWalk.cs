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
    private readonly record struct Node(IUiaElement Element, int Window, PixelRect Visible, string? Label, bool InPage);

    private readonly Lock _gate = new();
    private readonly List<FoundControl> _controls = [];
    /// <summary>A browser window may be walked twice.</summary>
    private readonly HashSet<FoundControl> _seen = [];
    private readonly List<(string Kind, string Name)> _switchedOn = [];
    private readonly List<string> _problems = [];
    private string? _url;
    private bool _pageSeen;
    private PixelRect? _page;
    /// <summary>A browser window may be walked twice.</summary>
    private readonly HashSet<PixelRect> _pictures = [];

    public (IReadOnlyList<FoundControl> Controls, IReadOnlyList<(string Kind, string Name)> SwitchedOn, string? Url, IReadOnlyList<string> Problems, WebPage? Page) Snapshot()
    {
        lock (_gate) return ([.. _controls], [.. _switchedOn], _url, [.. _problems], _page is { } page ? new(page, [.. _pictures]) : null);
    }

    public void Run(TimeSpan budget, CancellationToken stop)
    {
        var clock = Stopwatch.StartNew();
        var uia = Uia.Create(budget);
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
                if (Try(() => uia.ElementFromHandleBuildCache(window.Handle, cache)) is { } root) queue.Enqueue(new(root, i, visible, null, false));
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
            if (count == 0 && hostsPage && IsPage(node)) emptyPages.Add(node);
            for (var i = 0; i < count && !stop.IsCancellationRequested; i++)
            {
                var index = i;
                if (Try(() => children!.GetElement(index)) is { } child && Visit(child, node) is { } next) queue.Enqueue(next);
            }
        }
    }

    private bool IsPage(Node node) => Try(() => node.Element.CachedControlType) == ControlKinds.Document;

    /// <summary>Lists the element if it is a control, and returns it if its children should be read.</summary>
    private Node? Visit(IUiaElement element, Node parent)
    {
        var type = Try(() => element.CachedControlType);
        var bounds = Try(() => Native.ToPixelRect(element.CachedBoundingRectangle));
        var hasSize = bounds.Width > 0 && bounds.Height > 0;
        var shown = hasSize ? Geometry.Intersect(bounds, parent.Visible) : null;
        // Some containers report no size although their children have one.
        if (hasSize && shown is null) return null;

        var inPage = parent.InPage || type == ControlKinds.Document;
        if (type == ControlKinds.Document && !parent.InPage && hostsPage)
        {
            _pageSeen = true;
            ReadAddress(element);
            // A side panel is a page too; the one the user works on is the largest.
            if (shown is { } place)
                lock (_gate)
                    if (_page is not { } known || (long)place.Width * place.Height > (long)known.Width * known.Height) _page = place;
        }

        var kind = ControlKinds.Name(type);
        var name = (Try(() => element.CachedName) ?? "").Trim();
        var label = parent.Label;
        if (kind is not null && name.Length > 0 && shown is { Width: >= MinSide, Height: >= MinSide } area && Try(() => element.CachedIsOffscreen) == 0)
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
                    if (isOn && inPage == hostsPage) _switchedOn.Add((kind, name));
                }
            }
            label = name;
        }
        else if (kind == "Image" && inPage && shown is { Width: >= PictureSide, Height: >= PictureSide } picture && Try(() => element.CachedIsOffscreen) == 0 && stack.IsVisibleAt(windows[parent.Window], picture.Center))
        {
            lock (_gate) _pictures.Add(picture);
        }
        return ControlKinds.IsLeaf(kind) ? null : new Node(element, parent.Window, shown ?? parent.Visible, label, inPage);
    }

    private void ReadAddress(IUiaElement page)
    {
        if (Try(() => page.GetCurrentPropertyValue(Uia.ValueValue)) is string { Length: > 0 } url)
            lock (_gate) _url ??= url;
    }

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

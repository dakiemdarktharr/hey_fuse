using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Windows.Threading;
using Fuse.Contracts;
using Fuse.Pointing;

// Measurements that need a real desktop. Sample windows open behind the user's, without taking focus, and are closed again.
//   wpf                      Accuracy on a WPF sample window.
//   edge|chrome [heavy]      Accuracy on the same controls as a web page, in a browser with a profile of its own; heavy adds 300 nested cards.
//   at <x> <y>               What Fuse would read at a screen point right now. Prints counts only, because it is the user's own app.
//   read <process> [folder]  What is read from a running app's main window; with a folder, also a picture with the boxes drawn in.
Console.OutputEncoding = Encoding.UTF8;
switch (args.FirstOrDefault())
{
    case "wpf": return Wpf();
    case "edge": return Browser(@"Microsoft\Edge\Application\msedge.exe", args.Contains("heavy"));
    case "chrome": return Browser(@"Google\Chrome\Application\chrome.exe", args.Contains("heavy"));
    case "at" when args.Length == 3: return At(new(int.Parse(args[1]), int.Parse(args[2])));
    case "read" when args.Length > 1: return ReadApp(args[1], args.ElementAtOrDefault(2));
    default:
        Console.WriteLine("Usage: Fuse.Pointing.Harness wpf | edge [heavy] | chrome [heavy] | at <x> <y> | read <process> [folder for a picture]");
        return 1;
}

static int Wpf()
{
    var ok = false;
    var ui = new Thread(() =>
    {
        var window = Sample.Wpf();
        window.Show();
        var handle = new System.Windows.Interop.WindowInteropHelper(window).Handle;
        SendBehind(handle);
        _ = Task.Run(async () =>
        {
            try
            {
                await Task.Delay(700);
                ok = await MeasureAsync(handle);
            }
            finally
            {
                window.Dispatcher.InvokeShutdown();
            }
        });
        Dispatcher.Run();
    });
    ui.SetApartmentState(ApartmentState.STA);
    ui.Start();
    ui.Join();
    return ok ? 0 : 1;
}

static int Browser(string program, bool heavy)
{
    // Next to the caches on D: rather than in the user's temp folder.
    var folder = Path.Combine(Path.GetTempPath(), "fuse-browser-" + Guid.NewGuid().ToString("N")[..8]);
    using var server = new TcpListener(IPAddress.Loopback, 0);
    server.Start();
    _ = ServeAsync(server, Encoding.UTF8.GetBytes(Sample.Html(heavy)));
    using var browser = Sample.StartBrowser(program, folder, ((IPEndPoint)server.LocalEndpoint).Port);
    try
    {
        var handle = WaitForWindow(browser, "Fuse pointing sample");
        SendBehind(handle);
        Thread.Sleep(1500);
        return MeasureAsync(handle).GetAwaiter().GetResult() ? 0 : 1;
    }
    finally
    {
        browser.Kill(entireProcessTree: true);
        browser.WaitForExit();
        for (var i = 0; i < 20 && Directory.Exists(folder); i++)
        {
            try { Directory.Delete(folder, recursive: true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Thread.Sleep(250); }
        }
        if (Directory.Exists(folder)) Console.WriteLine($"Could not delete {folder}");
    }
}

static async Task ServeAsync(TcpListener server, byte[] body)
{
    // Browsers also open connections they do not use, so one must not hold up the next.
    while (true) _ = AnswerAsync(await server.AcceptTcpClientAsync(), body);
}

static async Task AnswerAsync(TcpClient client, byte[] body)
{
    using (client)
    {
        var stream = client.GetStream();
        if (await stream.ReadAsync(new byte[8192]) == 0) return;
        await stream.WriteAsync(Encoding.ASCII.GetBytes($"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {body.Length}\r\nConnection: close\r\n\r\n"));
        await stream.WriteAsync(body);
    }
}

// Started minimized and then shown without activation, so it does not take the user's keyboard.
static nint WaitForWindow(Process process, string title)
{
    for (var clock = Stopwatch.StartNew(); clock.Elapsed < TimeSpan.FromSeconds(30); Thread.Sleep(50))
    {
        process.Refresh();
        if (!process.MainWindowTitle.StartsWith(title, StringComparison.Ordinal)) continue;
        WindowImage.ShowWindow(process.MainWindowHandle, 4);
        return process.MainWindowHandle;
    }
    throw new TimeoutException($"No window \"{title}\" within 30 s.");
}

// Bottom of the stack, no activation, same place and size.
static void SendBehind(nint handle) => WindowImage.SetWindowPos(handle, 1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);

// The app alone, as if nothing covered it.
static async Task<(ForegroundApp App, IReadOnlyList<UiElement> Elements, double Ms)> ReadAsync(nint handle, int budgetMs)
{
    var reader = new ScreenReader(0);
    reader.Diagnostic += d => Console.WriteLine($"  ! {d}");
    var all = WindowStack.Read(0);
    var window = all.Windows.First(w => w.Handle == handle);
    var own = new WindowStack([.. all.Windows.Where(w => w.Process == window.Process && (w.Owner == window.Owner || w.Handle == window.Owner))], _ => handle);
    var clock = Stopwatch.StartNew();
    var (app, elements) = await reader.ReadAsync(own, window, Native.MonitorAt(window.Bounds.Center), window.Bounds.Center, TimeSpan.FromMilliseconds(budgetMs), default);
    return (app, elements, clock.Elapsed.TotalMilliseconds);
}

static async Task<bool> MeasureAsync(nint handle)
{
    var (app, elements, first) = await ReadAsync(handle, 2000);
    var times = new List<double>();
    for (var i = 0; i < 5; i++) times.Add((await ReadAsync(handle, 2000)).Ms);
    Console.WriteLine($"App {app.ProcessName} / {app.App}; {elements.Count} controls; first read {first:0} ms, then {string.Join(" ", times.Select(t => $"{t:0}"))} ms");

    var image = new WindowImage(handle);
    var truth = new List<(SampleControl Control, PixelRect Place)>();
    foreach (var control in Sample.Controls)
        truth.Add((control, image.Find(control.Color) ?? throw new InvalidOperationException($"{control.Name} is not in the picture of the window.")));
    var wrong = truth.Where(t => t.Place.Width != t.Control.Width || t.Place.Height != t.Control.Height).ToList();
    if (wrong.Count > 0) Console.WriteLine($"Note: {wrong.Count} controls are drawn in another size than asked, e.g. {wrong[0].Control.Name} {wrong[0].Place}");

    var found = truth.Select(t => (t.Place, Read: elements.Where(e => e.Name == t.Control.Name && e.Kind == "Button").ToList())).ToList();
    var read = found.Where(f => f.Read.Count == 1).ToList();
    var edges = read.Select(f => Math.Max(Math.Max(Math.Abs(f.Place.X - f.Read[0].Bounds.X), Math.Abs(f.Place.Y - f.Read[0].Bounds.Y)),
        Math.Max(Math.Abs(f.Place.X + f.Place.Width - f.Read[0].Bounds.X - f.Read[0].Bounds.Width), Math.Abs(f.Place.Y + f.Place.Height - f.Read[0].Bounds.Y - f.Read[0].Bounds.Height)))).ToList();
    Console.WriteLine($"Listed exactly once: {read.Count}/{truth.Count}. Largest edge error: {edges.DefaultIfEmpty(-1).Max()} px, mean {edges.DefaultIfEmpty(-1).Average():0.00} px");

    var monitor = Native.MonitorAt(image.Bounds.Center);
    var context = new ScreenContext(new Screenshot([], monitor.Width, monitor.Height, monitor), app, elements);
    var resolver = new PointResolver();
    var byId = read.Count(f => f.Place.Contains(resolver.Resolve(context, new PointTarget(f.Read[0].Id, new(0, 0), "")).Center));
    Console.WriteLine($"Named by the model (id): {byId}/{read.Count} hit");

    // The model's aim is simulated: the true center plus a normal error with this deviation on each axis.
    var random = new Random(1);
    const int Rounds = 100;
    foreach (var sigma in (int[])[0, 4, 8, 16])
        foreach (var labelled in (bool[])[true, false])
        {
            int hit = 0, rawHit = 0, wrongControl = 0, total = 0;
            var errors = new List<double>();
            var rawErrors = new List<double>();
            for (var round = 0; round < Rounds; round++)
                foreach (var (control, place) in truth)
                {
                    var aim = new PixelPoint(place.Center.X + Normal(random, sigma), place.Center.Y + Normal(random, sigma));
                    var at = resolver.Resolve(context, new PointTarget(null, context.Screenshot.ToImage(aim), labelled ? control.Name : "this one")).Center;
                    total++;
                    if (place.Contains(at)) hit++;
                    else if (truth.Any(t => t.Place.Contains(at))) wrongControl++;
                    if (place.Contains(aim)) rawHit++;
                    errors.Add(Distance(at, place.Center));
                    rawErrors.Add(Distance(aim, place.Center));
                }
            Console.WriteLine($"Aim error {sigma,2} px, label {(labelled ? "matches" : "unknown"),-7}: hit {100.0 * hit / total,5:0.0}% (bare point {100.0 * rawHit / total,5:0.0}%), "
                + $"other control {100.0 * wrongControl / total,4:0.0}%, mean error {errors.Average(),4:0.0} px (bare point {rawErrors.Average(),4:0.0} px)");
        }

    var canvas = image.Find(Sample.Canvas)!.Value;
    var moved = 0;
    for (var i = 0; i < 2000; i++)
    {
        var p = new PixelPoint(canvas.X + random.Next(canvas.Width), canvas.Y + random.Next(canvas.Height));
        if (resolver.Resolve(context, new PointTarget(null, context.Screenshot.ToImage(p), "Headline")) != new PixelRect(p.X, p.Y, 1, 1)) moved++;
    }
    Console.WriteLine($"Canvas points moved away from where they were aimed: {moved}/2000");
    return read.Count == truth.Count && edges.Max() <= 1 && byId == read.Count && moved == 0;
}

static int Normal(Random random, double sigma) =>
    (int)Math.Round(sigma * Math.Sqrt(-2 * Math.Log(1 - random.NextDouble())) * Math.Cos(2 * Math.PI * random.NextDouble()));

static double Distance(PixelPoint a, PixelPoint b) => Math.Sqrt(Math.Pow(a.X - b.X, 2) + Math.Pow(a.Y - b.Y, 2));

static int ReadApp(string process, string? folder)
{
    var ids = Process.GetProcessesByName(process).Select(p => p.Id).ToHashSet();
    var window = WindowStack.Read(0).Windows.Where(w => ids.Contains(w.Process) && w.Title.Length > 0).MaxBy(w => w.Bounds.Area);
    if (window is null)
    {
        Console.WriteLine($"{process} has no visible window.");
        return 1;
    }
    foreach (var budget in (int[])[800, 3000])
    {
        var (app, elements, ms) = ReadAsync(window.Handle, budget).GetAwaiter().GetResult();
        Console.WriteLine($"Budget {budget} ms: {app.App}, tool {app.ActiveTool ?? "unknown"}, {elements.Count} controls in {ms:0} ms: "
            + string.Join(", ", elements.GroupBy(e => e.Kind).OrderByDescending(g => g.Count()).Select(g => $"{g.Count()} {g.Key}")));
        if (budget != 3000 || folder is null) continue;
        Directory.CreateDirectory(folder);
        foreach (var e in elements) Console.WriteLine($"#{e.Id} {e.Kind} \"{e.Name}\" {e.Bounds.X},{e.Bounds.Y},{e.Bounds.Width},{e.Bounds.Height}");
        new WindowImage(window.Handle).SaveWithBoxes(Path.Combine(folder, process + ".png"), elements);
    }
    return 0;
}

static int At(PixelPoint at)
{
    var reader = new ScreenReader();
    reader.Diagnostic += d => Console.WriteLine($"  ! {d}");
    for (var i = 0; i < 3; i++)
    {
        var clock = Stopwatch.StartNew();
        var (app, elements) = reader.ReadAsync(at, ScreenReader.RecommendedBudget).GetAwaiter().GetResult();
        Console.WriteLine($"{app.ProcessName} / {app.App}: {elements.Count} controls in {clock.ElapsedMilliseconds} ms");
    }
    return 0;
}

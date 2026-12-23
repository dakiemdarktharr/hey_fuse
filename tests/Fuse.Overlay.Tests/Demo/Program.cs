using System.Windows;
using System.Windows.Threading;
using Fuse.Overlay.Demo;
using Fuse.Overlay.Offscreen;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        switch (args)
        {
            case []:
                // The overlay goes on the real screen, over whatever is open.
                return new Application { ShutdownMode = ShutdownMode.OnMainWindowClose }.Run(new DemoWindow());
            case ["--render", var folder]:
                Gallery.Render(folder);
                return 0;
            case ["--settings", var folder]:
                Gallery.Settings(folder);
                return 0;
            case ["--live", var folder]:
                Gallery.Live(folder);
                return 0;
            case ["--page", var svg, var png]:
                System.IO.File.WriteAllBytes(png, Fuse.Overlay.Drawing.PagePicture.Render(System.IO.File.ReadAllText(svg)));
                return 0;
            case ["--check"]:
                return Check();
            default:
                MessageBox.Show("Use no arguments for the live demo, --render <folder> for pictures, or --check to run every scene off screen.", "Fuse demo");
                return 2;
        }
    }

    /// <summary>Every scene once, with nothing on the screen. A failing scene is written to the error output and makes the exit code 1.</summary>
    private static int Check()
    {
        var code = 0;
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        Dispatcher.CurrentDispatcher.BeginInvoke(async () =>
        {
            var stage = new OffscreenStage(OffscreenStage.Screen(1600, 1000, 1.25));
            using var scenes = new Scenes(stage, _ => { });
            foreach (var (_, all) in scenes.Groups)
                foreach (var (name, run) in all)
                {
                    scenes.Clear();
                    try
                    {
                        var running = run();
                        // Questions wait for an answer that never comes here; clearing them must end them.
                        await Task.Delay(400);
                        scenes.Clear();
                        await running.WaitAsync(TimeSpan.FromSeconds(5));
                        await Dispatcher.Yield(DispatcherPriority.ApplicationIdle);
                        if (!scenes.IsClear) throw new InvalidOperationException("Its panel stayed open.");
                    }
                    catch (OperationCanceledException)
                    {
                        // Clearing cancelled the question, as it should.
                    }
                    catch (Exception e)
                    {
                        code = 1;
                        Console.Error.WriteLine($"The scene \"{name}\" failed. {e}");
                    }
                }
            Dispatcher.CurrentDispatcher.InvokeShutdown();
        });
        Dispatcher.Run();
        return code;
    }
}

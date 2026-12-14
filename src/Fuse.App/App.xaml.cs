using System.Windows;

namespace Fuse.App;

/// <summary>Composition root. Modules are wired together here and nowhere else.</summary>
public partial class App : Application
{
    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        // No module is wired yet, so there is nothing to keep the process alive for.
        Shutdown();
    }
}

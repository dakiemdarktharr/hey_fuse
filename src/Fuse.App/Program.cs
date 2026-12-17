using Velopack;

namespace Fuse.App;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        // First of all: when the installer or updater starts Fuse to run a hook, this does it and exits.
        VelopackApp.Build().SetLogger(new VelopackLog(App.SharedLog))
            .OnBeforeUninstallFastCallback(_ => App.ForgetStartWithWindows())
            .Run();
        var app = new App();
        app.InitializeComponent();
        app.Run();
    }
}

using Fuse.Overlay.Demo;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        if (args is ["--render", var folder])
        {
            Gallery.Render(folder);
            return 0;
        }
        Console.Error.WriteLine("Use --render <folder>.");
        return 2;
    }
}

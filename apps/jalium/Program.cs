using System;
using Jalium.UI;
using PulseBench.AwAUI;

namespace PulseBench.Jalium;

internal static class Program
{
    /// <summary>Window title; the benchmark and the material helper find the window by it.</summary>
    public const string Title = "PulseBench Workbench (Jalium.UI)";

    [STAThread]
    private static int Main(string[] args)
    {
        var core = Core.Open("jalium");
        if (core is null)
        {
            Console.Error.WriteLine("pulsebench-jalium: cannot open the workbench data folder");
            return 1;
        }
        // Hosting defaults (configuration files, logging providers) are not used; skipping them keeps startup short.
        var builder = AppBuilder.CreateBuilder(new AppBuilderSettings { Args = args, DisableDefaults = true });
        builder.ConfigureApplication(app => app.MainWindow = new WorkbenchWindow(core));
        using var host = builder.Build();
        int code = host.Run();
        core.Dispose();
        return code;
    }
}

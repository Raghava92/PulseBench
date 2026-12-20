using System;
using AwAUI;
using AwAUI.Desktop;
using AwAUI.Platform;
using AwAUI.Themes.Fluent;
using AwAUI.UI;
using PulseBench.AwAUI;

bool preferGpu = Array.IndexOf(args, "--software") < 0;

return AwAppBuilder.Create()
    .UsePlatformDetect()
    .UseGpuRenderer(preferGpu)
    .UseDefaultTextEngine()
    .ConfigureHost(host => host.UseFluentTheme())
    .Run<WorkbenchApplication>(args);

namespace PulseBench.AwAUI
{
    /// <summary>Opens the shared workbench and the single main window.</summary>
    public sealed class WorkbenchApplication : Application
    {
        /// <summary>Window title; the benchmark and the Mica sync find the window by it.</summary>
        public const string Title = "PulseBench Workbench (AwAUI)";

        /// <summary>The main window, so a settings change can switch its backdrop.</summary>
        internal static Window? Main { get; private set; }

        /// <summary>Toolkit setting that holds the chosen backdrop kind.</summary>
        const string BackdropKey = "awaui.backdrop";

        /// <summary>The backdrop kinds offered while the Mica setting is on, in Settings order.</summary>
        internal static readonly string[] BackdropNames = ["Mica", "Mica Alt", "Acrylic"];
        static readonly string[] BackdropValues = ["mica", "micaalt", "acrylic"];
        static readonly WindowBackdrop[] AwBackdrops = [WindowBackdrop.Mica, WindowBackdrop.MicaAlt, WindowBackdrop.Acrylic];
        /// <summary>DWM_SYSTEMBACKDROP_TYPE for each kind (Mica 2, Mica Alt 4, Acrylic 3).</summary>
        static readonly int[] DwmBackdrops = [2, 4, 3];

        /// <summary>The chosen backdrop kind, read from the store once.</summary>
        internal static int BackdropIndex { get; private set; }

        /// <summary>Loads the saved backdrop kind.</summary>
        internal static void LoadBackdrop(Core core) =>
            BackdropIndex = Math.Max(0, Array.IndexOf(BackdropValues, core.ToolkitSetting(BackdropKey)));

        /// <summary>The window backdrop for the current settings.</summary>
        internal static WindowBackdrop BackdropFor(Core core) => core.Settings.Mica != 0 ? AwBackdrops[BackdropIndex] : WindowBackdrop.None;

        /// <summary>Saves a new backdrop kind and applies it.</summary>
        internal static void ChooseBackdrop(Core core, int index)
        {
            BackdropIndex = Math.Clamp(index, 0, BackdropValues.Length - 1);
            core.SetToolkitSetting(BackdropKey, BackdropValues[BackdropIndex]);
            ApplyBackdrop(core);
        }

        /// <summary>Applies the backdrop and theme to the window and records the result in the core.</summary>
        internal static void ApplyBackdrop(Core core)
        {
            bool on = core.Settings.Mica != 0;
            if (Main is { } window) window.Backdrop = BackdropFor(core);
            core.SyncBackdrop(Title, on ? DwmBackdrops[BackdropIndex] : 1, clientAlpha: on);
        }


        /// <inheritdoc />
        public override void OnFrameworkInitializationCompleted()
        {
            if (Lifetime is not DesktopApplicationLifetime desktop) return;
            var core = Core.Open("awaui");
            if (core is null)
            {
                Console.Error.WriteLine("PulseBench: could not open the workbench store");
                Environment.Exit(1);
                return;
            }
            LoadBackdrop(core);
            var window = new Window(new WindowOptions
            {
                Title = Title,
                Size = new Size(1120, 780),
                MinWidth = 720,
                MinHeight = 520,
                // A see-through composition surface from the start, so a backdrop can be switched on later.
                TransparentBackground = true,
                Backdrop = BackdropFor(core),
            })
            {
                Content = new WorkbenchView { Core = core },
            };
            window.Closed += _ => core.Dispose();
            Main = window;
            desktop.MainWindow = window;
        }
    }
}

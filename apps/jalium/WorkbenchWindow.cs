using System;
using Jalium.UI;
using Jalium.UI.Controls;
using Jalium.UI.Controls.Themes;
using Jalium.UI.Input;
using Jalium.UI.Media;
using Jalium.UI.Threading;
using PulseBench.AwAUI;

namespace PulseBench.Jalium;

using FluentIcons = PulseBench.FluentIcons;

/// <summary>
/// The Workbench window. State lives in the shared Rust core; a page is built when shown, and its lists are
/// virtualized ListBoxes (VirtualizingStackPanel, recycled containers) whose rows read the core on bind.
/// </summary>
public sealed partial class WorkbenchWindow : Window
{
    static readonly string[] PageNames = ["Notes", "Tasks", "Data Lab", "Settings", "Controls"];
    /// <summary>pulsebench_core::app::AUTOSAVE_CHECK_DELAY.</summary>
    static readonly TimeSpan AutosaveDelay = TimeSpan.FromMilliseconds(450);

    readonly Core _core;
    readonly StackPanel _nav = new() { Orientation = Orientation.Horizontal, Spacing = 6 };
    readonly ContentControl _page = new();
    readonly TextBlock _status = new() { Opacity = 0.75 };
    readonly DispatcherTimer _autosave = new() { Interval = AutosaveDelay };
    bool _presented;

    /// <summary>Opens the window over <paramref name="core"/>.</summary>
    public WorkbenchWindow(Core core)
    {
        _core = core;
        Title = Program.Title;
        Width = 1120;
        Height = 780;
        MinWidth = 720;
        MinHeight = 520;
        _autosave.Tick += (_, _) => SaveDue();
        PreviewKeyDown += OnKeyDown;
        Closed += (_, _) => { _autosave.Stop(); _core.Dispose(); };
        Loaded += (_, _) => OnFirstFrame();
        var root = new DockPanel { Margin = new Thickness(16), LastChildFill = true };
        DockPanel.SetDock(_nav, Dock.Top);
        DockPanel.SetDock(_status, Dock.Bottom);
        root.Children.Add(_nav);
        root.Children.Add(_status);
        root.Children.Add(_page);
        Content = root;
        ApplySettings();
        ShowPage();
    }

    void OnFirstFrame()
    {
        if (_presented) return;
        _presented = true;
        _core.FramePresented(Program.Title);
    }

    /// <summary>Toolkit setting holding the window material chosen while the backdrop setting is on.</summary>
    const string MaterialKey = "jalium.material";

    /// <summary>The window materials offered in Settings, in order; index 0 is Solid (no backdrop).</summary>
    internal static readonly string[] MaterialNames = ["Solid", "Mica", "Mica Alt", "Acrylic"];
    static readonly string[] MaterialKeys = ["solid", "mica", "micaalt", "acrylic"];
    static readonly WindowBackdropType[] MaterialBackdrops =
        [WindowBackdropType.None, WindowBackdropType.Mica, WindowBackdropType.MicaAlt, WindowBackdropType.Acrylic];

    /// <summary>Index into <see cref="MaterialNames"/> the settings ask for: Solid while the backdrop setting is off, else
    /// the stored kind, Mica when none is stored.</summary>
    internal int MaterialIndex()
    {
        if (_core.Settings.Mica == 0) return 0;
        return Math.Max(1, Array.IndexOf(MaterialKeys, _core.ToolkitSetting(MaterialKey)));
    }

    /// <summary>Saves material <paramref name="index"/> and turns the backdrop setting on or off to match.</summary>
    internal void ChooseMaterial(int index)
    {
        if (index > 0) _core.SetToolkitSetting(MaterialKey, MaterialKeys[index]);
        SetSettings((ref PbSettings x) => x.Mica = index > 0 ? 1 : 0);
    }

    /// <summary>Applies theme, density, font scale and backdrop from the saved settings.</summary>
    void ApplySettings()
    {
        var s = _core.Settings;
        ThemeManager.ApplyTheme(s.Dark != 0 ? ThemeVariant.Dark : ThemeVariant.Light);
        int material = MaterialIndex();
        SystemBackdrop = MaterialBackdrops[material];
        // The window paints its Background brush over the backdrop; without one it leaves the backdrop showing.
        if (material != 0) Background = null;
        else ClearValue(BackgroundProperty);
        FontSize = 14.0 * s.FontScale / 100.0;
        if (Content is FrameworkElement root) root.Margin = new Thickness(s.Compact != 0 ? 8 : 16);
    }

    /// <summary>Re-reads the current page and status after a change.</summary>
    void Refresh()
    {
        RebuildNav();
        _status.Text = _core.Status;
        _refreshPage?.Invoke();
    }

    Action? _refreshPage;

    void RebuildNav()
    {
        _nav.Children.Clear();
        int page = _core.Page;
        for (int i = 0; i < PageNames.Length; i++)
        {
            int target = i;
            var item = Btn(PageNames[i], () => { _core.Show(target); ShowPage(); }, accent: i == page);
            item.Content = Row(new TextBlock { Text = FluentIcons.Pages[i], FontFamily = new FontFamily(FluentIcons.Font) },
                new TextBlock { Text = PageNames[i] });
            _nav.Children.Add(item);
        }
    }

    void ShowPage()
    {
        _page.Content = _core.Page switch
        {
            0 => NotesPage(),
            1 => TasksPage(),
            2 => DataPage(),
            3 => SettingsPage(),
            _ => ControlsPage(),
        };
        Refresh();
    }

    void OnKeyDown(object? sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            var g = _core.Gallery;
            if (!Core.DismissTop(ref g)) return;
            _core.Gallery = g;
            e.Handled = true;
            ShowPage();
            return;
        }
        var mods = e.KeyboardModifiers;
        if ((mods & ModifierKeys.Control) == 0 || (mods & ModifierKeys.Alt) != 0) return;
        int key;
        if (e.Key == Key.Enter) key = 10;
        else if (e.Key >= Key.A && e.Key <= Key.Z) key = 'a' + (e.Key - Key.A);
        else if (e.Key >= Key.D0 && e.Key <= Key.D0 + 9) key = '0' + (e.Key - Key.D0);
        else return;
        int before = _core.Page;
        var (handled, body) = _core.Shortcut(key, (mods & ModifierKeys.Shift) != 0);
        if (!handled) return;
        e.Handled = true;
        if (body is not null) LoadNote(body);
        if (key == 'd') { ApplySettings(); _core.SyncMaterial(Program.Title); }
        if (_core.Page != before || body is not null) ShowPage();
        else Refresh();
    }

    void ScheduleSave()
    {
        _autosave.Stop();
        _autosave.Start();
    }

    void SaveDue()
    {
        _autosave.Stop();
        if (_core.Tick()) _status.Text = _core.Status;
        if (_core.HasUnsaved) _autosave.Start();
    }

    static Button Btn(string label, Action action, bool accent = false)
    {
        var b = new Button { Content = label, Padding = new Thickness(12, 5, 12, 5) };
        if (accent) b.FontWeight = FontWeights.SemiBold;
        b.Click += (_, _) => action();
        return b;
    }

    static StackPanel Row(params UIElement[] children)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var c in children) row.Children.Add(c);
        return row;
    }
}

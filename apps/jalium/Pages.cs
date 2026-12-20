using System;
using Jalium.UI;
using Jalium.UI.Controls;
using Jalium.UI.Media;
using PulseBench.AwAUI;

namespace PulseBench.Jalium;

public sealed partial class WorkbenchWindow
{
    static readonly string[] Columns = ["Id", "Name", "Category", "Region", "Amount", "Qty", "Score"];
    static readonly double[] Widths = [60, 220, 110, 90, 110, 60, 80];
    static readonly string[] Filters = ["All", "Open", "Done"];
    static readonly int[] FontScales = [90, 100, 110, 125];
    const int RadioList = 1;
    const int RadioCount = 3;

    string _body = "";
    string _title = "";
    string _search = "";
    string _filter = "";

    void LoadNote(string body)
    {
        _body = body;
        _title = _core.Current().Title ?? "";
    }

    /// <summary>A virtualized ListBox over the indices 0..count-1; <paramref name="row"/> builds one recycled row.</summary>
    static ListBox VirtualList(Func<IndexRow> row)
    {
        var template = new DataTemplate();
        template.SetVisualTree(row);
        return new ListBox { ItemTemplate = template };
    }

    UIElement NotesPage()
    {
        var list = VirtualList(() => new IndexRow(36, (panel, i) =>
        {
            var head = _core.NoteAt(i);
            panel.Children.Add(new TextBlock { Text = head.Title, Width = 200 });
            panel.Children.Add(new TextBlock { Text = head.Folder, Opacity = 0.7 });
        }));
        // Only the editor pane is rebuilt: replacing the whole page here would tear down this ListBox inside its own
        // selection event.
        var editorHost = new ContentControl { Content = Editor() };
        list.SelectionChanged += (_, e) =>
        {
            object? item = e.AddedItems.Count > 0 ? e.AddedItems[0] : list.SelectedItem;
            if (item is not int i) return;
            if (_core.OpenNote(_core.NoteAt(i).Id) is { } body) LoadNote(body);
            editorHost.Content = Editor();
            _status.Text = _core.Status;
        };
        var search = new TextBox { PlaceholderText = "Search notes", Text = _search, Width = 220 };
        search.TextChanged += (_, _) =>
        {
            _search = search.Text;
            _core.Search(_search);
            list.ItemsSource = new IndexList(_core.NoteCount);
        };
        var side = new DockPanel { Width = 300, Margin = new Thickness(0, 0, 12, 0) };
        var bar = Row(search, Btn("New", () => { if (_core.NewNote() is { } b) LoadNote(b); ShowPage(); }));
        DockPanel.SetDock(bar, Dock.Top);
        side.Children.Add(bar);
        side.Children.Add(list);
        _refreshPage = () => list.ItemsSource = new IndexList(_core.NoteCount);
        var split = new DockPanel();
        DockPanel.SetDock(side, Dock.Left);
        split.Children.Add(side);
        split.Children.Add(editorHost);
        return split;
    }

    UIElement Editor()
    {
        if (_core.Current().Id is null) return new TextBlock { Text = "Select or create a note", Opacity = 0.7 };
        var title = new TextBox { Text = _title, Width = 360 };
        title.TextChanged += (_, _) => _title = title.Text;
        var bar = Row(title,
            Btn("Save title", () => { _core.Rename(_title); Refresh(); }),
            Btn("Archive", () => { _core.Archive(); _body = ""; _title = ""; ShowPage(); }));
        var preview = new TextBlock { TextWrapping = TextWrapping.Wrap, Margin = new Thickness(12, 0, 0, 0) };
        bool showPreview = _core.Settings.ShowPreview != 0;
        if (showPreview) preview.Text = _core.Preview(_body);
        var body = new TextBox { Text = _body, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap };
        body.TextChanged += (_, _) =>
        {
            _body = body.Text;
            _core.Edited(_body);
            ScheduleSave();
            if (showPreview) preview.Text = _core.Preview(_body);
        };
        var panes = new Grid();
        panes.ColumnDefinitions.Add(new ColumnDefinition());
        if (showPreview)
        {
            panes.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(preview, 1);
            panes.Children.Add(preview);
        }
        panes.Children.Add(body);
        var editor = new DockPanel();
        DockPanel.SetDock(bar, Dock.Top);
        editor.Children.Add(bar);
        editor.Children.Add(panes);
        return editor;
    }

    UIElement TasksPage()
    {
        var bar = Row();
        for (int i = 0; i < Filters.Length; i++)
        {
            int f = i;
            bar.Children.Add(Btn(Filters[i], () => { _core.SetTaskFilter(f); Refresh(); }));
        }
        bar.Children.Add(Btn("Complete visible", () => { _core.CompleteVisible(); Refresh(); }, accent: true));
        var list = VirtualList(() => new IndexRow(40, (panel, i) =>
        {
            var t = _core.TaskAt(i);
            nuint index = t.Index;
            var check = new CheckBox { IsChecked = t.Done, Content = t.Title, Width = 320 };
            check.Click += (_, _) => { _core.ToggleTask(index); Refresh(); };
            panel.Children.Add(check);
            panel.Children.Add(new TextBlock { Text = $"{t.Due} · {t.Priority}", Opacity = 0.7, Width = 160 });
            panel.Children.Add(Btn("Priority", () => { _core.CyclePriority(index); Refresh(); }));
            panel.Children.Add(Btn("− day", () => { _core.ShiftDue(index, -1); Refresh(); }));
            panel.Children.Add(Btn("+ day", () => { _core.ShiftDue(index, 1); Refresh(); }));
        }));
        _refreshPage = () => list.ItemsSource = new IndexList(_core.TaskCount);
        return DockTop(bar, list);
    }

    UIElement DataPage()
    {
        var header = Row();
        for (int c = 0; c < Columns.Length; c++)
        {
            int column = c;
            var b = Btn(Columns[c], () => { _core.SortRows(column); Refresh(); });
            b.Width = Widths[c];
            header.Children.Add(b);
        }
        var count = new TextBlock { Opacity = 0.7 };
        var list = VirtualList(() => new IndexRow(30, (panel, i) =>
        {
            var r = _core.RowAt(i);
            string[] cells = [r.Id.ToString(), r.Name, r.Category, r.Region, r.Amount, r.Quantity.ToString(), r.Score];
            for (int c = 0; c < cells.Length; c++) panel.Children.Add(new TextBlock { Text = cells[c], Width = Widths[c] });
        }));
        var filter = new TextBox { PlaceholderText = "Filter rows", Text = _filter, Width = 360 };
        filter.TextChanged += (_, _) => { _filter = filter.Text; _core.FilterRows(_filter); Refresh(); };
        _refreshPage = () =>
        {
            list.ItemsSource = new IndexList(_core.RowCount);
            count.Text = $"{_core.RowCount} rows";
        };
        var top = new StackPanel { Spacing = 8 };
        top.Children.Add(filter);
        top.Children.Add(count);
        top.Children.Add(header);
        return DockTop(top, list);
    }

    UIElement SettingsPage()
    {
        var s = _core.Settings;
        var panel = new StackPanel { Spacing = 12 };
        panel.Children.Add(Toggle("Dark theme", s.Dark, v => SetSettings((ref PbSettings x) => x.Dark = v)));
        panel.Children.Add(Toggle("Compact density", s.Compact, v => SetSettings((ref PbSettings x) => x.Compact = v)));
        panel.Children.Add(Toggle("Animations", s.Animations, v => SetSettings((ref PbSettings x) => x.Animations = v)));
        panel.Children.Add(new TextBlock { Text = "Window material" });
        var materials = Row();
        int chosen = MaterialIndex();
        for (int i = 0; i < MaterialNames.Length; i++)
        {
            int index = i;
            materials.Children.Add(Btn(MaterialNames[i], () => ChooseMaterial(index), accent: chosen == i));
        }
        panel.Children.Add(materials);
        panel.Children.Add(Toggle("Preview beside editor", s.ShowPreview,
            v => SetSettings((ref PbSettings x) => x.ShowPreview = v)));
        panel.Children.Add(new TextBlock { Text = "Font scale" });
        var scales = Row();
        foreach (int scale in FontScales)
        {
            int value = scale;
            scales.Children.Add(Btn($"{scale}%", () => SetSettings((ref PbSettings x) => x.FontScale = value),
                accent: s.FontScale == scale));
        }
        panel.Children.Add(scales);
        _refreshPage = null;
        return panel;
    }

    delegate void SettingsEdit(ref PbSettings settings);

    void SetSettings(SettingsEdit edit)
    {
        var s = _core.Settings;
        edit(ref s);
        _core.Settings = s;
        ApplySettings();
        _core.SyncMaterial(Program.Title);
        ShowPage();
    }

    static ToggleSwitch Toggle(string label, int value, Action<int> set)
    {
        var t = new ToggleSwitch { IsOn = value != 0, Header = label };
        t.Toggled += (_, _) => set(t.IsOn ? 1 : 0);
        return t;
    }

    delegate void GalleryEdit(ref PbGallery gallery);

    void SetGallery(GalleryEdit edit)
    {
        var g = _core.Gallery;
        edit(ref g);
        _core.Gallery = g;
        ShowPage();
    }

    const int ChoiceList = 0, TabList = 2, BranchList = 3, MenuList = 4, ToolList = 5, LeafList = 6;

    static string[] Labels(int list)
    {
        var names = new System.Collections.Generic.List<string>();
        while (Core.GalleryLabel(list, names.Count) is { Length: > 0 } name) names.Add(name);
        return [.. names];
    }

    StackPanel Choices(int list, int current, Action<int> pick)
    {
        var bar = Row();
        var names = Labels(list);
        for (int i = 0; i < names.Length; i++)
        {
            int value = i;
            bar.Children.Add(Btn(names[i], () => pick(value), accent: current == i));
        }
        return bar;
    }

    static StackPanel Group(string title, params UIElement[] items)
    {
        var group = new StackPanel { Spacing = 8, Width = 330, Margin = new Thickness(0, 0, 16, 16) };
        group.Children.Add(new TextBlock { Text = title, Opacity = 0.7, FontWeight = FontWeights.SemiBold });
        foreach (var item in items) group.Children.Add(item);
        return group;
    }

    StackPanel Stepper(string value, Action<int> step) =>
        Row(Btn("−", () => step(-1)), new TextBlock { Text = value, Width = 90 }, Btn("+", () => step(1)));

    UIElement ControlsPage()
    {
        var g = _core.Gallery;
        var cards = new StackPanel { Orientation = Orientation.Horizontal };
        cards.Children.Add(Basics(g));
        cards.Children.Add(Values(g));
        cards.Children.Add(Navigation(g));
        cards.Children.Add(Layers(g));
        var summary = new TextBlock { Text = $"Clicks {g.Clicks} · slider {g.Slider} · number {g.Number} · progress {g.Progress}",
            Opacity = 0.7, Margin = new Thickness(0, 0, 0, 12) };
        var page = DockTop(summary, new ScrollViewer { Content = cards, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto });
        _refreshPage = null;
        if (g.ModalOpen == 0) return page;
        var dialog = Group("Dialog", new TextBlock { Text = "A modal dialog. Escape or Close dismisses it." },
            Btn("Close", () => SetGallery((ref PbGallery x) => x.ModalOpen = 0), accent: true));
        var layered = new Grid();
        layered.Children.Add(page);
        layered.Children.Add(new Border
        {
            Background = new SolidColorBrush(Color.FromArgb(0x80, 0, 0, 0)),
            Child = new Border
            {
                Background = new SolidColorBrush(_core.Settings.Dark != 0
                    ? Color.FromRgb(0x2B, 0x2B, 0x2B) : Color.FromRgb(0xFF, 0xFF, 0xFF)),
                Padding = new Thickness(20),
                CornerRadius = new CornerRadius(8),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Child = dialog,
            },
        });
        return layered;
    }

    StackPanel Basics(PbGallery g)
    {
        var check = new CheckBox { IsChecked = g.Checked != 0, Content = "Check box" };
        check.Click += (_, _) => SetGallery((ref PbGallery x) => x.Checked = check.IsChecked == true ? 1 : 0);
        return Group("Buttons and toggles",
            Row(Btn("Click me", () => SetGallery((ref PbGallery x) => x.Clicks++), accent: true),
                new TextBlock { Text = $"{g.Clicks} clicks" }),
            Toggle("Switch", g.SwitchOn, v => SetGallery((ref PbGallery x) => x.SwitchOn = v)),
            check,
            Choices(RadioList, g.Radio, v => SetGallery((ref PbGallery x) => x.Radio = v)),
            Choices(ToolList, g.Tool, v => SetGallery((ref PbGallery x) => x.Tool = x.Tool == v ? -1 : v)));
    }

    StackPanel Values(PbGallery g)
    {
        var slider = new Slider { Minimum = 0, Maximum = 100, Value = g.Slider, Width = 240 };
        var sliderValue = new TextBlock { Text = g.Slider.ToString() };
        slider.ValueChanged += (_, e) =>
        {
            var c = _core.Gallery;
            c.Slider = (int)Math.Round(e.NewValue);
            _core.Gallery = c;
            sliderValue.Text = c.Slider.ToString();
        };
        var text = new TextBox { Text = Core.GalleryText(g), PlaceholderText = "Text", Width = 240 };
        text.TextChanged += (_, _) => { var c = _core.Gallery; Core.SetGalleryText(ref c, text.Text); _core.Gallery = c; };
        return Group("Values",
            Row(slider, sliderValue),
            Choices(ChoiceList, g.Choice, v => SetGallery((ref PbGallery x) => x.Choice = v)),
            text,
            Stepper(g.Number.ToString(), d => SetGallery((ref PbGallery x) => x.Number += d)),
            Stepper(Core.GalleryDate(g), d => SetGallery((ref PbGallery x) => x.DateDay += d)),
            Row(new ProgressBar { Minimum = 0, Maximum = 100, Value = g.Progress, Width = 200 },
                Btn("+25%", () => SetGallery((ref PbGallery x) => x.Progress = x.Progress >= 100 ? 0 : x.Progress + 25))));
    }

    unsafe StackPanel Navigation(PbGallery g)
    {
        var tabs = Labels(TabList);
        var tree = new StackPanel { Spacing = 4 };
        var branches = Labels(BranchList);
        for (int i = 0; i < branches.Length; i++)
        {
            int b = i;
            bool open = g.BranchOpen[i] != 0;
            tree.Children.Add(Btn($"{(open ? "▾" : "▸")} {branches[i]}",
                () => SetGallery((ref PbGallery x) => x.BranchOpen[b] = x.BranchOpen[b] != 0 ? 0 : 1)));
            if (!open) continue;
            foreach (var leaf in Labels(LeafList + i))
                tree.Children.Add(new TextBlock { Text = leaf, Margin = new Thickness(28, 0, 0, 0) });
        }
        return Group("Navigation",
            Choices(TabList, g.Tab, v => SetGallery((ref PbGallery x) => x.Tab = v)),
            new TextBlock { Text = $"{tabs[Math.Clamp(g.Tab, 0, tabs.Length - 1)]} settings" },
            tree);
    }

    StackPanel Layers(PbGallery g)
    {
        var menu = Labels(MenuList);
        string picked = g.MenuChoice >= 0 && g.MenuChoice < menu.Length ? menu[g.MenuChoice] : "none";
        var group = Group("Layers",
            Btn(g.PopoverOpen != 0 ? "Close popover" : "Open popover",
                () => SetGallery((ref PbGallery x) => x.PopoverOpen = x.PopoverOpen != 0 ? 0 : 1), accent: g.PopoverOpen != 0));
        if (g.PopoverOpen != 0) group.Children.Add(new TextBlock { Text = "A popover anchored to its button.", Opacity = 0.85 });
        group.Children.Add(Row(Btn("Menu ▾", () => SetGallery((ref PbGallery x) => x.MenuOpen = x.MenuOpen != 0 ? 0 : 1),
            accent: g.MenuOpen != 0), new TextBlock { Text = $"Picked: {picked}", Opacity = 0.7 }));
        if (g.MenuOpen != 0)
        {
            group.Children.Add(Choices(MenuList, g.MenuChoice, v => SetGallery((ref PbGallery x) =>
            {
                x.MenuChoice = v;
                x.MenuOpen = 0;
            })));
        }
        group.Children.Add(Btn("Open dialog", () => SetGallery((ref PbGallery x) => x.ModalOpen = 1)));
        group.Children.Add(Btn("Show toast", () => SetGallery((ref PbGallery x) => Core.SetGalleryToast(ref x, "Saved to Inbox"))));
        var toast = Core.GalleryToast(g);
        if (toast.Length > 0)
        {
            group.Children.Add(Row(new TextBlock { Text = toast, FontWeight = FontWeights.SemiBold },
                Btn("Dismiss", () => SetGallery((ref PbGallery x) => Core.SetGalleryToast(ref x, "")))));
        }
        return group;
    }
    static DockPanel DockTop(UIElement top, UIElement fill)
    {
        var d = new DockPanel();
        DockPanel.SetDock(top, Dock.Top);
        d.Children.Add(top);
        d.Children.Add(fill);
        return d;
    }
}

/// <summary>
/// One recycled list row. The ListBox reuses containers while scrolling; each new DataContext (an index into
/// the core's list) rebuilds only this row's few children, so off-screen rows cost nothing.
/// </summary>
internal sealed class IndexRow : StackPanel
{
    public IndexRow(double height, Action<StackPanel, int> fill)
    {
        Orientation = Orientation.Horizontal;
        Spacing = 8;
        Height = height;
        DataContextChanged += (_, e) =>
        {
            Children.Clear();
            if (e.NewValue is int i) fill(this, i);
        };
    }
}

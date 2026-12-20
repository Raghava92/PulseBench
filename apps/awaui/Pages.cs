using AwAUI.Themes.Fluent;
using System;
using System.Globalization;
using AwAUI.UI;
using CheckBoxCtl = AwAUI.Controls.CheckBox;
using ItemsRepeaterCtl = AwAUI.Controls.ItemsRepeater;
using ProgressBarCtl = AwAUI.Controls.ProgressBar;
using SliderCtl = AwAUI.Controls.Slider;
using TextBoxCtl = AwAUI.Controls.TextBox;
using ToggleSwitchCtl = AwAUI.Controls.ToggleSwitch;

namespace PulseBench.AwAUI;

public sealed partial class WorkbenchView
{
    static readonly string[] Columns = ["Id", "Name", "Category", "Region", "Amount", "Qty", "Score"];
    static readonly string[] Filters = ["All", "Open", "Done"];
    static readonly int[] FontScales = [90, 100, 110, 125];
    const double DataRowHeight = 30;
    const int RadioList = 1;
    const int RadioCount = 3;

    /// <summary>Task filter last picked on this page (0 all, 1 open, 2 done), for its accent.</summary>
    int _taskFilter;

    Node TasksPage()
    {
        var bar = new Div { Class = "bar" };
        for (int i = 0; i < Filters.Length; i++)
        {
            int f = i;
            // The current filter carries the accent, as a WinUI selector bar does.
            bar.Children.Add(Btn(Filters[i], () => { _taskFilter = f; Core.SetTaskFilter(f); Refresh(); }, accent: f == _taskFilter));
        }
        bar.Children.Add(Btn("Complete visible", () => { Core.CompleteVisible(); Refresh(); }));
        var list = new ItemsRepeaterCtl
        {
            Class = "list",
            ItemsSource = new IndexList(Core.TaskCount),
            ItemHeight = TaskRowHeight,
            EstimatedItemHeight = TaskRowHeight,
            ItemKey = i => VersionKey((int)i!),
            ItemTemplate = i => TaskRow((int)i!),
        };
        return new Div { Class = "column", Children = [bar, list] };
    }

    Node TaskRow(int position)
    {
        var t = Core.TaskAt(position);
        nuint index = t.Index;
        return new Div
        {
            Class = Cx("row", ("done", t.Done)),
            Children =
            [
                new CheckBoxCtl
                {
                    IsChecked = t.Done,
                    AriaLabel = t.Title,
                    IsCheckedChanged = _ => { Core.ToggleTask(index); Refresh(); },
                },
                new Text(t.Title) { Class = "grow" },
                new Text($"{t.Due} · {t.Priority}") { Class = "muted" },
                Btn("Priority", () => { Core.CyclePriority(index); Refresh(); }),
                Btn("− day", () => { Core.ShiftDue(index, -1); Refresh(); }),
                Btn("+ day", () => { Core.ShiftDue(index, 1); Refresh(); }),
            ],
        };
    }

    Node DataPage()
    {
        var header = new Div { Class = "row head cells" };
        for (int c = 0; c < Columns.Length; c++)
        {
            int column = c;
            var sort = Btn(Columns[c], () => { Core.SortRows(column); Refresh(); });
            header.Children.Add(new Div { Class = "cell " + ColumnClasses[c], Children = [sort] });
        }
        var list = new ItemsRepeaterCtl
        {
            Class = "list",
            ItemsSource = new IndexList(Core.RowCount),
            ItemHeight = DataRowHeight,
            EstimatedItemHeight = DataRowHeight,
            Overscan = 4,
            // Keyed by row id and stripe: a refresh or sort reuses the rows it already built.
            ItemKey = i => (Core.RowAt((int)i!).Id, (int)i! & 1),
            ItemTemplate = i => DataRow((int)i!),
        };
        return new Div
        {
            Class = "column",
            Children =
            [
                new TextBoxCtl
                {
                    Watermark = "Filter rows",
                    Text = _filter,
                    TextChanged = v => { _filter = v; Core.FilterRows(v); Refresh(); },
                },
                new Text($"{Core.RowCount} rows") { Class = "muted" },
                header,
                list,
            ],
        };
    }

    static readonly string[] ColumnClasses = ["c-id", "c-name", "c-mid", "c-mid", "c-num", "c-num", "c-num"];

    /// <summary>A fixed-width table cell; the box carries the width, since inline text ignores it.</summary>
    static Div Cell(string column, string text) => new() { Class = "cell " + column, Children = [new Text(text)] };

    Node DataRow(int position)
    {
        var r = Core.RowAt(position);
        return new Div
        {
            Class = Cx("row cells", ("alt", (position & 1) == 1)),
            Children =
            [
                Cell("c-id", r.Id.ToString()),
                Cell("c-name", r.Name),
                Cell("c-mid", r.Category),
                Cell("c-mid", r.Region),
                Cell("c-num", r.Amount),
                Cell("c-num", r.Quantity.ToString()),
                Cell("c-num", r.Score),
            ],
        };
    }

    Node SettingsPage(PbSettings s)
    {
        var scales = new Div { Class = "bar" };
        foreach (int scale in FontScales)
        {
            int value = scale;
            scales.Children.Add(Btn($"{scale}%", () => SetSettings((ref PbSettings x) => x.FontScale = value),
                accent: s.FontScale == scale));
        }
        return new Div
        {
            Class = "column",
            Children =
            [
                Toggle("Dark theme", s.Dark, v => SetSettings((ref PbSettings x) => x.Dark = v)),
                Toggle("Compact density", s.Compact, v => SetSettings((ref PbSettings x) => x.Compact = v)),
                Toggle("Animations", s.Animations, v => SetSettings((ref PbSettings x) => x.Animations = v)),
                new Text("Window material"),
                BackdropChoices(s),
                Toggle("Preview beside editor", s.ShowPreview, v => SetSettings((ref PbSettings x) => x.ShowPreview = v)),
                new Text("Font scale"),
                scales,
            ],
        };
    }

    /// <summary>Solid, Mica, Mica Alt or Acrylic as a row of Fluent buttons, the chosen one in the accent style; Solid turns
    /// the backdrop setting off.</summary>
    Div BackdropChoices(PbSettings s)
    {
        var bar = new Div { Class = "bar indent" };
        bar.Children.Add(Btn("Solid", () => SetSettings((ref PbSettings x) => x.Mica = 0), accent: s.Mica == 0));
        var names = WorkbenchApplication.BackdropNames;
        for (int i = 0; i < names.Length; i++)
        {
            int kind = i;
            bar.Children.Add(Btn(names[i], () =>
            {
                WorkbenchApplication.ChooseBackdrop(Core, kind);
                SetSettings((ref PbSettings x) => x.Mica = 1);
            }, accent: s.Mica != 0 && WorkbenchApplication.BackdropIndex == i));
        }
        return bar;
    }

    delegate void SettingsEdit(ref PbSettings settings);

    void SetSettings(SettingsEdit edit)
    {
        var s = Core.Settings;
        edit(ref s);
        Core.Settings = s;
        // The app's own choice, not Windows': without it Fluent follows the system and a light app got dark controls.
        if (_root is not null)
        {
            FluentTheme.SetVariant(_root, s.Dark != 0 ? FluentThemeVariant.Dark : FluentThemeVariant.Light);
            AwA.Arc.ArcTheme.SetDark(_root, s.Dark != 0);
        }
        WorkbenchApplication.ApplyBackdrop(Core);
        Refresh();
    }

    /// <summary>A labelled AwAUI Fluent toggle switch bound to one 0/1 setting.</summary>
    static Node Toggle(string label, int value, Action<int> set) => new Div
    {
        Class = "bar",
        Children =
        [
            new ToggleSwitchCtl { IsChecked = value != 0, AriaLabel = label, IsCheckedChanged = on => set(on ? 1 : 0) },
            new Text(label),
        ],
    };

    delegate void GalleryEdit(ref PbGallery gallery);

    void SetGallery(GalleryEdit edit)
    {
        var g = Core.Gallery;
        edit(ref g);
        Core.Gallery = g;
        Refresh();
    }

    const int ChoiceList = 0, TabList = 2, BranchList = 3, MenuList = 4, ToolList = 5, LeafList = 6;

    /// <summary>Gallery label lists, read from the core once (they are constants there).</summary>
    static readonly string[]?[] LabelCache = new string[LeafList + 3][];

    static string[] Labels(int list) => LabelCache[list] ??= LoadLabels(list);

    static string[] LoadLabels(int list)
    {
        var names = new System.Collections.Generic.List<string>();
        while (Core.GalleryLabel(list, names.Count) is { Length: > 0 } name) names.Add(name);
        return [.. names];
    }

    Div Group(string title, params Node[] items)
    {
        var group = new Div { Class = "group", Children = [new Text(title) { Class = "muted" }] };
        foreach (var item in items) group.Children.Add(item);
        return group;
    }

    Div Choices(int list, int current, Action<int> pick)
    {
        var bar = new Div { Class = "bar" };
        var names = Labels(list);
        for (int i = 0; i < names.Length; i++)
        {
            int value = i;
            bar.Children.Add(Btn(names[i], () => pick(value), accent: current == i));
        }
        return bar;
    }

    Node ControlsPage()
    {
        var g = Core.Gallery;
        var page = new Div
        {
            Class = "gallery",
            Children =
            [
                new Text($"Clicks {g.Clicks} · slider {g.Slider} · number {g.Number} · progress {g.Progress}") { Class = "muted" },
                new Div { Class = "cards", Children = [Basics(g), Values(g), Navigation(g), Layers(g)] },
            ],
        };
        if (g.ModalOpen != 0)
        {
            page.Children.Add(new Div
            {
                Class = "modal",
                Children =
                [
                    new Div
                    {
                        Class = "dialog",
                        Children =
                        [
                            new Text("A modal dialog. Escape or Close dismisses it."),
                            Btn("Close", () => SetGallery((ref PbGallery x) => x.ModalOpen = 0), accent: true),
                        ],
                    },
                ],
            });
        }
        return page;
    }

    Div Basics(PbGallery g) => Group("Buttons and toggles",
        new Div
        {
            Class = "bar",
            Children = [Btn("Click me", () => SetGallery((ref PbGallery x) => x.Clicks++), accent: true), new Text($"{g.Clicks} clicks")],
        },
        Toggle("Switch", g.SwitchOn, v => SetGallery((ref PbGallery x) => x.SwitchOn = v)),
        new Div
        {
            Class = "bar",
            Children =
            [
                new CheckBoxCtl
                {
                    IsChecked = g.Checked != 0,
                    AriaLabel = "Check box",
                    IsCheckedChanged = v => SetGallery((ref PbGallery x) => x.Checked = v == true ? 1 : 0),
                },
                new Text("Check box"),
            ],
        },
        Choices(RadioList, g.Radio, v => SetGallery((ref PbGallery x) => x.Radio = v)),
        Choices(ToolList, g.Tool, v => SetGallery((ref PbGallery x) => x.Tool = x.Tool == v ? -1 : v)));

    Div Values(PbGallery g) => Group("Values",
        new SliderCtl
        {
            Minimum = 0,
            Maximum = 100,
            Value = g.Slider,
            ValueChanged = v => SetGallery((ref PbGallery x) => x.Slider = (int)Math.Round(v)),
        },
        Choices(ChoiceList, g.Choice, v => SetGallery((ref PbGallery x) => x.Choice = v)),
        new TextBoxCtl
        {
            Watermark = "Text",
            Text = Core.GalleryText(g),
            TextChanged = v => SetGallery((ref PbGallery x) => Core.SetGalleryText(ref x, v)),
        },
        Stepper(g.Number.ToString(), d => SetGallery((ref PbGallery x) => x.Number += d)),
        Stepper(Core.GalleryDate(g), d => SetGallery((ref PbGallery x) => x.DateDay += d)),
        new Div
        {
            Class = "bar",
            Children =
            [
                new ProgressBarCtl { Class = "grow", Minimum = 0, Maximum = 100, Value = g.Progress },
                Btn("+25%", () => SetGallery((ref PbGallery x) => x.Progress = x.Progress >= 100 ? 0 : x.Progress + 25)),
            ],
        });

    Div Stepper(string value, Action<int> step) => new()
    {
        Class = "bar",
        Children = [Btn("−", () => step(-1)), new Text(value), Btn("+", () => step(1))],
    };

    unsafe Div Navigation(PbGallery g)
    {
        var tabs = Labels(TabList);
        var tree = new Div { Class = "column" };
        var branches = Labels(BranchList);
        for (int i = 0; i < branches.Length; i++)
        {
            int b = i;
            bool open = g.BranchOpen[i] != 0;
            tree.Children.Add(Btn($"{(open ? "▾" : "▸")} {branches[i]}",
                () => SetGallery((ref PbGallery x) => x.BranchOpen[b] = x.BranchOpen[b] != 0 ? 0 : 1)));
            if (!open) continue;
            foreach (var leaf in Labels(LeafList + i)) tree.Children.Add(new Text(leaf) { Class = "leaf" });
        }
        return Group("Navigation",
            Choices(TabList, g.Tab, v => SetGallery((ref PbGallery x) => x.Tab = v)),
            new Text($"{tabs[Math.Clamp(g.Tab, 0, tabs.Length - 1)]} settings"),
            tree);
    }

    Div Layers(PbGallery g)
    {
        var menu = Labels(MenuList);
        string picked = g.MenuChoice >= 0 && g.MenuChoice < menu.Length ? menu[g.MenuChoice] : "none";
        var group = Group("Layers",
            Btn(g.PopoverOpen != 0 ? "Close popover" : "Open popover",
                () => SetGallery((ref PbGallery x) => x.PopoverOpen = x.PopoverOpen != 0 ? 0 : 1), accent: g.PopoverOpen != 0));
        if (g.PopoverOpen != 0) group.Children.Add(new Text("A popover anchored to its button.") { Class = "popover" });
        group.Children.Add(new Div
        {
            Class = "bar",
            Children =
            [
                Btn("Menu ▾", () => SetGallery((ref PbGallery x) => x.MenuOpen = x.MenuOpen != 0 ? 0 : 1), accent: g.MenuOpen != 0),
                new Text($"Picked: {picked}") { Class = "muted" },
            ],
        });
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
            group.Children.Add(new Div
            {
                Class = "bar toast",
                Children = [new Text(toast), Btn("Dismiss", () => SetGallery((ref PbGallery x) => Core.SetGalleryToast(ref x, "")))],
            });
        }
        return group;
    }
}
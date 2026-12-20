using AwAUI.Themes.Fluent;
using System;
using AwAUI.Platform;
using AwAUI.UI;
using ButtonCtl = AwAUI.Controls.Button;
using ArcMarkdown = AwA.Arc.Markdown;
using CheckBoxCtl = AwAUI.Controls.CheckBox;
using ItemsRepeaterCtl = AwAUI.Controls.ItemsRepeater;
using TextBoxCtl = AwAUI.Controls.TextBox;

namespace PulseBench.AwAUI;

/// <summary>
/// Root of the Workbench UI. All state lives in the shared Rust core; this component only keeps the text of the
/// inputs and a revision counter that it bumps after a core change to rebuild the visible tree.
/// </summary>
public sealed partial class WorkbenchView : Component
{
    static readonly string[] Pages = ["Notes", "Tasks", "Data Lab", "Settings", "Controls"];
    static readonly TimeSpan AutosaveDelay = TimeSpan.FromMilliseconds(450);
    const double NoteRowHeight = 34;
    const double TaskRowHeight = 40;

    readonly State<int> _rev = new(0);
    string _search = "";
    string _filter = "";
    string _title = "";
    string _body = "";
    bool _presented;
    IDisposable? _saveTimer;
    UIRoot? _root;

    /// <summary>The shared workbench; set once by the application.</summary>
    public Core Core { get; set; } = null!;

    /// <inheritdoc />
    protected override string? GlobalStyleSheet => Styles.Css;

    /// <inheritdoc />
    protected override void OnMount()
    {
        _root = Root;
        if (_root is null) return;
        FluentTheme.SetVariant(_root, Core.Settings.Dark != 0 ? FluentThemeVariant.Dark : FluentThemeVariant.Light);
        // The Markdown preview reads its colours from Arc's design tokens, which follow this, not Fluent.
        AwA.Arc.ArcTheme.SetDark(_root, Core.Settings.Dark != 0);
        _root.Input.PreviewKeyDown += OnKeyDown;
        if (_root.Host is { } host) host.FrameCompleted += OnFrameCompleted;
    }

    /// <inheritdoc />
    protected override void OnUnmount()
    {
        _saveTimer?.Dispose();
        if (_root is null) return;
        _root.Input.PreviewKeyDown -= OnKeyDown;
        if (_root.Host is { } host) host.FrameCompleted -= OnFrameCompleted;
        _root = null;
    }

    void OnFrameCompleted(UIHost host)
    {
        if (_presented) return;
        _presented = true;
        host.FrameCompleted -= OnFrameCompleted;
        Core.FramePresented(WorkbenchApplication.Title);
        WorkbenchApplication.ApplyBackdrop(Core);
    }

    void Refresh() => _rev.Value++;

    void OnKeyDown(KeyEvent e)
    {
        if (!e.DefaultPrevented && e.Key == "Escape")
        {
            var g = Core.Gallery;
            if (!Core.DismissTop(ref g)) return;
            Core.Gallery = g;
            e.PreventDefault();
            Refresh();
            return;
        }
        if (e.DefaultPrevented || (e.Modifiers & KeyModifiers.Control) == 0 || (e.Modifiers & KeyModifiers.Alt) != 0) return;
        int key;
        if (e.Key == "Enter") key = 10;
        else if (e.Key.Length == 1 && char.IsAsciiLetterOrDigit(e.Key[0])) key = char.ToLowerInvariant(e.Key[0]);
        else return;
        var (handled, body) = Core.Shortcut(key, (e.Modifiers & KeyModifiers.Shift) != 0);
        if (!handled) return;
        e.PreventDefault();
        if (body is not null) LoadNote(body);
        if (key == 'd') WorkbenchApplication.ApplyBackdrop(Core);
        Refresh();
    }

    void LoadNote(string body)
    {
        _body = body;
        _title = Core.Current().Title ?? "";
    }

    void OpenNote(string id)
    {
        if (Core.OpenNote(id) is { } body) LoadNote(body);
        Refresh();
    }

    void BodyChanged(string value)
    {
        _body = value;
        Core.Edited(value);
        ScheduleSave();
        if (Core.Settings.ShowPreview != 0) Refresh();
    }

    void ScheduleSave()
    {
        _saveTimer?.Dispose();
        _saveTimer = _root?.Clock?.Schedule(AutosaveDelay, SaveDue);
    }

    void SaveDue()
    {
        _saveTimer = null;
        if (Core.Tick()) Refresh();
        if (Core.HasUnsaved) ScheduleSave();
    }

    /// <inheritdoc />
    protected override Node Build()
    {
        _ = _rev.Value;
        var s = Core.Settings;
        int page = Core.Page;
        var nav = new Div { Class = "nav" };
        for (int i = 0; i < Pages.Length; i++)
        {
            int target = i;
            nav.Children.Add(new ButtonCtl
            {
                IsAccent = i == page,
                AriaLabel = Pages[i],
                OnClick = _ => { Core.Show(target); Refresh(); },
                Children = [new Text(FluentIcons.Pages[i]) { Class = "icon" }, new Text(Pages[i])],
            });
        }
        nav.Children.Add(new Div { Class = "grow" });
        nav.Children.Add(Toggle(s.Dark != 0 ? "Dark" : "Light", s.Dark, v => SetSettings((ref PbSettings x) => x.Dark = v)));
        Node body = page switch
        {
            0 => NotesPage(s),
            1 => TasksPage(),
            2 => DataPage(),
            3 => SettingsPage(s),
            _ => ControlsPage(),
        };
        return new Div
        {
            Class = Cx("shell", ("dark", s.Dark != 0), ("compact", s.Compact != 0), ("mica", s.Mica != 0)),
            Style = $"font-size:{14 * s.FontScale / 100}px",
            Children = [nav, new Div { Class = "page", Children = [body] }, new Text(Core.Status) { Class = "status" }],
        };
    }

    /// <summary>AwAUI's Fluent button: the accent style when <paramref name="accent"/>, else the standard one.</summary>
    static ButtonCtl Btn(string label, Action action, bool accent = false) => new()
    {
        IsAccent = accent,
        OnClick = _ => action(),
        Children = [new Text(label)],
    };

    Node NotesPage(PbSettings s)
    {
        var list = new ItemsRepeaterCtl
        {
            Class = "list",
            ItemsSource = new IndexList(Core.NoteCount),
            ItemHeight = NoteRowHeight,
            EstimatedItemHeight = NoteRowHeight,
            ItemKey = i => NoteKey((int)i!),
            ItemTemplate = i => NoteRow((int)i!),
        };
        var side = new Div
        {
            Class = "side",
            Children =
            [
                new Div
                {
                    Class = "bar",
                    Children =
                    [
                        new TextBoxCtl
                        {
                            Class = "grow",
                            Watermark = "Search notes",
                            Text = _search,
                            TextChanged = v => { _search = v; Core.Search(v); Refresh(); },
                        },
                        Btn("New", () => { if (Core.NewNote() is { } b) LoadNote(b); Refresh(); }),
                    ],
                },
                list,
            ],
        };
        return new Div { Class = "split", Children = [side, Editor(s)] };
    }

    Node NoteRow(int index)
    {
        var head = Core.NoteAt(index);
        bool open = head.Id == Core.Current().Id;
        return new Div
        {
            Class = Cx("row", ("selected", open)),
            TabIndex = 0,
            AriaLabel = head.Title,
            // Opens on press: a refresh between press and release replaces the row, and the click is then dropped.
            OnPointerDown = _ => OpenNote(head.Id),
            OnClick = _ => { if (head.Id != Core.Current().Id) OpenNote(head.Id); },
            Children = [new Text(head.Title) { Class = "grow" }, new Text(head.Folder) { Class = "muted" }],
        };
    }

    Node Editor(PbSettings s)
    {
        if (Core.Current().Id is null) return new Div { Class = "editor", Children = [new Text("Select or create a note")] };
        var editor = new Div
        {
            Class = "editor",
            Children =
            [
                new Div
                {
                    Class = "bar",
                    Children =
                    [
                        new TextBoxCtl { Class = "grow", Text = _title, TextChanged = v => _title = v },
                        Btn("Save title", () => { Core.Rename(_title); Refresh(); }),
                        Btn("Archive", () => { Core.Archive(); _body = ""; _title = ""; Refresh(); }),
                    ],
                },
                // Editor and preview each sit in their own clipped pane, side by side; the preview scrolls on its own.
                Panes(s),
            ],
        };
        return editor;
    }

    Div Panes(PbSettings s)
    {
        var panes = new Div
        {
            Class = "panes",
            Children =
            [
                new Div
                {
                    Class = "pane",
                    Children = [new TextBoxCtl { Class = "body", AcceptsReturn = true, Text = _body, TextChanged = BodyChanged }],
                },
            ],
        };
        if (s.ShowPreview != 0)
        {
            panes.Children.Add(new Div
            {
                Class = "pane preview",
                Children = [new ArcMarkdown { Text = _body, FontSize = 14, OpensLinks = false }],
            });
        }
        return panes;
    }

    /// <summary>A note row's key: its id and whether it is open, so a refresh keeps the rows that did not change.</summary>
    object NoteKey(int index)
    {
        var head = Core.NoteAt(index);
        return (head.Id, head.Id == Core.Current().Id);
    }

    object VersionKey(int index) => ((long)_rev.Peek() << 32) | (uint)index;
}

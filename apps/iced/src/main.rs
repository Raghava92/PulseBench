//! PulseBench Workbench, Iced contender.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use iced::widget::{
    button, checkbox, column, container, mouse_area, pick_list, progress_bar, radio, row,
    scrollable, slider, stack, text, text_editor, text_input, toggler, tooltip, Column, Row,
};
use iced::{Element, Font, Length, Subscription, Task, Theme};
use pulsebench_core::app::FONT_SCALES;
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::markdown::{self, Block, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{action_for, help_line, Action};
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use pulsebench_fluent::{tokens, Icon};
use pulsebench_material::{self as material, WindowMaterial};
use std::time::Duration;

const CANDIDATE: &str = "iced";
const TITLE: &str = "PulseBench Workbench (Iced)";
/// Toolkit setting holding the window material chosen while the backdrop setting is on.
const MATERIAL_KEY: &str = "iced.material";
const SEARCH_ID: &str = "search";
const EDITOR_ID: &str = "note-source";
const ROW_HEIGHT: f32 = 30.0;
const OVERSCAN: usize = 6;
const COLUMN_WIDTHS: [f32; 7] = [60.0, 220.0, 110.0, 90.0, 110.0, 60.0, 80.0];
const TICK: Duration = Duration::from_millis(200);
/// Whether the wgpu surface composites with alpha so Mica shows in the
/// client area; set from the stage 5 screenshot.
const CLIENT_ALPHA: bool = true;

/// The three virtualised lists; each keeps its own scroll position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Notes,
    Tasks,
    Rows,
}

/// What a scrollable last reported: offset from the top and viewport height.
#[derive(Debug, Clone, Copy)]
struct Scroll {
    offset: f32,
    height: f32,
}

impl Default for Scroll {
    fn default() -> Self {
        // Until the first scroll event the viewport height is unknown; a
        // tall guess draws enough rows to fill any window.
        Self {
            offset: 0.0,
            height: 1_200.0,
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    Ready,
    /// The window was opened or focused: the material can now be applied.
    Shown,
    /// Escape: close the gallery's top layer.
    Escape,
    Tick,
    Show(Page),
    Query(String),
    Open(String),
    NewNote,
    Edit(text_editor::Action),
    Title(String),
    Rename,
    Archive,
    Filter(TaskFilter),
    CompleteVisible,
    Toggle(usize),
    Priority(usize),
    Due(usize, i32),
    RowFilter(String),
    Sort(SortKey),
    Dark(bool),
    Scrolled(List, f32, f32),
    Shortcut(Action),
    Compact(bool),
    FontScale(u16),
    Animations(bool),
    Material(WindowMaterial),
    Tray(bool),
    Split(bool),
    Gallery(G),
}

/// A change made by one of the gallery's controls.
#[derive(Debug, Clone)]
enum G {
    Click,
    Switch(bool),
    Check(bool),
    Radio(usize),
    Slider(i32),
    Choice(&'static str),
    Text(String),
    Number(i32),
    Date(i32),
    Tab(usize),
    Branch(usize),
    Tool(usize),
    Popover(bool),
    Menu(bool),
    MenuPick(usize),
    Modal(bool),
    Toast(bool),
}

struct App {
    wb: Workbench,
    query: String,
    title: String,
    row_filter: String,
    content: text_editor::Content,
    preview: Vec<Block>,
    notes_scroll: Scroll,
    tasks_scroll: Scroll,
    rows_scroll: Scroll,
    /// The (mica, dark) pair last applied to the window, once it was found.
    material: Option<(WindowMaterial, bool)>,
}

thread_local! {
    /// The Workbench `main` opened to pick the renderer, handed to `boot` (which Iced calls once).
    static OPENED: std::cell::RefCell<Option<Workbench>> = const { std::cell::RefCell::new(None) };
}

/// Opens the Workbench; without its database the application has nothing to show.
fn open_workbench() -> Workbench {
    match Workbench::open(CANDIDATE) {
        Ok(wb) => wb,
        Err(error) => {
            eprintln!("cannot open the workbench: {error}");
            std::process::exit(1);
        }
    }
}

fn boot() -> (App, Task<Message>) {
    let wb = OPENED.with(|slot| slot.borrow_mut().take()).unwrap_or_else(open_workbench);
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let app = App {
        wb,
        query: String::new(),
        title: String::new(),
        row_filter: String::new(),
        content: text_editor::Content::new(),
        preview: Vec::new(),
        notes_scroll: Scroll::default(),
        tasks_scroll: Scroll::default(),
        rows_scroll: Scroll::default(),
        material: None,
    };
    // The search box owns the keyboard at startup.
    let focus = iced::widget::operation::focus(SEARCH_ID);
    (app, Task::batch([focus, Task::done(Message::Ready)]))
}

impl App {
    fn load(&mut self, body: &str) {
        self.preview = markdown::parse(body);
        self.content = text_editor::Content::with_text(body);
        self.title = self
            .wb
            .current
            .as_ref()
            .map(|head| head.title.clone())
            .unwrap_or_default();
    }

    fn scroll_mut(&mut self, list: List) -> &mut Scroll {
        match list {
            List::Notes => &mut self.notes_scroll,
            List::Tasks => &mut self.tasks_scroll,
            List::Rows => &mut self.rows_scroll,
        }
    }
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    let task = if let Message::Shortcut(action) = message {
        match app.wb.apply(action) {
            Effect::OpenEditor(body) => {
                app.load(&body);
                iced::widget::operation::focus(EDITOR_ID)
            }
            Effect::Redraw => Task::none(),
        }
    } else {
        handle(app, message);
        Task::none()
    };
    sync_material(app);
    task
}

/// The material the settings ask for: Solid while the backdrop setting is off.
fn window_material(wb: &Workbench) -> WindowMaterial {
    WindowMaterial::resolve(wb.mica, wb.toolkit_setting(MATERIAL_KEY).as_deref())
}

/// Stage 5: applies the window material and theme settings to the window whenever they
/// differ from what was last applied. Waits until the window is shown.
fn sync_material(app: &mut App) {
    let want = (window_material(&app.wb), app.wb.dark);
    if app.material == Some(want) || material::own_window(TITLE).is_none() {
        return;
    }
    let detail = material::apply_material(TITLE, want.0, want.1, CLIENT_ALPHA);
    app.wb.material_applied(detail);
    app.material = Some(want);
}

fn handle(app: &mut App, message: Message) {
    match message {
        Message::Shortcut(_) | Message::Shown => {}
        Message::Escape => {
            app.wb.dismiss_top();
        }
        // Iced exposes no after-present hook to application code; this
        // message is delivered once the runtime is processing events.
        Message::Ready => app.wb.frame_presented("first-update"),
        Message::Tick => {
            app.wb.tick();
        }
        Message::Show(page) => app.wb.show(page),
        Message::Query(query) => {
            app.wb.search(&query);
            app.query = query;
            app.notes_scroll = Scroll::default();
        }
        Message::Open(id) => {
            if let Some(body) = app.wb.open_note(&id) {
                app.load(&body);
            }
        }
        Message::NewNote => {
            if let Some(body) = app.wb.new_note() {
                app.load(&body);
            }
        }
        Message::Edit(action) => {
            let edits = action.is_edit();
            app.content.perform(action);
            if edits {
                let body = app.content.text();
                app.preview = markdown::parse(&body);
                app.wb.edited(body);
            }
        }
        Message::Title(title) => app.title = title,
        Message::Rename => app.wb.rename_current(&app.title),
        Message::Archive => {
            app.wb.archive_current();
            if app.wb.current.is_none() {
                app.load("");
            }
        }
        Message::Filter(filter) => {
            app.wb.set_task_filter(filter);
            app.tasks_scroll = Scroll::default();
        }
        Message::CompleteVisible => app.wb.complete_visible(),
        Message::Toggle(index) => app.wb.toggle_task(index),
        Message::Priority(index) => app.wb.cycle_priority(index),
        Message::Due(index, days) => app.wb.shift_due(index, days),
        Message::RowFilter(filter) => {
            app.wb.filter_rows(&filter);
            app.row_filter = filter;
            app.rows_scroll = Scroll::default();
        }
        Message::Sort(key) => app.wb.sort_rows(key),
        Message::Dark(dark) => app.wb.set_dark(dark),
        Message::Compact(on) => app.wb.set_compact(on),
        Message::FontScale(scale) => app.wb.set_font_scale(scale),
        Message::Animations(on) => app.wb.set_animations(on),
        Message::Material(choice) => {
            app.wb.set_mica(choice != WindowMaterial::Solid);
            if choice != WindowMaterial::Solid {
                app.wb.set_toolkit_setting(MATERIAL_KEY, choice.key());
            }
        }
        Message::Tray(on) => app.wb.set_minimise_to_tray(on),
        Message::Split(on) => app.wb.set_show_preview(on),
        Message::Gallery(change) => gallery_update(&mut app.wb.gallery, change),
        Message::Scrolled(list, offset, height) => {
            *app.scroll_mut(list) = Scroll { offset, height };
        }
    }
}

fn spacer<'a>(height: f32) -> Element<'a, Message> {
    container(text("")).height(Length::Fixed(height)).into()
}

/// The first and one-past-last row to build for a scroll position.
fn window(scroll: Scroll, count: usize) -> (usize, usize) {
    let first = ((scroll.offset.max(0.0) / ROW_HEIGHT) as usize)
        .saturating_sub(OVERSCAN)
        .min(count);
    let visible = (scroll.height.max(0.0) / ROW_HEIGHT) as usize + 2 * OVERSCAN + 1;
    (first, first.saturating_add(visible).min(count))
}


/// A list that builds only the rows near the viewport; spacers above and
/// below keep the scrollbar proportional to `count`. Rows are keyed by
/// index, so a row that stays in view keeps its widget state (its shaped
/// text) while the window slides; only rows entering view are shaped.
fn virtual_list<'a>(
    list: List,
    scroll: Scroll,
    count: usize,
    build: impl Fn(usize) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let (first, last) = window(scroll, count);
    let rows = (first..last).map(|index| container(build(index)).height(Length::Fixed(ROW_HEIGHT)).into());
    let above = std::iter::once(spacer(first as f32 * ROW_HEIGHT));
    let below = std::iter::once(spacer((count - last) as f32 * ROW_HEIGHT));
    scrollable(Column::with_children(above.chain(rows).chain(below)))
        .on_scroll(move |viewport| {
            Message::Scrolled(
                list,
                viewport.absolute_offset().y,
                viewport.bounds().height,
            )
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn preview(blocks: &[Block]) -> Element<'_, Message> {
    let mut out: Column<'_, Message> = column![].spacing(6);
    for block in blocks {
        let item: Element<'_, Message> = match block {
            Block::Heading { level, spans } => text(markdown::plain(spans))
                .size(28.0 - f32::from(*level) * 2.0)
                .into(),
            Block::Paragraph(spans) => text(markdown::plain(spans)).into(),
            Block::ListItem {
                depth,
                marker,
                spans,
            } => {
                let bullet = match marker {
                    Marker::Bullet => "•".to_string(),
                    Marker::Number(n) => format!("{n}."),
                    Marker::Check(true) => "☑".to_string(),
                    Marker::Check(false) => "☐".to_string(),
                };
                row![
                    container(text("")).width(Length::Fixed(f32::from(*depth) * 16.0)),
                    text(bullet),
                    text(markdown::plain(spans)),
                ]
                .spacing(6)
                .into()
            }
            Block::Code { text: code, .. } => text(code.as_str()).font(Font::MONOSPACE).into(),
            Block::Table { header, rows } => {
                let line = |cells: &[String]| -> Element<'_, Message> {
                    let mut cells_row: Row<'_, Message> = row![].spacing(12);
                    for cell in cells {
                        cells_row = cells_row
                            .push(container(text(cell.clone())).width(Length::Fixed(140.0)));
                    }
                    cells_row.into()
                };
                let mut table: Column<'_, Message> = column![line(header)].spacing(2);
                for cells in rows {
                    table = table.push(line(cells));
                }
                table.into()
            }
            Block::Rule => text("────────────").into(),
        };
        out = out.push(item);
    }
    scrollable(out)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn notes(app: &App) -> Element<'_, Message> {
    let current = app.wb.current.as_ref().map(|head| head.id.as_str());
    let list = virtual_list(List::Notes, app.notes_scroll, app.wb.heads.len(), |index| {
        let head = &app.wb.heads[index];
        // Fluent list rows: clear at rest, the subtle selected fill for the open note, so the material
        // shows through instead of a wall of accent buttons.
        let selected = current == Some(head.id.as_str());
        button(text(format!("{}  ·  {}", head.title, head.folder)))
            .style(fluent::subtle(selected))
            .on_press(Message::Open(head.id.clone()))
            .width(Length::Fill)
            .into()
    });
    let left = column![button("New note").style(fluent::accent).on_press(Message::NewNote), list]
        .spacing(6)
        .width(Length::Fixed(300.0));

    let right: Element<'_, Message> = if app.wb.current.is_some() {
        column![
            row![
                text_input("Title", &app.title)
                    .on_input(Message::Title)
                    .on_submit(Message::Rename)
                    .width(Length::Fixed(320.0)),
                button("Rename").style(fluent::standard).on_press(Message::Rename),
                button("Archive").style(fluent::standard).on_press(Message::Archive),
            ]
            .spacing(8),
            {
                let editor = text_editor(&app.content)
                    .id(EDITOR_ID)
                    .on_action(Message::Edit)
                    .height(Length::Fill);
                if app.wb.show_preview {
                    row![editor, preview(&app.preview)]
                        .spacing(8)
                        .height(Length::Fill)
                } else {
                    row![editor].height(Length::Fill)
                }
            },
        ]
        .spacing(8)
        .into()
    } else {
        text("Select a note").into()
    };
    row![left, right].spacing(8).into()
}

fn tasks(app: &App) -> Element<'_, Message> {
    let mut filters: Row<'_, Message> = row![].spacing(6);
    for filter in TaskFilter::ALL {
        let style = if app.wb.task_filter == filter { fluent::accent } else { fluent::standard };
        filters = filters.push(button(text(filter.label())).style(style).on_press(Message::Filter(filter)));
    }
    filters = filters.push(fluent::icon_button(Icon::Checkmark, "Complete visible").on_press(Message::CompleteVisible));

    let visible = app.wb.visible_tasks();
    let count = visible.len();
    let selected = app.wb.selected_index();
    let list = virtual_list(List::Tasks, app.tasks_scroll, count, move |position| {
        let index = visible[position];
        let task = &app.wb.tasks[index];
        let done = task.status == Status::Done;
        let check = button(fluent::icon(Icon::Checkmark))
            .padding([6.0, 8.0])
            .style(if done { fluent::accent } else { fluent::standard })
            .on_press(Message::Toggle(index));
        let reminder = if task.reminder_day.is_some() { fluent::icon(Icon::Info) } else { text("").into() };
        let line = row![
            check,
            button(row![fluent::icon(Icon::Flag), text(task.priority.label())].spacing(6))
                .style(fluent::standard)
                .on_press(Message::Priority(index)),
            fluent::icon_only(Icon::ChevronLeft).on_press(Message::Due(index, -1)),
            text(Workbench::due_label(task)).width(Length::Fixed(96.0)),
            fluent::icon_only(Icon::ChevronRight).on_press(Message::Due(index, 1)),
            reminder,
            text(task.title.as_str()).width(Length::Fill),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        // The selected task: the subtle selection fill and accent pill of a Fluent list row.
        fluent::nav_row(line, selected == Some(index))
    });
    column![filters, list].spacing(8).into()
}

fn data(app: &App) -> Element<'_, Message> {
    let filter = text_input("Filter rows", &app.row_filter)
        .on_input(Message::RowFilter)
        .width(Length::Fixed(260.0));

    let mut chart: Row<'_, Message> = row![].spacing(16);
    for (name, sum) in app.wb.category_totals() {
        chart = chart.push(text(format!("{name}: {}", money(sum))));
    }

    let (sort_key, descending) = app.wb.sort();
    let mut header: Row<'_, Message> = row![].spacing(4);
    for (key, width) in SortKey::ALL.into_iter().zip(COLUMN_WIDTHS) {
        let arrow = match (key == sort_key, descending) {
            (true, false) => " ▲",
            (true, true) => " ▼",
            (false, _) => "",
        };
        header = header.push(
            button(text(format!("{}{arrow}", key.label())))
                .style(fluent::subtle(false))
                .on_press(Message::Sort(key))
                .width(Length::Fixed(width)),
        );
    }

    let count = app.wb.row_order.len();
    let list = virtual_list(List::Rows, app.rows_scroll, count, |position| {
        let Some(data_row) = app.wb.row_at(position) else {
            return text("").into();
        };
        let cells = [
            data_row.id.to_string(),
            data_row.name.clone(),
            data_row.category.clone(),
            data_row.region.clone(),
            money(data_row.amount_cents),
            data_row.quantity.to_string(),
            score(data_row.score_milli),
        ];
        let mut line: Row<'_, Message> = row![].spacing(4);
        for (cell, width) in cells.into_iter().zip(COLUMN_WIDTHS) {
            line = line.push(container(text(cell)).width(Length::Fixed(width)));
        }
        line.into()
    });
    column![filter, chart, header, list].spacing(8).into()
}

fn settings(app: &App) -> Element<'_, Message> {
    let wb = &app.wb;
    let chosen = window_material(wb);
    let mut materials: Row<'_, Message> = row![text("Window material")].spacing(8);
    for choice in WindowMaterial::ALL {
        let style = if choice == chosen { fluent::accent } else { fluent::standard };
        materials = materials.push(button(text(choice.label())).style(style).on_press(Message::Material(choice)));
    }
    let mut scales: Row<'_, Message> = row![text("Font scale")].spacing(8);
    for scale in FONT_SCALES {
        let style = if wb.font_scale == scale { fluent::accent } else { fluent::standard };
        scales = scales.push(button(text(format!("{scale}%"))).style(style).on_press(Message::FontScale(scale)));
    }
    column![
        text("Appearance").size(20),
        checkbox(wb.dark).label("Dark theme").on_toggle(Message::Dark),
        checkbox(wb.compact).label("Compact density").on_toggle(Message::Compact),
        scales,
        checkbox(wb.animations).label("Animations").on_toggle(Message::Animations),
        materials,
        tooltip(
            checkbox(wb.minimise_to_tray).label("Minimise to tray").on_toggle(Message::Tray),
            text("Minimising hides the window; the tray icon brings it back"),
            tooltip::Position::Right,
        ),
        checkbox(wb.show_preview)
            .label("Show preview beside the editor")
            .on_toggle(Message::Split),
        text("Keyboard shortcuts").size(20),
        text(help_line()),
    ]
    .spacing(wb.spacing() + 4.0)
    .into()
}

fn gallery_update(g: &mut Gallery, change: G) {
    match change {
        G::Click => g.clicks += 1,
        G::Switch(on) => g.switch_on = on,
        G::Check(on) => g.checked = on,
        G::Radio(i) => g.radio = i,
        G::Slider(v) => g.slider = v,
        G::Choice(label) => {
            g.choice = gallery::CHOICES.iter().position(|c| *c == label).unwrap_or(0);
        }
        G::Text(t) => g.text = t,
        G::Number(n) => g.number = n,
        G::Date(d) => g.date_day = d,
        G::Tab(i) => g.tab = i,
        G::Branch(i) => {
            if let Some(open) = g.tree_open.get_mut(i) {
                *open = !*open;
            }
        }
        G::Tool(i) => g.tool = Some(i),
        G::Popover(on) => g.popover_open = on,
        G::Menu(on) => g.menu_open = on,
        G::MenuPick(i) => {
            g.menu_choice = Some(i);
            g.menu_open = false;
        }
        G::Modal(on) => g.modal_open = on,
        G::Toast(on) => {
            if on {
                g.notify("Saved to Inbox");
            } else {
                g.toast = None;
            }
        }
    }
    g.clamp();
}

fn labelled<'a>(label: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![container(text(label)).width(Length::Fixed(110.0)), control.into()]
        .spacing(12)
        .into()
}

fn gallery_inputs(g: &Gallery) -> Column<'_, Message> {
    let gm = Message::Gallery;
    let mut radios: Row<'_, Message> = row![].spacing(12);
    for (i, label) in gallery::RADIOS.iter().enumerate() {
        radios = radios.push(radio(*label, i, Some(g.radio), move |i| gm(G::Radio(i))));
    }
    column![
        labelled(
            "Button",
            button(text(format!("Pressed {} times", g.clicks))).style(fluent::standard).on_press(gm(G::Click)),
        ),
        labelled(
            "Icon button",
            tooltip(
                button("⭐").style(fluent::standard).on_press(gm(G::Click)),
                text("Favourite (icon button)"),
                tooltip::Position::Right,
            ),
        ),
        labelled(
            "Switch",
            toggler(g.switch_on).on_toggle(move |on| gm(G::Switch(on))),
        ),
        labelled(
            "Checkbox",
            checkbox(g.checked)
                .label("Remember me")
                .on_toggle(move |on| gm(G::Check(on))),
        ),
        labelled("Radio", radios),
        labelled(
            "Slider",
            slider(0..=gallery::SLIDER_MAX, g.slider, move |v| gm(G::Slider(v))).width(240),
        ),
        labelled(
            "Dropdown",
            pick_list(
                &gallery::CHOICES[..],
                Some(gallery::CHOICES[g.choice]),
                move |c| gm(G::Choice(c)),
            ),
        ),
        labelled(
            "Text",
            text_input("Type here", &g.text)
                .on_input(move |t| gm(G::Text(t)))
                .width(240),
        ),
        labelled(
            "Number",
            row![
                button("−").style(fluent::standard).on_press(gm(G::Number(g.number - 1))),
                text(g.number.to_string()),
                button("+").style(fluent::standard).on_press(gm(G::Number(g.number + 1))),
            ]
            .spacing(8),
        ),
        labelled(
            "Date",
            row![
                button("◀").style(fluent::standard).on_press(gm(G::Date(g.date_day - 1))),
                text(g.date_label()),
                button("▶").style(fluent::standard).on_press(gm(G::Date(g.date_day + 1))),
            ]
            .spacing(8),
        ),
        labelled(
            "Progress",
            progress_bar(0.0..=100.0, g.progress as f32).length(240),
        ),
    ]
    .spacing(8)
}

fn gallery_structure(g: &Gallery) -> Column<'_, Message> {
    let gm = Message::Gallery;
    let mut toolbar: Row<'_, Message> = row![].spacing(4);
    for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
        let label = if g.tool == Some(i) {
            format!("● {tool}")
        } else {
            (*tool).to_string()
        };
        toolbar = toolbar.push(tooltip(
            button(text(label)).style(fluent::standard).on_press(gm(G::Tool(i))),
            text(format!("Toolbar: {tool}")),
            tooltip::Position::Bottom,
        ));
    }
    let mut tabs: Row<'_, Message> = row![].spacing(4);
    for (i, tab) in gallery::TABS.iter().enumerate() {
        let label = if g.tab == i {
            format!("● {tab}")
        } else {
            (*tab).to_string()
        };
        tabs = tabs.push(button(text(label)).style(fluent::standard).on_press(gm(G::Tab(i))));
    }
    let mut outline: Column<'_, Message> = column![].spacing(2);
    for (branch, (name, leaves)) in gallery::TREE.iter().enumerate() {
        let open = g.tree_open[branch];
        let arrow = if open { "▾" } else { "▸" };
        outline = outline.push(button(text(format!("{arrow} {name}"))).style(fluent::standard).on_press(gm(G::Branch(branch))));
        if open {
            for leaf in *leaves {
                outline = outline.push(text(format!("      {leaf}")));
            }
        }
    }
    let mut actions: Row<'_, Message> = row![
        button("Popover").style(fluent::standard).on_press(gm(G::Popover(!g.popover_open))),
        mouse_area(button("Right-click me").style(fluent::standard)).on_right_press(gm(G::Menu(true))),
        button("Open dialog").style(fluent::standard).on_press(gm(G::Modal(true))),
        button("Show toast").style(fluent::standard).on_press(gm(G::Toast(true))),
    ]
    .spacing(8);
    if let Some(i) = g.menu_choice {
        actions = actions.push(text(format!("Menu: {}", gallery::MENU[i])));
    }
    column![
        toolbar,
        tabs,
        text(format!("{} tab content", gallery::TABS[g.tab])),
        outline,
        actions
    ]
    .spacing(10)
}

/// A floating card for the popover, menu, dialog and toast layers.
fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(12)
        .style(container::bordered_box)
        .into()
}

fn controls(app: &App) -> Element<'_, Message> {
    let g = &app.wb.gallery;
    let gm = Message::Gallery;
    let base = scrollable(
        column![
            text("Controls & accessibility").size(20),
            gallery_inputs(g),
            gallery_structure(g),
        ]
        .spacing(16),
    )
    .height(Length::Fill);
    let mut layers: Vec<Element<'_, Message>> = vec![base.into()];
    if g.popover_open {
        layers.push(
            container(card(column![
                text("A popover anchored to its button"),
                button("Close").style(fluent::standard).on_press(gm(G::Popover(false))),
            ]
            .spacing(6)))
            .padding(iced::Padding::new(0.0).top(560.0).left(0.0))
            .into(),
        );
    }
    if g.menu_open {
        let mut menu: Column<'_, Message> = column![].spacing(2);
        for (i, entry) in gallery::MENU.iter().enumerate() {
            menu = menu.push(button(*entry).style(fluent::subtle(false)).on_press(gm(G::MenuPick(i))).width(140));
        }
        layers.push(
            container(card(menu))
                .padding(iced::Padding::new(0.0).top(560.0).left(100.0))
                .into(),
        );
    }
    if g.modal_open {
        layers.push(
            container(card(column![
                text("Dialog").size(20),
                text("A modal dialog: Escape or Close dismisses it."),
                button("Close").style(fluent::standard).on_press(gm(G::Modal(false))),
            ]
            .spacing(8)))
            .center(Length::Fill)
            .into(),
        );
    }
    if let Some(message) = &g.toast {
        layers.push(
            container(card(row![
                text(message.as_str()),
                button("✕").style(fluent::standard).on_press(gm(G::Toast(false))),
            ]
            .spacing(8)))
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
            .into(),
        );
    }
    stack(layers).into()
}

fn view(app: &App) -> Element<'_, Message> {
    let mut nav: Column<'_, Message> = column![text("PulseBench").size(20).font(Font::with_name(tokens::FONT_DISPLAY))]
        .spacing(4);
    for page in Page::ALL {
        nav = nav.push(fluent::nav_item(fluent::page_icon(page), page.label(), app.wb.page == page, Message::Show(page)));
    }
    nav = nav.push(text(app.wb.status.as_str()).size(12));
    nav = nav.push(text(help_line()).size(11));

    let search = text_input("Search notes", &app.query)
        .id(SEARCH_ID)
        .on_input(Message::Query);
    let page = match app.wb.page {
        Page::Notes => notes(app),
        Page::Tasks => tasks(app),
        Page::Data => data(app),
        Page::Settings => settings(app),
        Page::Controls => controls(app),
    };
    row![
        container(nav).width(Length::Fixed(180.0)).padding(12),
        column![search, page].spacing(8).padding(8),
    ]
    .into()
}

/// The shared keyboard contract, read from every key press whether or not
/// a widget captured it.
fn on_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    use iced::keyboard::{key::Named, Event, Key};
    if let iced::Event::Window(iced::window::Event::Opened { .. } | iced::window::Event::Focused) = event {
        return Some(Message::Shown);
    }
    let iced::Event::Keyboard(Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    if modifiers.alt() {
        return None;
    }
    if matches!(key.as_ref(), Key::Named(Named::Escape)) && modifiers.is_empty() {
        return Some(Message::Escape);
    }
    let key = match key.as_ref() {
        Key::Named(Named::Enter) => '\n',
        Key::Character(chars) => chars.chars().next()?,
        _ => return None,
    };
    action_for(key, modifiers.control(), modifiers.shift()).map(Message::Shortcut)
}

fn subscription(app: &App) -> Subscription<Message> {
    let keys = iced::event::listen_with(on_event);
    if app.wb.has_unsaved() {
        Subscription::batch([keys, iced::time::every(TICK).map(|_| Message::Tick)])
    } else {
        // Nothing pending: no timer, no idle wakeups.
        keys
    }
}

fn theme(app: &App) -> Theme {
    fluent::theme(app.wb.dark)
}

/// The window background: the theme's own, translucent over Mica.
fn style(app: &App, theme: &Theme) -> iced::theme::Style {
    use iced::theme::Base;
    let mut style = theme.base();
    if app.wb.mica {
        // Mica UI: the root is clear, so the system material is the window's surface.
        style.background_color = iced::Color::TRANSPARENT;
    }
    style
}

/// wgpu backend Iced starts with unless `WGPU_BACKEND` is already set.
/// Stage 6: iced_wgpu otherwise creates Vulkan, DX12 and GL instances and
/// enumerates every adapter; pinning the one it drew with cut the time to a
/// visible window from 1444 to 786 ms (hub S01, 3 runs).
const WGPU_BACKEND: &str = "vulkan";

/// Renderer Iced starts with unless `ICED_BACKEND` is already set.
/// Stage 8 A/B (hub S01 x3, S20 x1): tiny-skia showed the window in 125 ms
/// against 777 ms and held 12 against 200 MiB private, at 30 against 36 fps
/// while wheel-scrolling 10k rows (see docs/PulseBench_Final_Report.docx).
const ICED_BACKEND: &str = "tiny-skia";

mod fluent;

fn main() -> iced::Result {
    // A windowed release build has no console, so a panic message goes to panic.txt in the data folder.
    if let Some(dir) = std::env::var_os("PULSEBENCH_DATA_DIR") {
        let file = std::path::PathBuf::from(dir).join("panic.txt");
        std::panic::set_hook(Box::new(move |info| {
            let _ = std::fs::write(&file, format!("{info}\n{}", std::backtrace::Backtrace::force_capture()));
        }));
    }
    // tiny-skia for every material: its pixels go to the window's GDI surface, where clear pixels show the
    // backdrop once the frame is extended. wgpu on Vulkan presents opaque, so a backdrop showed black
    // (user screenshot, 17 Dec).
    let wb = open_workbench();
    let renderer = ICED_BACKEND;
    OPENED.with(|slot| *slot.borrow_mut() = Some(wb));
    // Edition 2021: set_var is safe here; no other thread exists yet.
    if std::env::var_os("ICED_BACKEND").is_none() {
        std::env::set_var("ICED_BACKEND", renderer);
    }
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", WGPU_BACKEND);
    }
    iced::application(boot, update, view)
        .title(TITLE)
        .subscription(subscription)
        .theme(theme)
        // Stage 5: a surface with alpha, so Mica can show through; the
        // background stays opaque while the setting is off.
        .transparent(true)
        .style(style)
        .scale_factor(|app: &App| f32::from(app.wb.font_scale) / 100.0)
        .run()
}

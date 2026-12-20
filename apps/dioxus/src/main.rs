#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{cell::RefCell, rc::Rc};

use dioxus::prelude::*;
use dioxus_core::Task;
use dioxus_desktop::tao::event::{Event as WindowEvent, WindowEvent as EventKind};
use dioxus_desktop::{Config, LogicalSize, WindowBuilder};
use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use pulsebench_fluent::Icon;
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::markdown::{self, Block, Inline, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{Action, Effect, Page, TaskFilter, Workbench};

mod controls;
#[path = "../../workbench_view.rs"]
mod workbench_view;
use workbench_view::{Area, AREA_COUNT, LIST_ROW_HEIGHT};

const TITLE: &str = "PulseBench Workbench (Dioxus)";
const SEARCH_READY: u8 = 1;
const SHORTCUTS_READY: u8 = 2;

fn main() {
    let wb = Workbench::open("dioxus").expect("open Dioxus Workbench profile");
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let mut dom = VirtualDom::new(app);
    dom.insert_any_root_context(Box::new(Rc::new(RefCell::new(Some(wb)))));
    let config = Config::new()
        .with_menu(None)
        .with_data_directory(pulsebench_core::identity::data_dir("dioxus").join("webview"))
        .with_window(
            // Opaque: a transparent WebView2 window clipped and faded the page (user screenshot, 17 Dec), so the
            // material shows in the title bar only.
            WindowBuilder::new()
                .with_title(TITLE)
                .with_inner_size(LogicalSize::new(1120, 780)),
        );
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("create Dioxus runtime")
        .block_on(async move { dioxus_desktop::launch::launch_virtual_dom(dom, config) });
}

fn material(wb: &mut Workbench) {
    let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, false);
    wb.material_applied(detail);
}

#[derive(Clone, Copy, PartialEq)]
struct Ui {
    wb: Signal<Workbench>,
    revisions: [Signal<u64>; AREA_COUNT],
    readiness: Signal<u8>,
}

impl Ui {
    fn track(self, area: Area) {
        let _ = self.revisions[area as usize].read();
    }

    fn bump(self, area: Area) {
        let mut revision = self.revisions[area as usize];
        *revision.write() += 1;
    }

    fn ready(mut self, stage: u8) {
        let previous = *self.readiness.peek();
        let current = previous | stage;
        if current != previous {
            self.readiness.set(current);
            if current == (SEARCH_READY | SHORTCUTS_READY) {
                self.wb.write().input_ready();
            }
        }
    }

    fn update<T>(mut self, area: Area, f: impl FnOnce(&mut Workbench) -> T) -> T {
        let (result, page_changed) = {
            let mut wb = self.wb.write();
            let page = wb.page;
            let result = f(&mut wb);
            (result, wb.page != page)
        };
        if !matches!(area, Area::Page | Area::Status) {
            self.bump(area);
        }
        if page_changed {
            self.bump(Area::Page);
        }
        self.bump(Area::Status);
        result
    }
}

fn app() -> Element {
    let wb = use_signal(|| {
        consume_context::<Rc<RefCell<Option<Workbench>>>>()
            .borrow_mut()
            .take()
            .expect("load initial Workbench")
    });
    let ui = Ui { wb, readiness: use_signal(|| 0), revisions: [
        use_signal(|| 0), use_signal(|| 0), use_signal(|| 0), use_signal(|| 0),
        use_signal(|| 0), use_signal(|| 0), use_signal(|| 0),
    ] };
    shell(ui)
}

fn shell(ui: Ui) -> Element {
    let mut wb = ui.wb;
    let mut body = use_signal(String::new);
    let mut focus = use_signal(|| false);
    let mut pending_save = use_signal(|| None::<Task>);
    let desktop = dioxus_desktop::use_window();
    dioxus_desktop::use_wry_event_handler(move |event, _| {
        if let WindowEvent::WindowEvent { window_id, event, .. } = event {
            if *window_id == desktop.window.id() {
                match event {
                    EventKind::CloseRequested => { wb.write().flush(); }
                    EventKind::Focused(true) => {
                        let _ = desktop.webview.focus();
                    }
                    _ => {}
                }
            }
        }
    });

    let state = ui.wb.peek();
    ui.track(Area::Page);
    ui.track(Area::Settings);
    let page = state.page;
    let class = if state.dark { "workbench dark" } else { "workbench" };

    let style = format!(
        "font-size:{}%;--padding:{}px;--motion:{}ms",
        state.font_scale,
        if state.compact { 4 } else { 8 },
        if state.animations { 100 } else { 0 }
    );
    let apply = use_callback(move |action: Action| {
        let effect = ui.update(Area::for_action(action), |wb| {
            let effect = wb.apply(action);
            if matches!(action, Action::ToggleTheme) {
                material(wb);
            }
            effect
        });
        if let Effect::OpenEditor(text) = effect {
            body.set(text);
            focus.set(true);
        }
    });
    use_future(move || receive_shortcuts(ui, apply));
    rsx! {
        style { {include_str!("workbench.css")} }
        main {
            class,
            style,
            nav {
                for tab in Page::ALL {
                    button {
                        class: if page == tab { "active" } else { "" },
                        onclick: move |_| ui.update(Area::for_action(Action::Show(tab)), |wb| wb.show(tab)),
                        span { class: "icon", "{Icon::page_glyph(tab as usize)}" }
                        "{tab.label()}"
                    }
                }
            }
            section {
                class: "page",
                match page {
                    Page::Notes => rsx! {
                        Notes {
                            ui, body, focus,
                            on_new: move |_| apply.call(Action::NewNote),
                            on_edit: move |text: String| {
                                body.set(text.clone());
                                wb.write().edited(text);
                                if let Some(previous) = pending_save.write().take() {
                                    previous.cancel();
                                }
                                let task = spawn(async move {
                                    tokio::time::sleep(AUTOSAVE_CHECK_DELAY).await;
                                    if wb.write().tick() { ui.bump(Area::Status); }
                                    pending_save.set(None);
                                });
                                pending_save.set(Some(task));
                            },
                        }
                    },
                    Page::Tasks => rsx! { Tasks { ui } },
                    Page::Data => rsx! { DataLab { ui } },
                    Page::Settings => rsx! { Settings { ui } },
                    Page::Controls => rsx! { controls::Controls { ui } },
                }
            }
            StatusLine { ui }
        }
    }
}

async fn receive_shortcuts(ui: Ui, apply: Callback<Action>) {
    let bindings = Action::ALL.map(|action| {
        let (key, _, shift) = action.chord();
        let key = if key == '\n' { "enter".to_owned() } else { key.to_string() };
        (key, shift)
    });
    let trace = matches!(std::env::var("PULSEBENCH_INPUT_TRACE").as_deref(), Ok("1"));
    let mut channel = document::eval(include_str!("shortcuts.js"));
    if channel.send((bindings, trace)).is_err() {
        return;
    }
    while let Ok((index, detail)) = channel.recv::<(i32, Option<String>)>().await {
        match index {
            -3 if trace => eprintln!("dioxus-input pid={} {}", std::process::id(), detail.unwrap_or_default()),
            -2 => ui.ready(SHORTCUTS_READY),
            -1 => ui.update(Area::Gallery, |wb| { wb.dismiss_top(); wb.escape_seen(); }),
            index => {
                if let Some(action) = Action::ALL.get(index as usize) {
                    apply.call(*action);
                }
            }
        }
    }
}

#[component]
fn StatusLine(ui: Ui) -> Element {
    ui.track(Area::Status);
    let state = ui.wb.peek();
    rsx! { footer { role: "status", "{state.status}" } }
}

#[component]
fn Notes(
    ui: Ui,
    mut body: Signal<String>,
    mut focus: Signal<bool>,
    on_new: EventHandler<()>,
    on_edit: EventHandler<String>,
) -> Element {
    ui.track(Area::Notes);
    let desktop = dioxus_desktop::use_window();
    let state = ui.wb.peek();
    let mut title = use_signal(String::new);
    let mut renaming = use_signal(|| false);
    let on_open = use_callback(move |id: String| {
        if let Some(text) = ui.update(Area::Notes, |wb| wb.open_note(&id)) {
            body.set(text);
            focus.set(true);
            renaming.set(false);
        }
    });
    rsx! {
        div { class: "notes",
            aside {
                div { class: "line",
                    input {
                        id: "note-search",
                        "aria-label": "Search notes",
                        placeholder: "Search notes",
                        initial_value: "{state.query}",
                        oninput: move |e| ui.update(Area::Notes, |wb| wb.search(&e.value())),
                        onmounted: move |_| {
                            let desktop = desktop.clone();
                            spawn(async move {
                                if *ui.readiness.peek() & SEARCH_READY == 0 && desktop.window.is_focused() {
                                    let _ = desktop.webview.focus();
                                }
                                if !*focus.peek() {
                                    focus_note_search(ui).await;
                                }
                            });
                        },
                    }
                    button { onclick: move |_| on_new.call(()), "New" }
                }
                VirtualList {
                    label: ("note-list", "Notes"), ui, area: Area::Notes,
                    count: state.heads.len(), row_height: LIST_ROW_HEIGHT,
                    render: move |index| note_row(ui, index, on_open),
                }
            }
            if let Some(note) = state.current.as_ref() {
                div { class: "note",
                    div { class: "line",
                        if renaming() {
                            input {
                                "aria-label": "Note title",
                                value: "{title}",
                                oninput: move |e| title.set(e.value()),
                            }
                            button {
                                onclick: move |_| {
                                    ui.update(Area::Notes, |wb| wb.rename_current(&title()));
                                    renaming.set(false);
                                },
                                "Save title"
                            }
                        } else {
                            strong { "{note.title}" }
                            button {
                                onclick: {
                                    let original = note.title.clone();
                                    move |_| {
                                        title.set(original.clone());
                                        renaming.set(true);
                                    }
                                },
                                "Rename"
                            }
                        }
                        button {
                            onclick: move |_| {
                                ui.update(Area::Notes, Workbench::archive_current);
                                body.set(String::new());
                                renaming.set(false);
                            },
                            "Archive"
                        }
                    }
                    EditorPanes { key: "{note.id}", ui, body, focus, on_edit }
                }
            } else {
                p { "Select a note or start a new one." }
            }
        }
    }
}

async fn focus_note_search(mut ui: Ui) {
    if *ui.readiness.peek() & SEARCH_READY == 0 {
        let mut wb = ui.wb.write();
        material(&mut wb);
        wb.first_frame("search-mounted");
    }
    let result = document::eval(r#"
        if (!document.hasFocus()) {
            await new Promise(resolve => window.addEventListener('focus', resolve, { once: true }));
        }
        const search = document.getElementById('note-search');
        search?.focus();
        return document.hasFocus() && search !== null && document.activeElement === search;
    "#).join::<bool>().await;
    if matches!(result, Ok(true)) {
        ui.ready(SEARCH_READY);
    }
}

fn note_row(ui: Ui, index: usize, on_open: EventHandler<String>) -> Element {
    let state = ui.wb.peek();
    let Some(note) = state.heads.get(index) else { return rsx! {} };
    let id = note.id.clone();
    let active = state.current.as_ref().is_some_and(|current| current.id == id);
    rsx! {
        button {
            key: "{note.id}",
            class: if active { "active" } else { "" },
            onclick: move |_| on_open.call(id.clone()),
            "{note.title}"
        }
    }
}

#[component]
fn EditorPanes(
    ui: Ui,
    body: Signal<String>,
    mut focus: Signal<bool>,
    on_edit: EventHandler<String>,
) -> Element {
    ui.track(Area::Settings);
    let show_preview = ui.wb.peek().show_preview;
    let initial_text = use_hook(|| (*body.peek()).clone());
    let mut mounted = use_signal(|| false);
    use_effect(move || {
        if mounted() && focus() {
            spawn(async move {
                let result = document::eval(r#"
                    const editor = document.getElementById('note-editor');
                    editor?.focus();
                    return editor !== null && document.activeElement === editor;
                "#).join::<bool>().await;
                if matches!(result, Ok(true)) {
                    focus.set(false);
                }
            });
        }
    });
    rsx! {
    div { class: "panes",
        textarea {
            id: "note-editor",
            "aria-label": "Markdown source",
            spellcheck: "false",
            initial_value: "{initial_text}",
            onmounted: move |_| mounted.set(true),
            oninput: move |e| on_edit.call(e.value()),
        }
        if show_preview {
            Preview { body }
        }
    }
    }
}

fn spans(items: &[Inline]) -> Element {
    rsx! {
        for item in items {
            match item {
                Inline::Text(text) => rsx! { "{text}" },
                Inline::Bold(text) => rsx! { strong { "{text}" } },
                Inline::Italic(text) => rsx! { em { "{text}" } },
                Inline::Code(text) => rsx! { code { "{text}" } },
                Inline::Link { label, .. } => rsx! { u { "{label}" } },
            }
        }
    }
}

#[component]
fn Preview(body: Signal<String>) -> Element {
    let blocks = use_memo(move || markdown::parse(&body.read()));
    rsx! {
        article { class: "preview", "aria-label": "Markdown preview",
            for block in blocks.read().iter() {
                match block {
                    Block::Heading { level, spans: items } => {
                        let size = 1.55 - f32::from(*level) * 0.12;
                        rsx! {
                            div { role: "heading", "aria-level": "{level}",
                                style: "font-size:{size}em;font-weight:bold", {spans(items)}
                            }
                        }
                    }
                    Block::Paragraph(items) => rsx! { p { {spans(items)} } },
                    Block::ListItem { depth, marker, spans: items } => {
                        let indent = usize::from(*depth) * 16;
                        let bullet = match marker {
                            Marker::Bullet => "•".to_string(),
                            Marker::Check(true) => "☑".to_string(),
                            Marker::Check(false) => "☐".to_string(),
                            Marker::Number(n) => format!("{n}."),
                        };
                        rsx! { div { style: "margin-left:{indent}px", "{bullet} ", {spans(items)} } }
                    }
                    Block::Code { text, .. } => rsx! { pre { code { "{text}" } } },
                    Block::Rule => rsx! { hr {} },
                    Block::Table { header, rows } => rsx! {
                        table {
                            thead { tr { for cell in header { th { "{cell}" } } } }
                            tbody { for row in rows { tr { for cell in row { td { "{cell}" } } } } }
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn Tasks(ui: Ui) -> Element {
    ui.track(Area::Tasks);
    let order = use_memo(move || {
        ui.track(Area::Tasks);
        ui.wb.peek().visible_tasks()
    });
    let count = order.read().len();
    let state = ui.wb.peek();
    rsx! {
        div { class: "line",
            for filter in TaskFilter::ALL {
                button {
                    class: if state.task_filter == filter { "active" } else { "" },
                    onclick: move |_| ui.update(Area::Tasks, |wb| wb.set_task_filter(filter)),
                    "{filter.label()}"
                }
            }
            button {
                onclick: move |_| { ui.update(Area::Tasks, |wb| wb.apply(Action::CompleteVisible)); },
                "Complete visible"
            }
        }
        VirtualList { label: ("task-list", "Tasks"), ui, area: Area::Tasks, count, row_height: LIST_ROW_HEIGHT,
            render: move |position| {
                let index = order.peek().get(position).copied();
                index.map_or_else(|| rsx! {}, |index| task_row(ui, index, position))
            },
        }
    }
}

fn task_row(ui: Ui, index: usize, position: usize) -> Element {
    let state = ui.wb.peek();
    let Some(task) = state.tasks.get(index) else { return rsx! {} };
    let priority = task.priority.label();
    let due = Workbench::due_label(task);
    let selected = state.selected_task == position;
    rsx! {
        div { class: if selected { "line active" } else { "line" }, key: "{task.id}",
            input {
                r#type: "checkbox", "aria-label": "Complete task",
                checked: task.status == pulsebench_core::Status::Done,
                onchange: move |_| ui.update(Area::Tasks, |wb| wb.toggle_task(index)),
            }
            span { class: "stretch", title: "{task.title}", "{task.title}" }
            button { onclick: move |_| ui.update(Area::Tasks, |wb| wb.cycle_priority(index)), "{priority}" }
            span { "{due}" }
            button { onclick: move |_| ui.update(Area::Tasks, |wb| wb.shift_due(index, -1)), "− day" }
            button { onclick: move |_| ui.update(Area::Tasks, |wb| wb.shift_due(index, 1)), "+ day" }
            if task.reminder_day.is_some() { span { title: "Reminder", "◷" } }
        }
    }
}

#[component]
fn DataLab(ui: Ui) -> Element {
    ui.track(Area::Rows);
    ui.track(Area::Settings);
    let totals = use_memo(move || {
        ui.track(Area::Rows);
        ui.wb.peek().category_totals()
    });
    let state = ui.wb.peek();
    let (sorted, descending) = state.sort();
    let row_height = state.row_height();
    rsx! {
        input {
            "aria-label": "Filter rows", placeholder: "Filter rows", value: "{state.row_filter()}",
            oninput: move |e| ui.update(Area::Rows, |wb| wb.filter_rows(&e.value())),
        }
        div { class: "line totals",
            for (category, cents) in totals.read().iter() { span { "{category}: {money(*cents)}" } }
        }
        div { class: "data-row",
            for key in SortKey::ALL {
                button { onclick: move |_| ui.update(Area::Rows, |wb| wb.sort_rows(key)),
                    "{key.label()}"
                    if key == sorted { if descending { " ▼" } else { " ▲" } }
                }
            }
        }
        VirtualList { label: ("data-scroll", "Data Lab rows"), ui, area: Area::Rows, count: state.row_order.len(), row_height,
            render: move |index| data_row(ui, index),
        }
    }
}

fn data_row(ui: Ui, index: usize) -> Element {
    let state = ui.wb.peek();
    let Some(r) = state.row_at(index) else { return rsx! {} };
    rsx! {
        div { class: "data-row", key: "{r.id}",
            span { "{r.id}" } span { "{r.name}" } span { "{r.category}" }
            span { "{r.region}" } span { "{money(r.amount_cents)}" }
            span { "{r.quantity}" } span { "{score(r.score_milli)}" }
        }
    }
}

#[component]
fn VirtualList(
    label: (&'static str, &'static str),
    ui: Ui,
    area: Area,
    count: usize,
    row_height: f32,
    render: Callback<usize, Element>,
) -> Element {
    let (class, name) = label;
    ui.track(area);
    let mut viewport = use_signal(|| (0.0_f64, 0.0_f64));
    let (top, height) = viewport();
    let row = f64::from(row_height);
    let visible = (height / row).ceil() as usize + 1;
    let first = ((top / row) as usize).min(count.saturating_sub(visible));
    let start = first.saturating_sub(2);
    let end = first.saturating_add(visible).saturating_add(2).min(count);
    let extent = row * count as f64;
    let offset = row * start as f64;
    rsx! {
        div { class: "virtual-list {class}",
            role: "region", "aria-label": name,
            onresize: move |event| {
                if let Ok(size) = event.get_content_box_size() {
                    let (top, _) = *viewport.peek();
                    viewport.set((top, size.height));
                }
            },
            onscroll: move |event| {
                let next = (event.scroll_top(), f64::from(event.client_height()));
                let prev = *viewport.peek();
                if (next.0 / row).floor() != (prev.0 / row).floor() || next.1 != prev.1 {
                    viewport.set(next);
                }
            },
            div { style: "height:{extent}px;position:relative",
                div { style: "position:absolute;inset-inline:0;top:{offset}px",
                    for index in start..end {
                        div { key: "{index}", class: "virtual-row", style: "height:{row_height}px", {render.call(index)} }
                    }
                }
            }
        }
    }
}

#[component]
fn Settings(ui: Ui) -> Element {
    ui.track(Area::Settings);
    let state = ui.wb.peek();
    rsx! {
        div { class: "settings",
            Setting { label: "Dark theme", enabled: state.dark, change: move |on| {
                ui.update(Area::Settings, |wb| { wb.set_dark(on); material(wb); });
            } }
            Setting { label: "Compact density", enabled: state.compact,
                change: move |on| ui.update(Area::Settings, |wb| wb.set_compact(on))
            }
            Setting { label: "Animations", enabled: state.animations,
                change: move |on| ui.update(Area::Settings, |wb| wb.set_animations(on))
            }
            Setting { label: "Mica", enabled: chosen_material(&state) == WindowMaterial::Mica, change: move |on| {
                ui.update(Area::Settings, |wb| { choose_material(wb, pick(on, WindowMaterial::Mica)); material(wb); });
            } }
            Setting { label: "Mica Alt", enabled: chosen_material(&state) == WindowMaterial::MicaAlt, change: move |on| {
                ui.update(Area::Settings, |wb| { choose_material(wb, pick(on, WindowMaterial::MicaAlt)); material(wb); });
            } }
            Setting { label: "Acrylic", enabled: chosen_material(&state) == WindowMaterial::Acrylic, change: move |on| {
                ui.update(Area::Settings, |wb| { choose_material(wb, pick(on, WindowMaterial::Acrylic)); material(wb); });
            } }

            Setting { label: "Minimise to tray", enabled: state.minimise_to_tray,
                change: move |on| ui.update(Area::Settings, |wb| wb.set_minimise_to_tray(on))
            }
            Setting { label: "Preview beside editor", enabled: state.show_preview,
                change: move |on| ui.update(Area::Settings, |wb| wb.set_show_preview(on))
            }
            label { "Font scale "
                select {
                    value: "{state.font_scale}",
                    onchange: move |e| {
                        if let Ok(scale) = e.value().parse() { ui.update(Area::Settings, |wb| wb.set_font_scale(scale)); }
                    },
                    for scale in FONT_SCALES { option { value: "{scale}", "{scale}%" } }
                }
            }
            h3 { "Keyboard shortcuts" }
            ul {
                for action in Action::ALL {
                    {
                        let (chord, _, shifted) = action.chord();
                        let shift = if shifted { "Shift+" } else { "" };
                        let key = if chord == '\n' { "Enter".to_string() } else { chord.to_ascii_uppercase().to_string() };
                        rsx! { li { "Ctrl+{shift}{key} · {action.name()}" } }
                    }
                }
            }
        }
    }
}

#[component]
fn Setting(label: &'static str, enabled: bool, change: EventHandler<bool>) -> Element {
    rsx! {
        label { input { r#type: "checkbox", checked: enabled, onchange: move |e| change.call(e.checked()) } " {label}" }
    }
}

/// The material a backdrop toggle row asks for: its own kind when switched on, Solid when switched off.
fn pick(on: bool, kind: WindowMaterial) -> WindowMaterial {
    if on { kind } else { WindowMaterial::Solid }
}

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::gallery::TOUR;
use pulsebench_core::shortcut::help_line;
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{action_for, Action, Effect, Page, TaskFilter, Workbench};
use zgui::prelude::*;
use zgui::reactive::{RenderEffect, UnsyncCallback};
use zgui::runtime::{FrameProbe, Window};
use zgui_ui::prelude::*;
use zgui_ui_tokens::prelude::*;

#[path = "../../workbench_view.rs"]
mod workbench_view;
use workbench_view::{Area, AREA_COUNT, LIST_ROW_HEIGHT};

const TITLE: &str = "PulseBench Workbench (ZGUI)";
type Shared = Rc<RefCell<Workbench>>;

struct Ready {
    wb: Shared,
    issued: Cell<bool>,
}

impl FrameProbe for Ready {
    fn frame_ended(&self, _: &Window) {
        if self.issued.replace(true) {
            return;
        }
        let mut wb = self.wb.borrow_mut();
        material(&mut wb);
        wb.frame_presented("frame-ended");
    }
}

fn main() -> Result<(), zgui::Error> {
    // Direct3D 12 only: the default set also lets zgui reach OpenGL. A value the user set wins.
    if std::env::var_os("ZGUI_BACKENDS").is_none() {
        std::env::set_var("ZGUI_BACKENDS", "dx12");
    }
    let wb = Workbench::open("zgui").expect("open ZGUI Workbench profile");
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let wb = Rc::new(RefCell::new(wb));
    app()
        .with_title(TITLE)
        .with_size(1120.0, 780.0)
        .with_stylesheet(include_str!("workbench.css"))
        .with_probe(Rc::new(Ready {
            wb: wb.clone(),
            issued: Cell::new(false),
        }))
        .run(move || root(wb.clone()))
}

fn material(wb: &mut Workbench) {
    let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, false);
    wb.material_applied(detail);
}

#[derive(Clone)]
struct Ui {
    wb: Shared,
    revisions: [RwSignal<u64, LocalStorage>; AREA_COUNT],
    task_order: Rc<RefCell<Vec<usize>>>,
    page: RwSignal<Page, LocalStorage>,
    note: RwSignal<Option<String>, LocalStorage>,
    body: RwSignal<String, LocalStorage>,
    filter: RwSignal<String, LocalStorage>,
    editor: NodeRef,
    timer: Rc<RefCell<Option<zgui::view::time::TimeoutHandle>>>,
}

impl Ui {
    fn update(&self, area: Area, f: impl FnOnce(&mut Workbench)) {
        f(&mut self.wb.borrow_mut());
        self.sync(area);
    }

    fn sync(&self, area: Area) {
        if matches!(area, Area::Tasks) {
            *self.task_order.borrow_mut() = self.wb.borrow().visible_tasks();
        }
        let page = self.wb.borrow().page;
        if page != self.page.get_untracked() {
            self.page.set(page);
        }
        if !matches!(area, Area::Page | Area::Status) {
            self.bump(area);
        }
        self.bump(Area::Status);
    }

    fn bump(&self, area: Area) {
        self.revisions[area as usize].update(|value| *value += 1);
    }

    fn track(&self, area: Area) {
        let _ = self.revisions[area as usize].get();
    }

    fn apply(&self, action: Action) {
        let effect = self.wb.borrow_mut().apply(action);
        if let Effect::OpenEditor(body) = effect {
            self.set_note(body);
        }
        if matches!(action, Action::ToggleTheme) {
            material(&mut self.wb.borrow_mut());
        }
        if matches!(action, Action::RowFilterNext) {
            self.filter.set(self.wb.borrow().row_filter().to_owned());
        }
        self.sync(Area::for_action(action));
    }

    fn set_note(&self, body: String) {
        let id = self.wb.borrow().current.as_ref().map(|n| n.id.clone());
        self.body.set(body);
        self.note.set(id);
        self.editor.focus();
    }
}

fn root(wb: Shared) -> impl IntoView {
    let task_order = Rc::new(RefCell::new(wb.borrow().visible_tasks()));
    let ui = Ui {
        task_order,
        wb,
        page: RwSignal::new_local(Page::Notes),
        revisions: std::array::from_fn(|_| RwSignal::new_local(0)),
        note: RwSignal::new_local(None),
        body: RwSignal::new_local(String::new()),
        filter: RwSignal::new_local(String::new()),
        editor: NodeRef::new(),
        timer: Rc::new(RefCell::new(None)),
    };
    let close = ui.wb.clone();
    let guard = on_close_request(move || {
        close.borrow_mut().flush();
        CloseResponse::Close
    });
    on_cleanup_local(move || drop(guard));
    let kind = ui.clone();
    let font = ui.clone();
    let font = Signal::derive_local(move || {
        font.track(Area::Settings);
        font.wb.borrow().font_scale
    });
    let status = ui.clone();
    let keyboard = ui.clone();
    let theme = ui.clone();
    let keys = NodeRef::new();
    let registration = RenderEffect::new(move |_| keys.get().and_then(|_| keys.window_shortcut()));
    on_cleanup_local(move || drop(registration));
    let page = ui.page;
    let nav = Page::ALL
        .map(|page| {
            let ui = ui.clone();
            nav_click(page, move || ui.apply(Action::Show(page))).into_view()
        })
        .into_iter()
        .collect::<Vec<_>>();
    view! {
        ThemeProvider(scheme = Signal::derive_local(move || {
            theme.track(Area::Settings);
            if theme.wb.borrow().dark { ColorScheme::Dark } else { ColorScheme::Light }
        })) {
            column(class = "workbench", node_ref = keys,
                class:font_small = move || font.get() == 90,
                class:font_large = move || font.get() == 110,
                class:font_extra_large = move || font.get() == 125,
                class:compact = move || { kind.track(Area::Settings); kind.wb.borrow().compact },
                on:key_down = move |event| {
                    if event.key == Key::Named(NamedKey::Escape) {
                        keyboard.update(Area::Gallery, |w| { w.dismiss_top(); w.escape_seen(); });
                        return;
                    }
                    let mods = event.modifiers;
                    let key = match &event.key_without_modifiers {
                        Key::Named(NamedKey::Enter) => Some('\n'),
                        Key::Character(text) if text.as_str().len() == 1 => text.as_str().chars().next(),
                        _ => None,
                    };
                    if !mods.alt() && !mods.meta() {
                        if let Some(action) = key.and_then(|c| action_for(c, mods.control(), mods.shift())) {
                            event.prevent_default();
                            event.stop_propagation();
                            keyboard.apply(action);
                        }
                    }
                }) {
                row(class = "toolbar") { {nav} }
                column(class = "page") {
                    {{move || match page.get() {
                        Page::Notes => AnyView::new(notes(ui.clone())),
                        Page::Tasks => AnyView::new(tasks(ui.clone())),
                        Page::Data => AnyView::new(data_lab(ui.clone())),
                        Page::Settings => AnyView::new(settings(ui.clone())),
                        Page::Controls => AnyView::new(controls(ui.clone())),
                    }}}
                }
                text(class = "status") {{move || { status.track(Area::Status); status.wb.borrow().status.clone() }}}
            }
        }
    }
}

fn click(label: impl Into<String>, action: impl Fn() + 'static) -> impl IntoView {
    let label = label.into();
    view! {
        control(class = "button", tabindex = Focus::Sequential, on:click = move |_| action()) {{label}}
    }
}

/// A navigation button: the page's Fluent icon (Segoe Fluent Icons glyph, `.icon` in workbench.css)
/// before its label.
fn nav_click(page: Page, action: impl Fn() + 'static) -> impl IntoView {
    let glyph = pulsebench_fluent::Icon::page_glyph(page as usize).to_string();
    let label = page.label();
    view! {
        control(class = "button nav", tabindex = Focus::Sequential, on:click = move |_| action()) {
            row(class = "nav-item") {
                text(class = "icon") {{glyph}}
                text(class = "nav-label") {{label}}
            }
        }
    }
}

fn notes(ui: Ui) -> impl IntoView {
    let query = RwSignal::new_local(ui.wb.borrow().query.clone());
    let search_node = NodeRef::new();
    focus_when_mounted(search_node.clone());
    let search = ui.clone();
    let search_changed = UnsyncCallback::new(move |text: String| {
        search.update(Area::Notes, |wb| wb.search(&text));
    });
    let new = ui.clone();
    let note = ui.note;
    let list = list_view(ui.clone(), Area::Notes);
    view! {
        row(class = "fill") {
            column(class = "sidebar") {
                row(class = "toolbar") {
                    box() {
                        Input(value = query, label = "Search notes", placeholder = "Search notes",
                            on_change = search_changed, node_ref = search_node)
                    }
                    {click("New", move || new.apply(Action::NewNote))}
                }
                {list}
            }
            column(class = "fill") {
                {{move || match note.get() {
                    Some(_) => AnyView::new(note_editor(ui.clone())),
                    None => AnyView::new(view! { text() {"Select a note or start a new one."} }),
                }}}
            }
        }
    }
}

fn focus_when_mounted(node: NodeRef) {
    let focus = RenderEffect::new(move |_| {
        if node.get().is_some() {
            node.focus();
        }
    });
    on_cleanup_local(move || drop(focus));
}

fn note_editor(ui: Ui) -> impl IntoView {
    let title = RwSignal::new_local(
        ui.wb
            .borrow()
            .current
            .as_ref()
            .map_or(String::new(), |n| n.title.clone()),
    );
    let rename = ui.clone();
    let archive = ui.clone();
    let edit = ui.clone();
    let preview = ui.clone();
    let body = ui.body;
    let editor = ui.editor.clone();
    focus_when_mounted(editor.clone());
    let timers = Timers::current();
    let on_change = UnsyncCallback::new(move |value: String| {
        edit.wb.borrow_mut().edited(value);
        let Some(timers) = &timers else {
            edit.wb.borrow_mut().flush();
            edit.bump(Area::Status);
            return;
        };
        let state = edit.clone();
        *edit.timer.borrow_mut() = Some(timers.set_timeout(AUTOSAVE_CHECK_DELAY, move || {
            if state.wb.borrow_mut().tick() {
                state.bump(Area::Status);
            }
        }));
    });
    view! {
        column(class = "fill") {
            row(class = "toolbar") {
                box() { Input(value = title, label = "Note title") }
                {click("Save title", move || rename.update(Area::Notes, |wb| wb.rename_current(&title.get_untracked())))}
                {click("Archive", move || {
                    archive.update(Area::Notes, Workbench::archive_current);
                    archive.note.set(None);
                })}
            }
            row(class = "fill") {
                Textarea(value = body, label = "Markdown source", class = "editor", on_change = on_change, node_ref = editor)
                scroll(class = "preview", class:hidden = move || { preview.track(Area::Settings); !preview.wb.borrow().show_preview }) {
                    text() {{move || pulsebench_core::markdown::plain_document(&body.get())}}
                }
            }
        }
    }
}

fn tasks(ui: Ui) -> impl IntoView {
    let filters = TaskFilter::ALL
        .map(|filter| {
            let ui = ui.clone();
            click(filter.label(), move || {
                ui.update(Area::Tasks, |wb| wb.set_task_filter(filter))
            })
            .into_view()
        })
        .into_iter()
        .collect::<Vec<_>>();
    let complete = ui.clone();
    let list = list_view(ui, Area::Tasks);
    view! {
        column(class = "fill") {
            row(class = "toolbar") {
                {filters}
                {click("Complete visible", move || complete.apply(Action::CompleteVisible))}
            }
            {list}
        }
    }
}

fn list_view(ui: Ui, area: Area) -> impl IntoView {
    let count = ui.clone();
    let render = move |position: usize| {
        let ui = ui.clone();
        move || {
            ui.track(area);
            match area {
                Area::Notes => note_row(&ui, position),
                _ => task_row(&ui, position),
            }
        }
    };
    view! {
        VirtualList(class = "list", row_size = LIST_ROW_HEIGHT, row = render,
            count = Signal::derive_local(move || {
                count.track(area);
                if matches!(area, Area::Notes) {
                    count.wb.borrow().heads.len()
                } else {
                    count.task_order.borrow().len()
                }
            }))
    }
}

fn note_row(ui: &Ui, position: usize) -> Option<AnyView> {
    let wb = ui.wb.borrow();
    let head = wb.heads.get(position)?;
    let id = head.id.clone();
    let title = head.title.clone();
    drop(wb);
    let ui = ui.clone();
    Some(AnyView::new(click(title, move || {
        let result = ui.wb.borrow_mut().open_note(&id);
        if let Some(body) = result {
            ui.set_note(body);
        }
        ui.sync(Area::Notes);
    })))
}

fn task_row(ui: &Ui, position: usize) -> Option<AnyView> {
    let index = *ui.task_order.borrow().get(position)?;
    let wb = ui.wb.borrow();
    let task = wb.tasks.get(index)?;
    let label = format!(
        "{}{} · {} · {} · {:?}{}",
        if wb.selected_task == position { "› " } else { "" },
        task.title,
        task.priority.label(),
        Workbench::due_label(task),
        task.status,
        if task.reminder_day.is_some() {
            " ◷"
        } else {
            ""
        }
    );
    let toggle = ui.clone();
    let priority = ui.clone();
    let earlier = ui.clone();
    let later = ui.clone();
    Some(AnyView::new(view! {
        row(class = "toolbar") {
            text(class = "fill") {{label}}
            {click("Toggle", move || toggle.update(Area::Tasks, |wb| wb.toggle_task(index)))}
            {click("Priority", move || priority.update(Area::Tasks, |wb| wb.cycle_priority(index)))}
            {click("− day", move || earlier.update(Area::Tasks, |wb| wb.shift_due(index, -1)))}
            {click("+ day", move || later.update(Area::Tasks, |wb| wb.shift_due(index, 1)))}
        }
    }))
}

fn data_lab(ui: Ui) -> impl IntoView {
    let filter = ui.filter;
    let change = ui.clone();
    let on_change =
        UnsyncCallback::new(move |text: String| change.update(Area::Rows, |wb| wb.filter_rows(&text)));
    let header = SortKey::ALL
        .map(|key| {
            let ui = ui.clone();
            click(key.label(), move || ui.update(Area::Rows, |wb| wb.sort_rows(key))).into_view()
        })
        .into_iter()
        .collect::<Vec<_>>();
    let count = ui.clone();
    let totals = ui.clone();
    let size = ui.clone();
    let format_row = move |index: usize| {
        let ui = ui.clone();
        view! { text(class = "data-row") {{move || {
            ui.track(Area::Rows);
            ui.wb.borrow().row_at(index).map_or(String::new(), |r| format!(
                "{:>6}  {:<28} {:<10} {:<8} {:>14} {:>5} {:>8}",
                r.id, r.name, r.category, r.region, money(r.amount_cents), r.quantity, score(r.score_milli)
            ))
        }}} }
    };
    view! {
        column(class = "fill") {
            Input(value = filter, label = "Filter rows", placeholder = "Filter rows", on_change = on_change)
            text() {{move || {
                totals.track(Area::Rows);
                totals.wb.borrow().category_totals().into_iter()
                    .map(|(name, cents)| format!("{name}: {}", money(cents)))
                    .collect::<Vec<_>>().join("   ")
            }}}
            row(class = "toolbar") { {header} }
            VirtualList(
                class = "list", label = "Data Lab rows",
                count = Signal::derive_local(move || { count.track(Area::Rows); count.wb.borrow().row_order.len() }),
                row_size = Signal::derive_local(move || { size.track(Area::Settings); size.wb.borrow().row_height() }),
                row = format_row
            )
        }
    }
}

fn settings(ui: Ui) -> impl IntoView {
    type Toggle = (
        &'static str,
        fn(&Workbench) -> bool,
        fn(&mut Workbench, bool),
    );
    let options: [Toggle; 8] = [
        ("Dark theme", |w| w.dark, Workbench::set_dark),
        ("Compact density", |w| w.compact, Workbench::set_compact),
        ("Animations", |w| w.animations, Workbench::set_animations),
        ("Mica", |w| chosen_material(w) == WindowMaterial::Mica, |w, on| set_kind(w, on, WindowMaterial::Mica)),
        ("Mica Alt", |w| chosen_material(w) == WindowMaterial::MicaAlt, |w, on| set_kind(w, on, WindowMaterial::MicaAlt)),
        ("Acrylic", |w| chosen_material(w) == WindowMaterial::Acrylic, |w, on| set_kind(w, on, WindowMaterial::Acrylic)),
        (
            "Minimise to tray",
            |w| w.minimise_to_tray,
            Workbench::set_minimise_to_tray,
        ),
        (
            "Preview beside editor",
            |w| w.show_preview,
            Workbench::set_show_preview,
        ),
    ];
    let toggles = options.map(|(label, get, set)| {
        let state = ui.clone();
        let press = ui.clone();
        view! {
            control(class = "button", tabindex = Focus::Sequential, on:click = move |_| {
                press.update(Area::Settings, |w| set(w, !get(w)));
                if matches!(label, "Dark theme" | "Mica" | "Mica Alt" | "Acrylic") { material(&mut press.wb.borrow_mut()); }
            }) {
                {{move || {
                    state.track(Area::Settings);
                    format!("{label}: {}", if get(&state.wb.borrow()) { "On" } else { "Off" })
                }}}
            }
        }.into_view()
    }).into_iter().collect::<Vec<_>>();
    let scales = FONT_SCALES
        .map(|scale| {
            let ui = ui.clone();
            click(format!("{scale}%"), move || {
                ui.update(Area::Settings, |w| w.set_font_scale(scale))
            })
            .into_view()
        })
        .into_iter()
        .collect::<Vec<_>>();
    view! {
        column(class = "fill") {
            {toggles}
            row(class = "toolbar") { {scales} }
            text() {{help_line()}}
        }
    }
}

fn controls(ui: Ui) -> impl IntoView {
use pulsebench_core::gallery::TourStep;

    let status = ui.clone();
    let toggle = ui.clone();
    let toggle_set = ui.clone();
    let checked = ui.clone();
    let checked_set = ui.clone();
    let slider = ui.clone();
    let slider_set = ui.clone();
    let progress = ui.clone();
    let switch = Binding::controlled(
        Signal::derive_local(move || {
            toggle.track(Area::Gallery);
            toggle.wb.borrow().gallery.switch_on
        }),
        move |on| toggle_set.update(Area::Gallery, |w| w.gallery.switch_on = on),
    );
    let checkbox = Binding::controlled(
        Signal::derive_local(move || {
            checked.track(Area::Gallery);
            if checked.wb.borrow().gallery.checked {
                Checked::Yes
            } else {
                Checked::No
            }
        }),
        move |on| checked_set.update(Area::Gallery, |w| w.gallery.checked = on == Checked::Yes),
    );
    let value = Binding::controlled(
        Signal::derive_local(move || {
            slider.track(Area::Gallery);
            f64::from(slider.wb.borrow().gallery.slider)
        }),
        move |value: f64| slider_set.update(Area::Gallery, |w| w.gallery.slider = value.round() as i32),
    );
    let steps = TOUR
        .into_iter()
        .filter(|step| {
            !matches!(
                step,
                TourStep::Switch | TourStep::Check | TourStep::SliderUp | TourStep::SliderDown
            )
        })
        .map(|step| {
            let ui = ui.clone();
            click(step.name(), move || ui.update(Area::Gallery, |w| w.gallery.step(step))).into_view()
        })
        .collect::<Vec<_>>();
    view! {
        scroll(class = "list") {
            column() {
                text() {{move || { status.track(Area::Gallery); status.wb.borrow().gallery.summary() }}}
                row(class = "toolbar") {
                    Switch(checked = switch, a11y:label = "Switch")
                    Checkbox(checked = checkbox, a11y:label = "Checkbox")
                    Slider(value = value, class = "gallery-slider", a11y:label = "Slider")
                }
                row() {
                    Progress(class = "gallery-slider", label = "Progress", value = Signal::derive_local(move || {
                        progress.track(Area::Gallery);
                        Some(f64::from(progress.wb.borrow().gallery.progress))
                    }))
                }
                {steps}
            }
        }
    }
}

/// A backdrop toggle row's setter: switched on chooses its own kind, switched off chooses Solid.
fn set_kind(wb: &mut Workbench, on: bool, kind: WindowMaterial) {
    choose_material(wb, if on { kind } else { WindowMaterial::Solid });
}
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    cell::{Cell, OnceCell, RefCell},
    ops::Range,
    rc::Rc,
};

use floem::event::{Event, EventListener, EventPropagation};
use floem::keyboard::{Key, Modifiers, NamedKey};
use floem::peniko::Color;
use floem::reactive::*;
use floem::views::slider::Slider;
use floem::views::*;
use floem::window::WindowConfig;
use floem::{Application, IntoView};
use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use pulsebench_fluent::{Icon, ICON_FONT};
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::markdown::plain_document;
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{action_for, Action, Effect, Page, TaskFilter, Workbench};

#[path = "../../workbench_view.rs"]
mod workbench_view;
use workbench_view::{Area, AREA_COUNT, LIST_ROW_HEIGHT};

const TITLE: &str = "PulseBench Workbench (Floem)";

#[derive(Clone)]
struct Ui {
    wb: Rc<RefCell<Workbench>>,
    revisions: [RwSignal<u64>; AREA_COUNT],
    task_order: Rc<RefCell<Vec<usize>>>,
    page: RwSignal<Page>,
    note: RwSignal<Option<String>>,
    body: RwSignal<String>,
    filter: RwSignal<String>,
    timer: Rc<Cell<Option<floem::action::TimerToken>>>,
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
        if let Effect::OpenEditor(text) = effect {
            self.set_note(text);
        }
        if matches!(action, Action::RowFilterNext) {
            let filter = self.wb.borrow().row_filter().to_owned();
            self.filter.set(filter);
        }
        if matches!(action, Action::ToggleTheme) {
            self.material();
        }
        self.sync(Area::for_action(action));
    }

    fn set_note(&self, text: String) {
        let id = self
            .wb
            .borrow()
            .current
            .as_ref()
            .map(|note| note.id.clone());
        self.body.set(text);
        self.note.set(id);
    }

    fn material(&self) {
        let mut wb = self.wb.borrow_mut();
        let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, false);
        wb.material_applied(detail);
    }

    fn key(&self, key: &Key, mods: Modifiers) -> bool {
        if *key == Key::Named(NamedKey::Escape) {
            self.update(Area::Gallery, |wb| {
                wb.dismiss_top();
                wb.escape_seen();
            });
            return true;
        }
        if !mods.control() || mods.alt() || mods.meta() {
            return false;
        }
        let key = match key {
            Key::Named(NamedKey::Enter) => Some('\n'),
            Key::Character(text) if text.len() == 1 => text.chars().next(),
            _ => None,
        };
        if let Some(action) = key.and_then(|c| action_for(c, true, mods.shift())) {
            self.apply(action);
            return true;
        }
        false
    }
}

fn main() {
    // Direct3D 12 only: floem_renderer otherwise asks wgpu for every backend (Vulkan, GL, DX12)
    // and loads each driver while enumerating. A value the user set wins.
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }
    let wb = Workbench::open("floem").expect("open Floem Workbench profile");
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    Application::new()
        .window(
            move |_| root(wb),
            Some(WindowConfig::default().title(TITLE).size((1120.0, 780.0))),
        )
        .run();
}

fn root(wb: Workbench) -> impl IntoView {
    let task_order = Rc::new(RefCell::new(wb.visible_tasks()));
    let ui = Ui {
        task_order,
        wb: Rc::new(RefCell::new(wb)),
        revisions: std::array::from_fn(|_| create_rw_signal(0)),
        page: create_rw_signal(Page::Notes),
        note: create_rw_signal(None),
        body: create_rw_signal(String::new()),
        filter: create_rw_signal(String::new()),
        timer: Rc::new(Cell::new(None)),
    };
    let tabs = h_stack_from_iter(Page::ALL.map(|page| {
        let ui = ui.clone();
        let glyph = Icon::page_glyph(page as usize).to_string();
        let icon = label(move || glyph.clone()).style(|s| s.font_family(ICON_FONT.to_string()));
        button(h_stack((icon, label(move || page.label()))).style(|s| s.gap(8.0)))
            .action(move || ui.apply(Action::Show(page)))
    }))
    .style(|s| s.gap(8.0));
    let page = ui.page;
    let page_ui = ui.clone();
    let content = dyn_container(
        move || page.get(),
        move |page| match page {
            Page::Notes => notes(page_ui.clone()).into_any(),
            Page::Tasks => tasks(page_ui.clone()).into_any(),
            Page::Data => data_lab(page_ui.clone()).into_any(),
            Page::Settings => settings(page_ui.clone()).into_any(),
            Page::Controls => controls(page_ui.clone()).into_any(),
        },
    )
    .style(|s| s.flex_grow(1.0_f32).min_height(0).width_full());
    let status = label({
        let ui = ui.clone();
        move || {
            ui.track(Area::Status);
            ui.wb.borrow().status.clone()
        }
    });
    let theme = ui.clone();
    let ready = ui.clone();
    let announced = Cell::new(false);
    let close = ui.wb.clone();
    v_stack((tabs, content, status))
        .style(move |s| {
            theme.track(Area::Settings);
            let wb = theme.wb.borrow();
            let (bg, fg) = if wb.dark {
                (Color::rgb8(25, 32, 40), Color::rgb8(233, 239, 246))
            } else {
                (Color::rgb8(246, 248, 251), Color::rgb8(24, 34, 46))
            };
            s.width_full()
                .height_full()
                .padding(f64::from(wb.spacing()))
                .gap(8.0)
                .font_size(f64::from(wb.text_size(14.0)))
                .background(bg)
                .color(fg)
        })
        .on_event_cont(EventListener::WindowResized, move |_| {
            if !announced.get() && pulsebench_material::own_window(TITLE).is_some() {
                announced.set(true);
                ready.material();
                ready.wb.borrow_mut().frame_presented("window-resized");
            }
        })
        .on_event_cont(EventListener::WindowClosed, move |_| {
            close.borrow_mut().flush();
        })
        .on_event(EventListener::KeyDown, move |event| {
            if let Event::KeyDown(event) = event {
                if ui.key(&event.key.logical_key, event.modifiers) {
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        })
}

fn notes(ui: Ui) -> impl IntoView {
    let query = create_rw_signal(ui.wb.borrow().query.clone());
    let search = text_input(query)
        .placeholder("Search notes")
        .request_focus(|| ());
    create_effect({
        let ui = ui.clone();
        move |_| {
            let query = query.get();
            if query != ui.wb.borrow().query {
                ui.update(Area::Notes, |wb| wb.search(&query));
            }
        }
    });
    let new = button("New").action({
        let ui = ui.clone();
        move || ui.apply(Action::NewNote)
    });
    let heads = workbench_list(ui.clone(), Area::Notes, note_row);
    let note = ui.note;
    let detail = dyn_container(
        move || note.get(),
        move |note| {
            let Some(_) = note else {
                return label(|| "Select a note or start a new one.").into_any();
            };
            note_editor(ui.clone(), ui.body.get_untracked()).into_any()
        },
    )
    .style(|s| s.flex_grow(1.0_f32).height_full().min_width(0));
    h_stack((
        v_stack((
            h_stack((search, new)).style(|s| s.gap(4.0)),
            scroll(heads.style(|s| s.flex_col())).style(|s| s.min_height(0)),
        ))
        .style(|s| s.width(285).height_full().gap(4.0)),
        detail,
    ))
    .style(|s| s.width_full().height_full().gap(8.0))
}

fn note_editor(ui: Ui, original: String) -> impl IntoView {
    use floem::views::editor::command::CommandExecuted;
    use floem::views::editor::keypress::{default_key_handler, key::KeyInput, press::KeyPress};

    type EditorKeymap = Box<dyn Fn(&KeyPress, Modifiers) -> CommandExecuted>;
    let keymap = OnceCell::<EditorKeymap>::new();
    let keyboard = ui.clone();
    let editor = text_editor_keys(original, move |editor, press, modifiers| {
        if let KeyInput::Keyboard(key, _) = &press.key {
            if keyboard.key(key, modifiers) {
                return CommandExecuted::Yes;
            }
        }
        keymap.get_or_init(|| Box::new(default_key_handler(editor)))(press, modifiers)
    })
    .editor_style(|s| s.hide_gutter(true));
    let editor_doc = editor.doc();
    if let Some(view) = editor.editor().editor_view_id.get_untracked() {
        view.request_focus();
    }
    create_effect({
        let ui = ui.clone();
        move |_| {
            editor_doc.cache_rev().get();
            let text = editor_doc.text().to_string();
            if text != ui.body.get_untracked() {
                ui.body.set(text.clone());
                ui.wb.borrow_mut().edited(text);
                if let Some(timer) = ui.timer.take() {
                    timer.cancel();
                }
                let saving = ui.clone();
                ui.timer.set(Some(floem::action::exec_after(AUTOSAVE_CHECK_DELAY, move |_| {
                    saving.timer.set(None);
                    if saving.wb.borrow_mut().tick() {
                        saving.bump(Area::Status);
                    }
                })));
            }
        }
    });
    let title = create_rw_signal(
        ui.wb
            .borrow()
            .current
            .as_ref()
            .map_or(String::new(), |n| n.title.clone()),
    );
    let rename = button("Save title").action({
        let ui = ui.clone();
        move || ui.update(Area::Notes, |wb| wb.rename_current(&title.get_untracked()))
    });
    let archive = button("Archive").action({
        let ui = ui.clone();
        move || {
            ui.update(Area::Notes, Workbench::archive_current);
            ui.note.set(None);
        }
    });
    let preview = scroll(label(move || plain_document(&ui.body.get()))).style(move |s| {
        ui.track(Area::Settings);
        s.width_pct(46.0)
            .min_width(0)
            .apply_if(!ui.wb.borrow().show_preview, |s| s.hide())
    });
    v_stack((
        h_stack((text_input(title), rename, archive)).style(|s| s.gap(6.0)),
        h_stack((
            editor.style(|s| s.flex_grow(1.0_f32).height_full().min_width(0)),
            preview,
        ))
        .style(|s| s.width_full().flex_grow(1.0_f32).min_height(0).gap(8.0)),
    ))
    .style(|s| s.width_full().height_full().gap(8.0))
}

fn tasks(ui: Ui) -> impl IntoView {
    let filters = h_stack_from_iter(TaskFilter::ALL.map(|filter| {
        let ui = ui.clone();
        button(filter.label()).action(move || ui.update(Area::Tasks, |wb| wb.set_task_filter(filter)))
    }))
    .style(|s| s.gap(6.0));
    let complete = button("Complete visible").action({
        let ui = ui.clone();
        move || ui.apply(Action::CompleteVisible)
    });
    let tasks = workbench_list(ui, Area::Tasks, task_row);
    v_stack((
        h_stack((filters, complete)).style(|s| s.gap(8.0)),
        scroll(tasks).style(|s| s.flex_grow(1.0_f32).min_height(0).width_full()),
    ))
    .style(|s| s.width_full().height_full().gap(8.0))
}

fn note_row(ui: Ui, index: usize) -> impl IntoView {
    let text = ui.clone();
    button(label(move || {
        text.track(Area::Notes);
        text.wb.borrow().heads.get(index).map_or_else(String::new, |note| note.title.clone())
    }))
    .action(move || {
        let id = ui.wb.borrow().heads.get(index).map(|note| note.id.clone());
        if let Some(id) = id {
            let text = ui.wb.borrow_mut().open_note(&id);
            if let Some(text) = text {
                ui.set_note(text);
            }
            ui.sync(Area::Notes);
        }
    })
    .style(|s| s.height(f64::from(LIST_ROW_HEIGHT)).flex_shrink(0.0))
}

fn task_row(ui: Ui, index: usize) -> impl IntoView {
    let state = ui.clone();
    let title = label(move || {
        state.track(Area::Tasks);
        let wb = state.wb.borrow();
        let Some(task) = wb.tasks.get(index) else { return String::new() };
        let marker = if state.task_order.borrow().get(wb.selected_task) == Some(&index) {
            "› "
        } else {
            ""
        };
        format!(
            "{marker}{} · {} · {} · {}{}",
            task.title,
            task.priority.label(),
            Workbench::due_label(task),
            if task.status == pulsebench_core::Status::Done {
                "Done"
            } else {
                "Open"
            },
            if task.reminder_day.is_some() {
                "  ◷"
            } else {
                ""
            }
        )
    })
    .style(|s| s.flex_grow(1.0_f32));
    let toggle = ui.clone();
    let priority = ui.clone();
    let earlier = ui.clone();
    let later = ui.clone();
    h_stack((
        title,
        button("Toggle").action(move || toggle.update(Area::Tasks, |wb| wb.toggle_task(index))),
        button("Priority").action(move || priority.update(Area::Tasks, |wb| wb.cycle_priority(index))),
        button("− day").action(move || earlier.update(Area::Tasks, |wb| wb.shift_due(index, -1))),
        button("+ day").action(move || later.update(Area::Tasks, |wb| wb.shift_due(index, 1))),
    ))
    .style(|s| s.width_full().gap(6.0))
    .style(|s| s.height(f64::from(LIST_ROW_HEIGHT)).flex_shrink(0.0))
}

struct ListIndices {
    ui: Ui,
    area: Area,
}

impl VirtualVector<usize> for ListIndices {
    fn total_len(&self) -> usize {
        if matches!(self.area, Area::Notes) {
            self.ui.wb.borrow().heads.len()
        } else {
            self.ui.task_order.borrow().len()
        }
    }

    fn slice(&mut self, range: Range<usize>) -> impl Iterator<Item = usize> {
        let end = range.end.min(self.total_len());
        let span = range.start.min(end)..end;
        span.map(|i| {
            if matches!(self.area, Area::Notes) { i } else { self.ui.task_order.borrow()[i] }
        }).collect::<Vec<_>>().into_iter()
    }
}

fn workbench_list<V: IntoView + 'static>(
    ui: Ui,
    area: Area,
    render: impl Fn(Ui, usize) -> V + 'static,
) -> impl IntoView {
    let source = ui.clone();
    virtual_stack(
        VirtualDirection::Vertical,
        VirtualItemSize::Fixed(Box::new(|| f64::from(LIST_ROW_HEIGHT))),
        move || {
            source.track(area);
            ListIndices { ui: source.clone(), area }
        },
        |index| *index,
        move |index| render(ui.clone(), index),
    ).style(|s| s.width_full().flex_col())
}

// Floem requests only the visible slice. The vector carries a shared store
// handle and never clones or formats the complete row order on scroll.
struct VisibleRows(Rc<RefCell<Workbench>>);

impl VirtualVector<u32> for VisibleRows {
    fn total_len(&self) -> usize {
        self.0.borrow().row_order.len()
    }

    fn slice(&mut self, range: Range<usize>) -> impl Iterator<Item = u32> {
        let indices = &self.0.borrow().row_order;
        let end = range.end.min(indices.len());
        Vec::from(&indices[range.start.min(end)..end]).into_iter()
    }
}

fn data_lab(ui: Ui) -> impl IntoView {
    let filter = ui.filter;
    let input = text_input(filter).placeholder("Filter rows");
    let change = ui.clone();
    create_effect(move |_| {
        let text = filter.get();
        if text != change.wb.borrow().row_filter() {
            change.update(Area::Rows, |wb| wb.filter_rows(&text));
        }
    });
    let header = h_stack_from_iter(SortKey::ALL.map(|key| {
        let ui = ui.clone();
        button(key.label()).action(move || ui.update(Area::Rows, |wb| wb.sort_rows(key)))
    }))
    .style(|s| s.gap(5.0));
    let totals = label({
        let ui = ui.clone();
        move || {
            ui.track(Area::Rows);
            ui.wb
                .borrow()
                .category_totals()
                .iter()
                .map(|(name, cents)| format!("{name}: {}", money(*cents)))
                .collect::<Vec<_>>()
                .join("   ")
        }
    });
    let size = ui.clone();
    let row_size = f64::from(ui.wb.borrow().row_height());
    let model = ui.wb.clone();
    let rows = virtual_stack(
        VirtualDirection::Vertical,
        VirtualItemSize::Fixed(Box::new(move || {
            size.track(Area::Settings);
            f64::from(size.wb.borrow().row_height())
        })),
        move || {
            ui.track(Area::Rows);
            VisibleRows(ui.wb.clone())
        },
        |index| *index,
        move |index| {
            let wb = model.borrow();
            let r = &wb.rows()[index as usize];
            let text = format!(
                "{:>6}  {:<28} {:<10} {:<8} {:>14} {:>5} {:>8}",
                r.id,
                r.name,
                r.category,
                r.region,
                money(r.amount_cents),
                r.quantity,
                score(r.score_milli)
            );
            label(move || text.clone())
                .style(move |s| s.height(row_size).font_family("Consolas".to_owned()))
        },
    )
    .style(|s| s.flex_col().width_full());
    v_stack((
        input,
        totals,
        header,
        scroll(rows).style(|s| s.flex_grow(1.0_f32).min_height(0).width_full()),
    ))
    .style(|s| s.width_full().height_full().gap(8.0))
}

fn settings(ui: Ui) -> impl IntoView {
    type Toggle = (
        &'static str,
        fn(&Workbench) -> bool,
        fn(&mut Workbench, bool),
    );
    let settings: [Toggle; 8] = [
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
    let toggles = v_stack_from_iter(settings.map(|(name, get, set)| {
        let label_ui = ui.clone();
        let ui = ui.clone();
        button(label(move || {
            label_ui.track(Area::Settings);
            format!(
                "{name}: {}",
                if get(&label_ui.wb.borrow()) {
                    "On"
                } else {
                    "Off"
                }
            )
        }))
        .action(move || {
            ui.update(Area::Settings, |w| set(w, !get(w)));
            if matches!(name, "Dark theme" | "Mica" | "Mica Alt" | "Acrylic") {
                ui.material();
            }
        })
    }))
    .style(|s| s.gap(4.0));
    let scales = h_stack_from_iter(FONT_SCALES.map(|scale| {
        let ui = ui.clone();
        button(format!("{scale}%")).action(move || ui.update(Area::Settings, |wb| wb.set_font_scale(scale)))
    }))
    .style(|s| s.gap(6.0));
    let shortcuts = v_stack_from_iter(Action::ALL.map(|action| {
        let (key, _, shift) = action.chord();
        let key = if key == '\n' {
            "Enter".to_owned()
        } else {
            key.to_ascii_uppercase().to_string()
        };
        label(move || {
            format!(
                "Ctrl+{}{key} · {}",
                if shift { "Shift+" } else { "" },
                action.name()
            )
        })
    }));
    scroll(
        v_stack((toggles, scales, label(|| "Keyboard shortcuts"), shortcuts)).style(|s| s.gap(8.0)),
    )
}

fn controls(ui: Ui) -> impl IntoView {
    use floem::unit::Pct;
use pulsebench_core::gallery::{TourStep, TOUR};
    let summary_ui = ui.clone();
    let summary = label(move || {
        summary_ui.track(Area::Gallery);
        summary_ui.wb.borrow().gallery.summary()
    });
    let toggled = ui.clone();
    let toggle_state = ui.clone();
    let switch = ToggleButton::new(move || {
        toggle_state.track(Area::Gallery);
        toggle_state.wb.borrow().gallery.switch_on
    })
    .on_toggle(move |on| toggled.update(Area::Gallery, |w| w.gallery.switch_on = on));
    let checked = ui.clone();
    let check_state = ui.clone();
    let checkbox = Checkbox::labeled(
        move || {
            check_state.track(Area::Gallery);
            check_state.wb.borrow().gallery.checked
        },
        || "Checkbox",
    )
    .on_update(move |on| checked.update(Area::Gallery, |w| w.gallery.checked = on));
    let slide = ui.clone();
    let slide_state = ui.clone();
    let slider = Slider::new(move || {
        slide_state.track(Area::Gallery);
        Pct(f64::from(slide_state.wb.borrow().gallery.slider))
    })
    .on_change_pct(move |Pct(value)| slide.update(Area::Gallery, |w| w.gallery.slider = value.round() as i32))
    .style(|s| s.width(180));
    let steps = v_stack_from_iter(
        TOUR.into_iter()
            .filter(|step| {
                !matches!(
                    step,
                    TourStep::Switch | TourStep::Check | TourStep::SliderUp | TourStep::SliderDown
                )
            })
            .map(|step| {
                let ui = ui.clone();
                button(step.name()).action(move || ui.update(Area::Gallery, |wb| wb.gallery.step(step)))
            }),
    )
    .style(|s| s.gap(4.0));
    scroll(
        v_stack((
            summary,
            h_stack((switch, checkbox, slider)).style(|s| s.gap(8.0)),
            steps,
        ))
        .style(|s| s.gap(8.0)),
    )
}

/// A backdrop toggle row's setter: switched on chooses its own kind, switched off chooses Solid.
fn set_kind(wb: &mut Workbench, on: bool, kind: WindowMaterial) {
    choose_material(wb, if on { kind } else { WindowMaterial::Solid });
}
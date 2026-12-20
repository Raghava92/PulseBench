//! PulseBench Workbench, Slint contender.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use pulsebench_core::app::{AUTOSAVE_DELAY, FONT_SCALES};
use pulsebench_core::gallery::Gallery;
use pulsebench_core::markdown::{self, Block, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{action_for, help_line};
use pulsebench_core::{Effect, NoteHead, Page, Status, TaskFilter, Workbench};
use slint::{ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, SharedString, Timer, TimerMode, VecModel};
use pulsebench_material::{self as material, WindowMaterial};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

slint::include_modules!();

const CANDIDATE: &str = "slint";
/// The window title set in ui/app.slint, used to locate the window handle.
const TITLE: &str = "PulseBench Workbench (Slint)";

type Shared = Rc<RefCell<Workbench>>;

/// The Data Lab rows, formatted only when a visible row asks for them: the
/// 10k tier never holds 70k strings at once.
struct RowsModel {
    wb: Shared,
    notify: ModelNotify,
}

impl Model for RowsModel {
    type Data = RowItem;

    fn row_count(&self) -> usize {
        self.wb.try_borrow().map_or(0, |wb| wb.row_order.len())
    }

    fn row_data(&self, row: usize) -> Option<RowItem> {
        let wb = self.wb.try_borrow().ok()?;
        let r = wb.row_at(row)?;
        let cells: Vec<SharedString> = vec![
            r.id.to_string().into(),
            r.name.as_str().into(),
            r.category.as_str().into(),
            r.region.as_str().into(),
            money(r.amount_cents).into(),
            r.quantity.to_string().into(),
            score(r.score_milli).into(),
        ];
        Some(RowItem {
            cells: ModelRc::new(VecModel::from(cells)),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn note_item(head: &NoteHead) -> NoteItem {
    NoteItem {
        id: head.id.as_str().into(),
        title: head.title.as_str().into(),
        folder: head.folder.as_str().into(),
    }
}

fn preview_lines(body: &str) -> Vec<PreviewLine> {
    let line = |kind: i32, level: i32, depth: i32, text: String| PreviewLine {
        kind,
        level,
        depth,
        text: text.into(),
    };
    let mut out = Vec::new();
    for block in markdown::parse(body) {
        match block {
            Block::Heading { level, spans } => {
                out.push(line(0, i32::from(level), 0, markdown::plain(&spans)));
            }
            Block::Paragraph(spans) => out.push(line(1, 0, 0, markdown::plain(&spans))),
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
                out.push(line(
                    2,
                    0,
                    i32::from(depth),
                    // Nesting as leading space: a layout child cannot be
                    // offset with `x` without overflowing its row.
                    format!(
                        "{}{bullet} {}",
                        "    ".repeat(usize::from(depth)),
                        markdown::plain(&spans)
                    ),
                ));
            }
            Block::Code { text, .. } => out.push(line(3, 0, 0, text)),
            Block::Table { header, rows } => {
                out.push(line(4, 0, 0, header.join("  |  ")));
                for cells in rows {
                    out.push(line(4, 0, 0, cells.join("  |  ")));
                }
            }
            Block::Rule => out.push(line(5, 0, 0, String::new())),
        }
    }
    out
}

/// Pushes the controller's state into the window's properties. Called after
/// every action; the models are small except the rows, which are lazy.
/// How many times the material is retried while the window is not yet shown.
const MATERIAL_RETRIES: u8 = 40;
/// Gap between material retries (40 x 25 ms = 1 s at most).
const MATERIAL_RETRY: std::time::Duration = std::time::Duration::from_millis(25);

struct View {
    ui: slint::Weak<AppWindow>,
    wb: Shared,
    notes: Rc<VecModel<NoteItem>>,
    tasks: Rc<VecModel<TaskItem>>,
    rows: Rc<RowsModel>,
    /// The (material, dark) pair last applied to the window, once it was located.
    material: Cell<Option<(WindowMaterial, bool)>>,
    /// True when the window draws with femtovg, whose OpenGL surface keeps
    /// the scene's alpha: Mica then fills the client area. The software
    /// renderer's surface is opaque, so Mica turned on later shows only in
    /// the title bar until the next start.
    client_alpha: bool,
}

impl View {
    fn sync(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let wb = self.wb.borrow();
        let selected = wb.selected_index();
        self.notes
            .set_vec(wb.heads.iter().map(note_item).collect::<Vec<_>>());
        self.tasks.set_vec(
            wb.visible_tasks()
                .into_iter()
                .map(|index| {
                    let task = &wb.tasks[index];
                    TaskItem {
                        index: i32::try_from(index).unwrap_or(i32::MAX),
                        title: task.title.as_str().into(),
                        priority: task.priority.label().into(),
                        due: Workbench::due_label(task).into(),
                        done: task.status == Status::Done,
                        reminder: task.reminder_day.is_some(),
                        selected: selected == Some(index),
                    }
                })
                .collect::<Vec<_>>(),
        );
        let totals: Vec<SharedString> = wb
            .category_totals()
            .into_iter()
            .map(|(name, sum)| format!("{name}: {}", money(sum)).into())
            .collect();
        ui.set_totals(ModelRc::new(VecModel::from(totals)));
        let (sort_key, descending) = wb.sort();
        let columns: Vec<SharedString> = SortKey::ALL
            .into_iter()
            .map(|key| {
                let arrow = match (key == sort_key, descending) {
                    (true, false) => " ▲",
                    (true, true) => " ▼",
                    (false, _) => "",
                };
                format!("{}{arrow}", key.label()).into()
            })
            .collect();
        ui.set_columns(ModelRc::new(VecModel::from(columns)));
        ui.set_task_filter(match wb.task_filter {
            TaskFilter::All => 0,
            TaskFilter::Open => 1,
            TaskFilter::Done => 2,
        });
        ui.set_page(match wb.page {
            Page::Notes => 0,
            Page::Tasks => 1,
            Page::Data => 2,
            Page::Settings => 3,
            Page::Controls => 4,
        });
        ui.set_current_id(
            wb.current
                .as_ref()
                .map(|head| head.id.as_str().into())
                .unwrap_or_default(),
        );
        ui.set_dark(wb.dark);
        ui.set_compact(wb.compact);
        ui.set_font_scale(i32::from(wb.font_scale));
        ui.set_animations(wb.animations);
        ui.set_mica(wb.mica);
        let chosen = window_material(&wb);
        ui.set_material_index(WindowMaterial::ALL.iter().position(|m| *m == chosen).map_or(0, |i| i as i32));
        ui.set_minimise_to_tray(wb.minimise_to_tray);
        ui.set_show_preview(wb.show_preview);
        push_gallery(&ui, &wb.gallery);
        ui.set_status(wb.status.as_str().into());
        drop(wb);
        self.rows.notify.reset();
        self.sync_material();
    }

    /// Stage 5: applies the Mica and theme settings to the window whenever
    /// they differ from what was last applied. Waits until the window is shown.
    fn sync_material(&self) {
        let Ok(mut wb) = self.wb.try_borrow_mut() else { return };
        let want = (window_material(&wb), wb.dark);
        if self.material.get() == Some(want) || material::own_window(TITLE).is_none() {
            return;
        }
        let detail = material::apply_material(TITLE, want.0, want.1, self.client_alpha && wb.mica);
        wb.material_applied(detail);
        self.material.set(Some(want));
    }

    /// Calls `sync_material` until the window can be located, at most
    /// `MATERIAL_RETRIES` times `MATERIAL_RETRY` apart. The software renderer
    /// presents its first frame before Windows reports the window as shown.
    fn sync_material_when_shown(view: Rc<Self>, tries_left: u8) {
        view.sync_material();
        if view.material.get().is_none() && tries_left > 0 {
            Timer::single_shot(MATERIAL_RETRY, move || Self::sync_material_when_shown(view, tries_left - 1));
        }
    }

    fn load(&self, body: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_preview(ModelRc::new(VecModel::from(preview_lines(&body))));
        ui.set_editor_text(body.into());
        let title = self
            .wb
            .borrow()
            .current
            .as_ref()
            .map(|head| SharedString::from(head.title.as_str()))
            .unwrap_or_default();
        ui.set_current_title(title);
    }
}

/// `on!(ui, view, wb, on_x, |args| body)`: registers a callback that runs
/// `body` with its own clone of `wb` (named by the caller, so the body sees
/// it) and then pushes the new state to the window.
macro_rules! on {
    ($ui:ident, $view:ident, $wb:ident, $setter:ident, |$($arg:ident),*| $body:expr) => {{
        let view = $view.clone();
        let $wb = $wb.clone();
        $ui.$setter(move |$($arg),*| {
            $body;
            view.sync();
        });
    }};
}

fn wire(ui: &AppWindow, view: &Rc<View>, autosave: &Rc<Timer>) {
    wire_notes(ui, view, autosave);
    wire_tasks(ui, view);
    let wb = view.wb.clone();
    on!(ui, view, wb, on_rows_filtered, |filter| wb.borrow_mut().filter_rows(&filter));
    on!(ui, view, wb, on_sort_by, |column| {
        if let Some(&key) = usize::try_from(column).ok().and_then(|i| SortKey::ALL.get(i)) {
            wb.borrow_mut().sort_rows(key);
        }
    });
    on!(ui, view, wb, on_theme_toggled, |dark| wb.borrow_mut().set_dark(dark));
    wire_settings(ui, view);
    wire_shortcuts(ui, view);
}

fn index(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(i32::MAX)
}

/// Writes the gallery state into the window's g-* properties.
fn push_gallery(ui: &AppWindow, g: &Gallery) {
    ui.set_g_clicks(i32::try_from(g.clicks).unwrap_or(i32::MAX));
    ui.set_g_switch(g.switch_on);
    ui.set_g_checked(g.checked);
    ui.set_g_radio(index(g.radio));
    ui.set_g_slider(g.slider as f32);
    ui.set_g_choice(index(g.choice));
    ui.set_g_text(g.text.as_str().into());
    ui.set_g_number(g.number);
    ui.set_g_date_day(g.date_day);
    ui.set_g_date(g.date_label().into());
    ui.set_g_tab(index(g.tab));
    ui.set_g_open(ModelRc::new(VecModel::from(g.tree_open.to_vec())));
    ui.set_g_progress(g.progress);
    ui.set_g_popover(g.popover_open);
    ui.set_g_menu(g.menu_open);
    ui.set_g_menu_choice(g.menu_choice.map_or(-1, index));
    ui.set_g_modal(g.modal_open);
    ui.set_g_toast(g.toast.as_deref().unwrap_or("").into());
    ui.set_g_tool(g.tool.map_or(-1, index));
}

/// Reads the g-* properties back after a gallery widget changed one.
fn pull_gallery(ui: &AppWindow, g: &mut Gallery) {
    let at = |v: i32| usize::try_from(v).ok();
    g.clicks = u32::try_from(ui.get_g_clicks()).unwrap_or(0);
    g.switch_on = ui.get_g_switch();
    g.checked = ui.get_g_checked();
    g.radio = at(ui.get_g_radio()).unwrap_or(0);
    g.slider = ui.get_g_slider().round() as i32;
    g.choice = at(ui.get_g_choice()).unwrap_or(0);
    g.text = ui.get_g_text().to_string();
    g.number = ui.get_g_number();
    g.date_day = ui.get_g_date_day();
    g.tab = at(ui.get_g_tab()).unwrap_or(0);
    let open = ui.get_g_open();
    for (branch, slot) in g.tree_open.iter_mut().enumerate() {
        *slot = open.row_data(branch).unwrap_or(false);
    }
    g.popover_open = ui.get_g_popover();
    g.menu_open = ui.get_g_menu();
    g.menu_choice = at(ui.get_g_menu_choice());
    g.modal_open = ui.get_g_modal();
    g.tool = at(ui.get_g_tool());
    g.clamp();
}

fn wire_settings(ui: &AppWindow, view: &Rc<View>) {
    let wb = view.wb.clone();
    on!(ui, view, wb, on_compact_toggled, |on| wb.borrow_mut().set_compact(on));
    on!(ui, view, wb, on_font_scale_selected, |i| {
        if let Some(&scale) = usize::try_from(i).ok().and_then(|i| FONT_SCALES.get(i)) {
            wb.borrow_mut().set_font_scale(scale);
        }
    });
    on!(ui, view, wb, on_animations_toggled, |on| wb.borrow_mut().set_animations(on));
    on!(ui, view, wb, on_material_selected, |i| {
        if let Some(&choice) = usize::try_from(i).ok().and_then(|i| WindowMaterial::ALL.get(i)) {
            let mut wb = wb.borrow_mut();
            wb.set_mica(choice != WindowMaterial::Solid);
            if choice != WindowMaterial::Solid {
                wb.set_toolkit_setting(MATERIAL_KEY, choice.key());
            }
        }
    });
    on!(ui, view, wb, on_tray_toggled, |on| wb.borrow_mut().set_minimise_to_tray(on));
    on!(ui, view, wb, on_preview_toggled, |on| wb.borrow_mut().set_show_preview(on));
    {
        let view = view.clone();
        let wb = wb.clone();
        ui.on_gallery_edited(move || {
            if let Some(ui) = view.ui.upgrade() {
                pull_gallery(&ui, &mut wb.borrow_mut().gallery);
            }
            view.sync();
        });
    }
    on!(ui, view, wb, on_toast, |show| {
        let mut wb = wb.borrow_mut();
        if show {
            wb.gallery.notify("Saved to Inbox");
        } else {
            wb.gallery.toast = None;
        }
    });
}

/// The shared keyboard contract; the UI's FocusScope forwards every Ctrl
/// chord here before the focused widget sees it.
fn wire_shortcuts(ui: &AppWindow, view: &Rc<View>) {
    ui.set_help(help_line().into());
    {
        let view = view.clone();
        ui.on_escape(move || {
            let closed = view.wb.borrow_mut().dismiss_top();
            if closed {
                view.sync();
            }
            closed
        });
    }
    let view = view.clone();
    ui.on_shortcut(move |key, ctrl, shift| {
        let Some(action) = key.chars().next().and_then(|c| action_for(c, ctrl, shift)) else {
            return false;
        };
        let effect = view.wb.borrow_mut().apply(action);
        if let Effect::OpenEditor(body) = effect {
            view.load(body);
            if let Some(ui) = view.ui.upgrade() {
                ui.set_editor_wants_focus(true);
            }
        }
        view.sync();
        true
    });
}

fn wire_notes(ui: &AppWindow, view: &Rc<View>, autosave: &Rc<Timer>) {
    let wb = view.wb.clone();
    on!(ui, view, wb, on_page_selected, |page| {
        if let Some(&p) = usize::try_from(page).ok().and_then(|i| Page::ALL.get(i)) {
            wb.borrow_mut().show(p);
        }
    });
    on!(ui, view, wb, on_search_edited, |query| wb.borrow_mut().search(&query));
    {
        let view = view.clone();
        let wb = wb.clone();
        ui.on_note_selected(move |id| {
            let body = wb.borrow_mut().open_note(&id);
            if let Some(body) = body {
                view.load(body);
            }
            view.sync();
        });
    }
    {
        let view = view.clone();
        let wb = wb.clone();
        ui.on_new_note(move || {
            let body = wb.borrow_mut().new_note();
            if let Some(body) = body {
                view.load(body);
            }
            view.sync();
        });
    }
    on!(ui, view, wb, on_rename, |title| wb.borrow_mut().rename_current(&title));
    on!(ui, view, wb, on_archive, | | wb.borrow_mut().archive_current());
    {
        let view = view.clone();
        let wb = wb.clone();
        let autosave = autosave.clone();
        ui.on_editor_edited(move |text| {
            if let Some(ui) = view.ui.upgrade() {
                ui.set_preview(ModelRc::new(VecModel::from(preview_lines(&text))));
            }
            wb.borrow_mut().edited(text.to_string());
            // Restarting the single-shot timer coalesces a burst of
            // keystrokes; nothing runs while nothing is unsaved.
            let view = view.clone();
            let wb = wb.clone();
            autosave.start(TimerMode::SingleShot, AUTOSAVE_DELAY, move || {
                wb.borrow_mut().tick();
                view.sync();
            });
        });
    }
}

fn wire_tasks(ui: &AppWindow, view: &Rc<View>) {
    let wb = view.wb.clone();
    on!(ui, view, wb, on_task_filter_selected, |filter| {
        if let Some(&f) = usize::try_from(filter)
            .ok()
            .and_then(|i| TaskFilter::ALL.get(i))
        {
            wb.borrow_mut().set_task_filter(f);
        }
    });
    on!(ui, view, wb, on_complete_visible, | | wb.borrow_mut().complete_visible());
    on!(ui, view, wb, on_task_toggled, |index| {
        if let Ok(i) = usize::try_from(index) {
            wb.borrow_mut().toggle_task(i);
        }
    });
    on!(ui, view, wb, on_task_priority, |index| {
        if let Ok(i) = usize::try_from(index) {
            wb.borrow_mut().cycle_priority(i);
        }
    });
    on!(ui, view, wb, on_task_due, |index, days| {
        if let Ok(i) = usize::try_from(index) {
            wb.borrow_mut().shift_due(i, days);
        }
    });
}

/// Toolkit setting holding the window material chosen while the backdrop setting is on.
const MATERIAL_KEY: &str = "slint.material";

/// The material the settings ask for: Solid while the backdrop setting is off.
fn window_material(wb: &Workbench) -> WindowMaterial {
    WindowMaterial::resolve(wb.mica, wb.toolkit_setting(MATERIAL_KEY).as_deref())
}

/// Picks the renderer at start and returns whether its surface keeps alpha.
/// Stage 6: the software renderer showed the first frame at ~105 ms against
/// ~1300 ms for femtovg's OpenGL start (hub S01, 3 runs each), so it draws
/// while Mica is off (the benchmark mode). Its surface is opaque, so with
/// Mica on femtovg draws instead and Mica fills the client area.
/// `SLINT_BACKEND`, when set, still wins (alpha then assumed absent).
fn select_renderer(mica: bool) -> Result<bool, slint::PlatformError> {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return Ok(false);
    }
    let renderer = if mica { "femtovg" } else { "software" };
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer.into())
        .select()?;
    Ok(mica)
}

/// Closing flushes the note; a failed final save keeps the window open so
/// the text is not lost.
fn keep_open_on_failed_save(ui: &AppWindow, wb: &Shared) {
    let wb = wb.clone();
    ui.window().on_close_requested(move || {
        let mut wb = wb.borrow_mut();
        if wb.flush() || !wb.has_unsaved() {
            slint::CloseRequestResponse::HideWindow
        } else {
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pulsebench_core::phase::mark("main");
    let wb: Shared = Rc::new(RefCell::new(Workbench::open(CANDIDATE)?));
    let client_alpha = select_renderer(wb.borrow().mica)?;
    pulsebench_tray::start(TITLE, TITLE, wb.borrow().tray_switch());
    pulsebench_core::phase::mark("workbench open");
    let ui = AppWindow::new()?;
    pulsebench_core::phase::mark("window created");

    let notes = Rc::new(VecModel::<NoteItem>::default());
    let tasks = Rc::new(VecModel::<TaskItem>::default());
    let rows = Rc::new(RowsModel {
        wb: wb.clone(),
        notify: ModelNotify::default(),
    });
    ui.set_notes(ModelRc::from(notes.clone()));
    ui.set_tasks(ModelRc::from(tasks.clone()));
    ui.set_rows(ModelRc::from(rows.clone()));

    let view = Rc::new(View {
        ui: ui.as_weak(),
        wb: wb.clone(),
        notes,
        tasks,
        rows,
        material: Cell::new(None),
        client_alpha,
    });
    let autosave = Rc::new(Timer::default());
    wire(&ui, &view, &autosave);
    view.sync();
    pulsebench_core::phase::mark("models synced");

    {
        let fallback_wb = wb.clone();
        let wb = wb.clone();
        let mut announced = false;
        let shown = view.clone();
        let hooked = ui.window().set_rendering_notifier(move |phase, _| {
            if announced || !matches!(phase, slint::RenderingState::AfterRendering) {
                return;
            }
            if let Ok(mut wb) = wb.try_borrow_mut() {
                announced = true;
                pulsebench_core::phase::mark("first frame");
                wb.frame_presented("after-rendering");
            }
            if announced {
                // The first frame is presented, so the window can be located.
                // Deferred: DWM calls do not belong inside the render pass.
                let shown = shown.clone();
                Timer::single_shot(std::time::Duration::ZERO, move || {
                    View::sync_material_when_shown(shown, MATERIAL_RETRIES);
                });
            }
        });
        if hooked.is_err() {
            // No frame hook on this renderer: report once the event loop
            // runs, labelled so the hub knows it is not a frame time.
            let shown = view.clone();
            Timer::single_shot(std::time::Duration::ZERO, move || {
                fallback_wb.borrow_mut().frame_presented("event-loop-start");
                View::sync_material_when_shown(shown, MATERIAL_RETRIES);
            });
        }
    }

    keep_open_on_failed_save(&ui, &wb);

    ui.run()?;
    wb.borrow_mut().flush();
    Ok(())
}

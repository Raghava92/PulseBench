//! The window, built with `rsx!` and signals as in Rustolonia's `minimal`
//! and `form` templates. Notes and tasks are clickable list boxes. Data Lab
//! uses a native ScrollViewer with a viewport-sized text renderer. Settings
//! and Controls use Avalonia's Fluent controls (see `fluent.rs`).

use pulsebench_core::app::AUTOSAVE_CHECK_DELAY;
use rustolonia::{
    fmt, CheckBox, ComboBox, ComboBoxItem, HorizontalAlignment, NotificationPosition, ProgressBar, RadioButton, Slider,
    TabControl, TabItem, ToggleSwitch, WindowNotificationManager,
};
use crate::fluent::{outline_view, Fluent};
use crate::layers::{self, Render, Targets};
use crate::rows::{list_items, sync_list, ListRows};
use crate::winui::{self, Backdrop};
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::markdown::{self, Block};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{action_for, help_line, Action};
use pulsebench_core::{Effect, Page, TaskFilter, Workbench};
use pulsebench_material as material;
use rustolonia::{
    rsx, tracks, AppScope, Border, Button, DockPanel, Grid, ListBox, Orientation, Result, Signal, StackPanel, TextBlock, TextBox,
    ScrollBarVisibility, ScrollViewer, TextWrapping, Thickness, VerticalAlignment, Window, WrapPanel,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CANDIDATE: &str = "rustolonia";
const TITLE: &str = "PulseBench Workbench (Rustolonia)";
/// Base text size before the font-scale setting, in pixels.
const BASE_TEXT: f32 = 14.0;
/// How long after mounting the window is looked for to apply the material.
const MATERIAL_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

type Shared = Rc<RefCell<Workbench>>;

pub(crate) fn variant(dark: bool) -> rustolonia::ThemeVariant {
    if dark {
        rustolonia::ThemeVariant::Dark
    } else {
        rustolonia::ThemeVariant::Light
    }
}

/// Which parts of the window the shown page uses, one signal each.
#[derive(Clone, Copy)]
struct PageParts {
    notes: Signal<bool>,
    tasks: Signal<bool>,
    data: Signal<bool>,
    settings: Signal<bool>,
    controls: Signal<bool>,
    /// The clickable list (notes and tasks).
    list: Signal<bool>,
}

impl PageParts {
    fn new(scope: &AppScope) -> Self {
        PageParts {
            notes: scope.signal(true),
            tasks: scope.signal(false),
            data: scope.signal(false),
            settings: scope.signal(false),
            controls: scope.signal(false),
            list: scope.signal(true),
        }
    }

    /// Shows the parts `page` uses and hides the others.
    fn show(&self, page: Page) {
        self.notes.set(page == Page::Notes);
        self.tasks.set(page == Page::Tasks);
        self.data.set(page == Page::Data);
        self.settings.set(page == Page::Settings);
        self.controls.set(page == Page::Controls);
        let list = matches!(page, Page::Notes | Page::Tasks);
        self.list.set(list);
    }
}

fn rows_summary(wb: &Workbench) -> String {
    let (key, descending) = wb.sort();
    let mut out = format!(
        "{} of {} rows, sorted by {}{}\n",
        wb.row_order.len(),
        wb.rows().len(),
        key.label(),
        if descending { " ▼" } else { " ▲" }
    );
    let totals: Vec<String> = wb
        .category_totals()
        .into_iter()
        .map(|(name, sum)| format!("{name}: {}", money(sum)))
        .collect();
    out.push_str(&totals.join("   "));
    out
}

fn rows_text(wb: &Workbench, first: usize, end: usize) -> String {
    use std::fmt::Write;

    let mut out = String::with_capacity((end - first) * 90);
    for position in first..end {
        if let Some(r) = wb.row_at(position) {
            if position > first {
                out.push('\n');
            }
            let _ = write!(
                out,
                "{:>6}  {:<28} {:<10} {:<8} {:>14} {:>5} {:>8}",
                r.id,
                r.name,
                r.category,
                r.region,
                money(r.amount_cents),
                r.quantity,
                score(r.score_milli)
            );
        }
    }
    out
}

/// Opens the menu, or picks its next entry and closes it when open.
fn next_menu(g: &mut Gallery) {
    if g.menu_open {
        g.menu_choice = Some(g.menu_choice.map_or(0, |i| (i + 1) % gallery::MENU.len()));
        g.menu_open = false;
    } else {
        g.menu_open = true;
    }
}
/// The shared keyboard contract's character for a virtual key.
fn contract_key(key: rustolonia::Key) -> Option<char> {
    use rustolonia::Key as K;
    Some(match key {
        K::D1 => '1',
        K::D2 => '2',
        K::D3 => '3',
        K::D4 => '4',
        K::D5 => '5',
        K::G => 'g',
        K::O => 'o',
        K::R => 'r',
        K::S => 's',
        K::Return => '\n',
        K::D => 'd',
        K::E => 'e',
        K::F => 'f',
        K::J => 'j',
        K::K => 'k',
        K::L => 'l',
        K::N => 'n',
        K::P => 'p',
        K::T => 't',
        _ => return None,
    })
}

fn preview_text(body: &str) -> String {
    let mut out = String::new();
    for block in markdown::parse(body) {
        let line = match block {
            Block::Heading { level, spans } => {
                format!("{} {}", "#".repeat(usize::from(level)), markdown::plain(&spans))
            }
            Block::Paragraph(spans) => markdown::plain(&spans),
            Block::ListItem { depth, spans, .. } => {
                format!("{}• {}", "    ".repeat(usize::from(depth)), markdown::plain(&spans))
            }
            Block::Code { text, .. } => text,
            Block::Table { header, rows } => {
                let mut lines = vec![header.join("  |  ")];
                lines.extend(rows.iter().map(|cells| cells.join("  |  ")));
                lines.join("\n")
            }
            Block::Rule => "────────────".to_string(),
        };
        out.push_str(&line);
        out.push_str("\n\n");
    }
    out
}

/// Stage 5: applies the theme, density and backdrop whenever they differ from
/// what was last applied; the backdrop waits until the window is shown.
///
/// The order keeps text over a tinted or opaque surface at every step:
/// turning a backdrop on asks DWM first, then makes the surface per-pixel
/// alpha, then tints it; turning it off makes the surface opaque first. A
/// theme change alone keeps the surface as it is and only swaps colours.
fn sync_material(app: &AppScope, window: Option<&Window>, wb: &Shared, last: &Cell<Option<(Backdrop, bool)>>) {
    let (dark, compact, backdrop) = {
        let wb = wb.borrow();
        (wb.dark, wb.compact, winui::effective(wb.mica))
    };
    let translucent = last.get().is_some_and(|(shown, _)| shown != Backdrop::None);
    let want = (backdrop, dark);
    if last.get() == Some(want) || material::own_window(TITLE).is_none() {
        winui::set_theme(app, dark, translucent, compact);
        return;
    }
    let on = backdrop != Backdrop::None;
    let set_alpha = |clear: bool| {
        if let Some(window) = window {
            if let Err(error) = app.set_transparent(window, clear) {
                eprintln!("transparency failed: {error:?}");
            }
        }
    };
    let detail = if on {
        let detail = winui::apply_backdrop(TITLE, backdrop, dark);
        if !translucent {
            set_alpha(true);
        }
        winui::set_theme(app, dark, true, compact);
        detail
    } else {
        winui::set_theme(app, dark, false, compact);
        if translucent {
            set_alpha(false);
        }
        winui::apply_backdrop(TITLE, backdrop, dark)
    };
    wb.borrow_mut().material_applied(detail);
    last.set(Some(want));
}

/// Builds the window. Every handler mutates the Workbench, then `render`
/// copies its state into the text signals.
pub fn build(scope: &AppScope) -> Result<()> {
    let wb: Shared = Rc::new(RefCell::new(
        Workbench::open(CANDIDATE).map_err(|e| rustolonia::Error::Load(e.to_string()))?,
    ));
    pulsebench_tray::start(TITLE, TITLE, wb.borrow().tray_switch());
    winui::load(&wb.borrow());
    // A task row's check box asks for its visible task to be toggled.
    let toggle_row = scope.signal(-1_i32);
    // The Tasks page's filter radios, one per `TaskFilter`.
    let task_filter = [scope.signal(true), scope.signal(false), scope.signal(false)];

    let query = scope.signal(String::new());
    let title = scope.signal(String::new());
    let body = scope.signal(String::new());
    let row_filter = scope.signal(String::new());
    let preview = scope.signal(String::new());
    let status = scope.signal(String::new());
    let help = scope.signal(help_line().to_string());
    // The clickable list: its box, the rows it shows, the selected row and
    // which parts of the window the shown page uses.
    let list_box = scope.node_ref::<ListBox>();
    let list_rows: Rc<RefCell<ListRows>> = Rc::new(RefCell::new(ListRows::default()));
    let selected = scope.signal(-1_i32);
    let parts = PageParts::new(scope);
    let gallery_field = scope.signal(String::new());
    let fluent = Fluent::new(scope, &wb);
    // The search box, captured to take keyboard focus once mounted.
    let search_box = scope.node_ref::<TextBox>();
    // The note editor, focused after the new-note shortcut.
    let body_box = scope.node_ref::<TextBox>();
    let data_scroll = scope.node_ref::<ScrollViewer>();
    let data_summary = scope.signal(String::new());
    let data_text = scope.signal(String::new());
    let data_margin = scope.signal(Thickness::default());
    let data_extent = scope.signal(0.0);
    let data_line_height = scope.signal(26.0);
    let last_span = Rc::new(Cell::new(None));
    let draw_rows = {
        let wb = wb.clone();
        let last_span = last_span.clone();
        move || {
            let Some(scroll) = data_scroll.get() else { return };
            let Ok(viewport) = scroll.viewport() else { return };
            let Ok(offset) = scroll.offset() else { return };
            let (span, text, row_height) = {
                let wb = wb.borrow();
                if wb.page != Page::Data || viewport.height <= 0.0 { return; }
                let row_height = f64::from(wb.row_height());
                let count = wb.row_order.len();
                let first = ((offset.y / row_height) as usize).saturating_sub(2).min(count);
                let end = ((offset.y + viewport.height) / row_height).ceil() as usize + 2;
                let span = (first, end.clamp(first, count));
                if last_span.get() == Some(span) { return; }
                (span, rows_text(&wb, span.0, span.1), row_height)
            };
            last_span.set(Some(span));
            data_margin.set(Thickness::new(0.0, span.0 as f64 * row_height, 0.0, 0.0));
            data_text.set(text);
        }
    };

    // The window, for the font scale (Avalonia's FontSize is inherited by
    // text that sets none) and the main column, for the density spacing.
    let window_ref = scope.node_ref::<Window>();
    let main_column = scope.node_ref::<StackPanel>();
    // The (backdrop, dark) pair last applied to the window (stage 5).
    let material_state: Rc<Cell<Option<(Backdrop, bool)>>> = Rc::new(Cell::new(None));
    // Layer anchors and the toast host, wired to their surfaces after mount.
    let popover_button = scope.node_ref::<Button>();
    let menu_button = scope.node_ref::<Button>();
    let dialog_button = scope.node_ref::<Button>();
    let toast_button = scope.node_ref::<Button>();
    let page_area = scope.node_ref::<Grid>();
    let toasts = scope.node_ref::<WindowNotificationManager>();

    let render = {
        let wb = wb.clone();
        let draw_rows = draw_rows.clone();
        let last_span = last_span.clone();
        let material_state = material_state.clone();
        let app = scope.clone();
        let list_rows = list_rows.clone();
        move || {
            let (page, items, filter) = {
                let wb = wb.borrow();
                (wb.page, list_items(&wb), wb.task_filter)
            };
            parts.show(page);
            sync_list(&app, list_box.get().as_ref(), &list_rows, items, toggle_row);
            for (signal, kind) in task_filter.iter().zip([TaskFilter::All, TaskFilter::Open, TaskFilter::Done]) {
                if signal.get_untracked() != (filter == kind) {
                    signal.set(filter == kind);
                }
            }
            // Only the shown page does work: the Data Lab sizes its virtual
            // rows; Settings and Controls copy the state into their controls.
            match page {
                Page::Data => {
                    let (summary, height, extent) = {
                        let wb = wb.borrow();
                        let height = f64::from(wb.row_height());
                        (rows_summary(&wb), height, height * wb.row_order.len() as f64)
                    };
                    last_span.set(None);
                    data_summary.set(summary);
                    data_line_height.set(height);
                    data_extent.set(extent);
                    draw_rows();
                }
                Page::Settings | Page::Controls => fluent.pull(&wb),
                Page::Notes | Page::Tasks => {}
            }
            let line = wb.borrow().status.clone();
            status.set(line);
            let (size, unit) = {
                let wb = wb.borrow();
                (f64::from(wb.text_size(BASE_TEXT)), f64::from(wb.spacing()))
            };
            if let Some(window) = window_ref.get() {
                if let Err(error) = window.set_font_size(size) {
                    eprintln!("font scale failed: {error:?}");
                }
            }
            if let Some(column) = main_column.get() {
                if let Err(error) = column.set_spacing(unit) {
                    eprintln!("density failed: {error:?}");
                }
            }
            sync_material(&app, window_ref.get().as_ref(), &wb, &material_state);
        }
    };
    render();
    fluent.bind(scope, &wb, render.clone())?;

    // Reactions to edits made through two-way bindings.
    {
        let (wb, render) = (wb.clone(), render.clone());
        scope.effect(move || {
            let q = query.get();
            wb.borrow_mut().search(&q);
            render();
            Ok(())
        })?;
    }
    {
        let (wb, render, app) = (wb.clone(), render.clone(), scope.clone());
        scope.effect(move || {
            let text = body.get();
            let app = app.clone();
            if wb.borrow().current.is_none() {
                return Ok(());
            }
            let shown = wb.borrow().show_preview;
            preview.set(if shown { preview_text(&text) } else { String::new() });
            wb.borrow_mut().edited(text);
            let (wb, render, waiter) = (wb.clone(), render.clone(), app.clone());
            // Each edit schedules one check; the core writes only after the
            // quiet period following the last edit.
            app.spawn_local(async move {
                // Re-check while the edit is not yet written: the timer may
                // fire early, and a later edit restarts the quiet period.
                loop {
                    waiter.delay(AUTOSAVE_CHECK_DELAY)?.await?;
                    let mut wb = wb.borrow_mut();
                    wb.tick();
                    if !wb.has_unsaved() {
                        break;
                    }
                }
                render();
                Ok::<(), rustolonia::Error>(())
            })?;
            Ok(())
        })?;
    }
    {
        let (wb, render) = (wb.clone(), render.clone());
        scope.effect(move || {
            let f = row_filter.get();
            // Effects run once on mount; an empty filter before the Data Lab
            // has loaded is a no-op, and loading here would read 10k rows at
            // startup and spend the Data Lab's first table marker early.
            if f.is_empty() && wb.borrow().rows().is_empty() {
                return Ok(());
            }
            wb.borrow_mut().filter_rows(&f);
            render();
            Ok(())
        })?;
    }

    {
        let (wb, render) = (wb.clone(), render.clone());
        scope.effect(move || {
            let text = gallery_field.get();
            let changed = {
                let mut wb = wb.borrow_mut();
                let changed = wb.gallery.text != text;
                wb.gallery.text = text;
                wb.gallery.clamp();
                changed
            };
            if changed {
                render();
            }
            Ok(())
        })?;
    }

    // A click on a list row: opens the note, or selects the task that the
    // task buttons act on. Rebuilding the list clears the selection (-1).
    {
        let (wb, render) = (wb.clone(), render.clone());
        scope.effect(move || {
            let Ok(index) = usize::try_from(selected.get()) else {
                return Ok(());
            };
            let page = wb.borrow().page;
            if page == Page::Tasks {
                wb.borrow_mut().selected_task = index;
                render();
                return Ok(());
            }
            if page != Page::Notes {
                return Ok(());
            }
            let id = wb.borrow().heads.get(index).map(|h| h.id.clone());
            if let Some(id) = id {
                let opened = wb.borrow_mut().open_note(&id);
                if let Some(text) = opened {
                    let name = wb.borrow().current.as_ref().map(|h| h.title.clone());
                    title.set(name.unwrap_or_default());
                    preview.set(preview_text(&text));
                    body.set(text);
                }
            }
            render();
            Ok(())
        })?;
    }

    // A task row's check box: toggles that visible task.
    {
        let (wb, render) = (wb.clone(), render.clone());
        scope.effect(move || {
            let Ok(row) = usize::try_from(toggle_row.get()) else {
                return Ok(());
            };
            toggle_row.set(-1);
            let index = wb.borrow().visible_task_at(row);
            if let Some(index) = index {
                wb.borrow_mut().toggle_task(index);
                render();
            }
            Ok(())
        })?;
    }

    // One handler per button, each a thin call into the Workbench.
    let act = |f: Rc<dyn Fn(&mut Workbench)>| {
        let (wb, render) = (wb.clone(), render.clone());
        move |_| {
            f(&mut wb.borrow_mut());
            render();
        }
    };
    let show = |page: Page| act(Rc::new(move |wb| wb.show(page)));
    let filter = |f: TaskFilter| act(Rc::new(move |wb| wb.set_task_filter(f)));
    let sort = |k: SortKey| act(Rc::new(move |wb| wb.sort_rows(k)));
    let rename = act(Rc::new(move |wb| wb.rename_current(&title.get_untracked())));
    let archive = act(Rc::new(Workbench::archive_current));
    let complete = act(Rc::new(Workbench::complete_visible));
    let setting = |f: fn(&mut Workbench)| act(Rc::new(f));
    let gal = |f: fn(&mut Gallery)| {
        act(Rc::new(move |wb: &mut Workbench| {
            f(&mut wb.gallery);
            wb.gallery.clamp();
        }))
    };
    // Per-task actions act on the selected task (a click in the list, or
    // Ctrl+J/K).
    let on_task = |f: fn(&mut Workbench, usize)| {
        let (wb, render) = (wb.clone(), render.clone());
        move |_| {
            let position = wb.borrow().selected_task;
            let index = wb.borrow().visible_task_at(position);
            if let Some(index) = index {
                f(&mut wb.borrow_mut(), index);
            }
            render();
        }
    };
    let task_priority = on_task(|wb, i| wb.cycle_priority(i));
    let task_earlier = on_task(|wb, i| wb.shift_due(i, -1));
    let task_later = on_task(|wb, i| wb.shift_due(i, 1));
    let new_note = {
        let (wb, render) = (wb.clone(), render.clone());
        move |_| {
            let opened = wb.borrow_mut().new_note();
            if let Some(text) = opened {
                title.set(String::from("Untitled"));
                body.set(text);
            }
            render();
        }
    };

    // The shared keyboard contract. Key-down bubbles from the focused
    // control to the window; a TextBox does not handle these Ctrl chords.
    let on_key = {
        let (wb, render) = (wb.clone(), render.clone());
        move |event: &mut rustolonia::ControlKeyDownEventArgs| {
            let mods = event.key_modifiers;
            if event.key == rustolonia::Key::Escape && mods == rustolonia::KeyModifiers::NONE {
                // Escape closes the gallery's top layer.
                if wb.borrow_mut().dismiss_top() {
                    event.handled = true;
                    render();
                }
                return;
            }
            if mods.contains(rustolonia::KeyModifiers::ALT)
                || !mods.contains(rustolonia::KeyModifiers::CONTROL)
            {
                return;
            }
            let shift = mods.contains(rustolonia::KeyModifiers::SHIFT);
            let Some(action) = contract_key(event.key).and_then(|c| action_for(c, true, shift)) else {
                return;
            };
            event.handled = true;
            let effect = wb.borrow_mut().apply(action);
            if let Effect::OpenEditor(text) = effect {
                let name = wb.borrow().current.as_ref().map(|h| h.title.clone());
                title.set(name.unwrap_or_else(|| String::from("Untitled")));
                preview.set(preview_text(&text));
                body.set(text);
                if let Some(editor) = body_box.get() {
                    let focused = editor.focus_with_navigation_method_and_key_modifiers(
                        rustolonia::NavigationMethod::Unspecified,
                        rustolonia::KeyModifiers::NONE,
                    );
                    if let Err(error) = focused {
                        eprintln!("editor focus failed: {error:?}");
                    }
                }
            }
            render();
        }
    };

    let [font_90, font_100, font_110, font_125] = fluent.font;
    let [view_list, view_board, view_calendar] = fluent.view;
    let [backdrop_none, backdrop_mica, backdrop_mica_alt, backdrop_acrylic] = fluent.backdrop;
    let [filter_all, filter_open, filter_done] = task_filter;
    let outline = outline_view(&fluent);

    scope.mount_view(rsx! {
        Window {
            title: TITLE,
            node_ref: window_ref,
            on_key_down: on_key,
            width: 1180.0,
            height: 760.0,
            // The page layout, with the toast host over it.
            Grid {
            // A dock panel: every child docks left by default and the last
            // one fills what is left, so the page column has a bounded width
            // and its button rows wrap instead of running past the edge.
            DockPanel {
                margin: 8.0,
                // Text sits on opaque "layer" cards, never on the backdrop:
                // over translucent pixels Avalonia's glyph edges smear.
                Border {
                    class: "layer",
                    margin: (0.0, 0.0, 8.0, 0.0),
                    padding: 10.0,
                StackPanel {
                    orientation: Orientation::Vertical,
                    width: 176.0,
                    spacing: 6.0,
                    // Page icons: the shared Fluent System Icons set as Segoe Fluent Icons glyphs (pulsebench_fluent::Icon::PAGES).
                    TextBlock { font_size: 20.0, "PulseBench" }
                    Button {
                        on_click: show(Page::Notes),
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock { font_family: "Segoe Fluent Icons", "\u{E70B}" }
                            TextBlock { "Notes" }
                        }
                    }
                    Button {
                        on_click: show(Page::Tasks),
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock { font_family: "Segoe Fluent Icons", "\u{E73A}" }
                            TextBlock { "Tasks" }
                        }
                    }
                    Button {
                        on_click: show(Page::Data),
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock { font_family: "Segoe Fluent Icons", "\u{E80A}" }
                            TextBlock { "Data Lab" }
                        }
                    }
                    Button {
                        on_click: show(Page::Settings),
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock { font_family: "Segoe Fluent Icons", "\u{E713}" }
                            TextBlock { "Settings" }
                        }
                    }
                    Button {
                        on_click: show(Page::Controls),
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock { font_family: "Segoe Fluent Icons", "\u{E74C}" }
                            TextBlock { "Controls" }
                        }
                    }
                    TextBlock { font_size: 11.0, text: status }
                    TextBlock { font_size: 10.0, width: 170.0, text_wrapping: TextWrapping::Wrap, text: help }
                }
                }
                // The page: its toolbar on top, its content filling the rest.
                Border {
                    class: "layer",
                    padding: 12.0,
                Grid {
                    node_ref: page_area,
                    row_definitions: tracks![auto, 1*],
                    row_spacing: 8.0,
                StackPanel {
                    orientation: Orientation::Vertical,
                    node_ref: main_column,
                    spacing: 8.0,
                    TextBox { placeholder_text: "Search notes", node_ref: search_box, text: query.two_way() }
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        is_visible: parts.notes,
                        item_spacing: 8.0,
                        line_spacing: 4.0,
                        Button { on_click: new_note, "New note" }
                        TextBox { placeholder_text: "Title", width: 320.0, text: title.two_way() }
                        Button { on_click: rename, "Rename" }
                        Button { on_click: archive, "Archive" }
                    }
                    // Tasks: the filter as radios, commands for the selected
                    // task; each row's check box completes or reopens it.
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        is_visible: parts.tasks,
                        item_spacing: 16.0,
                        line_spacing: 4.0,
                        RadioButton { group_name: "tasks", checked: filter_all, on_click: filter(TaskFilter::All), "All" }
                        RadioButton { group_name: "tasks", checked: filter_open, on_click: filter(TaskFilter::Open), "Open" }
                        RadioButton { group_name: "tasks", checked: filter_done, on_click: filter(TaskFilter::Done), "Done" }
                        Button { on_click: complete, "Complete visible" }
                        Button { on_click: task_priority, "Priority" }
                        Button { on_click: task_earlier, "Due −1" }
                        Button { on_click: task_later, "Due +1" }
                    }
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        is_visible: parts.data,
                        item_spacing: 8.0,
                        line_spacing: 4.0,
                        TextBox { placeholder_text: "Filter rows", width: 240.0, text: row_filter.two_way() }
                        Button { on_click: sort(SortKey::Id), "Id" }
                        Button { on_click: sort(SortKey::Name), "Name" }
                        Button { on_click: sort(SortKey::Category), "Category" }
                        Button { on_click: sort(SortKey::Region), "Region" }
                        Button { on_click: sort(SortKey::Amount), "Amount" }
                        Button { on_click: sort(SortKey::Quantity), "Qty" }
                        Button { on_click: sort(SortKey::Score), "Score" }
                    }
                    TextBlock { is_visible: parts.data, text: data_summary }
                }
                // List, editor and preview share the rest: a fixed list
                // column, the other two split what is left.
                Grid {
                    grid_row: 1,
                    column_definitions: tracks![480px, 1*, 1*],
                    column_spacing: 8.0,
                    ListBox {
                        node_ref: list_box,
                        is_visible: parts.list,
                        selected_index: selected.two_way(),
                    }
                    ScrollViewer {
                        is_visible: parts.settings,
                        grid_column_span: 3,
                        vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        StackPanel {
                            orientation: Orientation::Vertical,
                            spacing: 10.0,
                            TextBlock { font_size: 20.0, "Appearance" }
                            ToggleSwitch { on_content: "On", off_content: "Off", checked: fluent.dark.two_way(), "Dark theme" }
                            ToggleSwitch { on_content: "On", off_content: "Off", checked: fluent.compact.two_way(), "Compact density" }
                            TextBlock { "Font scale" }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 24.0,
                                RadioButton { group_name: "font", checked: font_90, on_click: setting(|wb| wb.set_font_scale(90)), "90%" }
                                RadioButton {
                                    group_name: "font", checked: font_100, on_click: setting(|wb| wb.set_font_scale(100)), "100%"
                                }
                                RadioButton {
                                    group_name: "font", checked: font_110, on_click: setting(|wb| wb.set_font_scale(110)), "110%"
                                }
                                RadioButton {
                                    group_name: "font", checked: font_125, on_click: setting(|wb| wb.set_font_scale(125)), "125%"
                                }
                            }
                            ToggleSwitch { on_content: "On", off_content: "Off", checked: fluent.animations.two_way(), "Animations" }
                            TextBlock { "Window backdrop" }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 24.0,
                                RadioButton {
                                    group_name: "backdrop",
                                    checked: backdrop_none,
                                    on_click: setting(|wb| winui::choose(wb, Backdrop::None)),
                                    "None"
                                }
                                RadioButton {
                                    group_name: "backdrop",
                                    checked: backdrop_mica,
                                    on_click: setting(|wb| winui::choose(wb, Backdrop::Mica)),
                                    "Mica"
                                }
                                RadioButton {
                                    group_name: "backdrop",
                                    checked: backdrop_mica_alt,
                                    on_click: setting(|wb| winui::choose(wb, Backdrop::MicaAlt)),
                                    "Mica Alt"
                                }
                                RadioButton {
                                    group_name: "backdrop",
                                    checked: backdrop_acrylic,
                                    on_click: setting(|wb| winui::choose(wb, Backdrop::Acrylic)),
                                    "Acrylic"
                                }
                            }
                            ToggleSwitch { on_content: "On", off_content: "Off", checked: fluent.tray.two_way(), "Minimise to tray" }
                            ToggleSwitch {
                                on_content: "On",
                                off_content: "Off",
                                checked: fluent.preview.two_way(),
                                "Show preview beside the editor"
                            }
                            Button {
                                horizontal_alignment: HorizontalAlignment::Left,
                                on_click: setting(|wb| { let _ = wb.apply(Action::TourStep); }),
                                "Next tour step"
                            }
                            TextBlock { font_size: 20.0, "Keyboard shortcuts" }
                            TextBlock { text_wrapping: TextWrapping::Wrap, text: help }
                        }
                    }
                    ScrollViewer {
                        is_visible: parts.controls,
                        grid_column_span: 3,
                        vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        StackPanel {
                            orientation: Orientation::Vertical,
                            spacing: 10.0,
                            TextBlock { font_size: 20.0, "Controls & accessibility" }
                            TabControl {
                                selected_index: fluent.tab.two_way(),
                                item: TabItem::el().header(gallery::TABS[0]).content("General tab content"),
                                item: TabItem::el().header(gallery::TABS[1]).content("Editor tab content"),
                                item: TabItem::el().header(gallery::TABS[2]).content("Advanced tab content"),
                            }
                            { outline }
                            Button {
                                horizontal_alignment: HorizontalAlignment::Left,
                                on_click: gal(|g| g.clicks = g.clicks.saturating_add(1)),
                                TextBlock { text: fluent.pressed }
                            }
                            ToggleSwitch { on_content: "On", off_content: "Off", checked: fluent.switch_on.two_way(), "Switch" }
                            CheckBox { checked: fluent.remember.two_way(), "Remember me" }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 24.0,
                                RadioButton { group_name: "view", checked: view_list, on_click: gal(|g| g.radio = 0), "List" }
                                RadioButton { group_name: "view", checked: view_board, on_click: gal(|g| g.radio = 1), "Board" }
                                RadioButton { group_name: "view", checked: view_calendar, on_click: gal(|g| g.radio = 2), "Calendar" }
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 12.0,
                                TextBlock { width: 80.0, vertical_alignment: VerticalAlignment::Center, "Choice" }
                                ComboBox {
                                    width: 200.0,
                                    selected_index: fluent.choice.two_way(),
                                    item: ComboBoxItem::el().content(gallery::CHOICES[0]),
                                    item: ComboBoxItem::el().content(gallery::CHOICES[1]),
                                    item: ComboBoxItem::el().content(gallery::CHOICES[2]),
                                    item: ComboBoxItem::el().content(gallery::CHOICES[3]),
                                }
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 12.0,
                                TextBlock {
                                    width: 80.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    text: fmt!("Slider {:.0}", fluent.slider.get()),
                                }
                                Slider { width: 320.0, minimum: 0.0, maximum: 100.0, value: fluent.slider.two_way() }
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 12.0,
                                TextBlock {
                                    width: 80.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    text: fmt!("Progress {:.0}%", fluent.progress.get()),
                                }
                                ProgressBar {
                                    width: 320.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    minimum: 0.0,
                                    maximum: 100.0,
                                    value: fluent.progress,
                                }
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 8.0,
                                TextBlock { width: 80.0, vertical_alignment: VerticalAlignment::Center, "Number" }
                                Button { on_click: gal(|g| g.number -= 1), "−" }
                                TextBlock { vertical_alignment: VerticalAlignment::Center, text: fluent.number }
                                Button { on_click: gal(|g| g.number += 1), "+" }
                                Button { on_click: gal(|g| g.date_day -= 1), "◀" }
                                TextBlock { vertical_alignment: VerticalAlignment::Center, text: fluent.date }
                                Button { on_click: gal(|g| g.date_day += 1), "▶" }
                            }
                            TextBox {
                                placeholder_text: "Gallery text",
                                width: 320.0,
                                horizontal_alignment: HorizontalAlignment::Left,
                                text: gallery_field.two_way(),
                            }
                            // Real surfaces, wired in `layers.rs` after mount.
                            WrapPanel {
                                orientation: Orientation::Horizontal,
                                item_spacing: 8.0,
                                line_spacing: 4.0,
                                Button { node_ref: popover_button, "Popover" }
                                Button { node_ref: menu_button, "Menu" }
                                Button { node_ref: dialog_button, "Open dialog" }
                                Button { node_ref: toast_button, "Show toast" }
                            }
                            TextBlock { text_wrapping: TextWrapping::Wrap, text: fluent.layers }
                        }
                    }
                    ScrollViewer {
                        node_ref: data_scroll,
                        is_visible: parts.data,
                        grid_column_span: 3,
                        vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        Grid {
                            height: data_extent,
                            TextBlock {
                                vertical_alignment: VerticalAlignment::Top,
                                margin: data_margin,
                                line_height: data_line_height,
                                font_family: "Cascadia Mono, Consolas",
                                text: data_text,
                            }
                        }
                    }
                    TextBox {
                        grid_column: 1,
                        is_visible: parts.notes,
                        accepts_return: true,
                        text_wrapping: TextWrapping::Wrap,
                        node_ref: body_box,
                        text: body.two_way(),
                    }
                    TextBlock {
                        grid_column: 2,
                        is_visible: parts.notes,
                        text_wrapping: TextWrapping::Wrap,
                        text: preview,
                    }
                }
                }
                }
            }
            WindowNotificationManager {
                node_ref: toasts,
                position: NotificationPosition::BottomRight,
                max_items: 3,
            }
            }
        }
    })?;

    // The view is mounted; the hub validates real readiness with a typed
    // search.
    // The search box owns the keyboard at startup.
    if let Some(search) = search_box.get() {
        search.focus_with_navigation_method_and_key_modifiers(
            rustolonia::NavigationMethod::Unspecified,
            rustolonia::KeyModifiers::NONE,
        )?;
    }
    if let Some(scroll) = data_scroll.get() {
        scroll.on_scroll_changed(scope, move |_| draw_rows())?;
    }
    let anchors = (popover_button.get(), menu_button.get(), dialog_button.get(), toast_button.get());
    if let ((Some(popover), Some(menu), Some(dialog), Some(toast)), Some(page), Some(toasts)) =
        (anchors, page_area.get(), toasts.get())
    {
        let layer_render: Render = Rc::new(render.clone());
        layers::attach(scope, &wb, &layer_render, Targets { popover, menu, dialog, toast, page, toasts })?;
    }
    wb.borrow_mut().frame_presented("after-mount");
    // Apply the font scale and theme now that the window exists, and the
    // backdrop once the window is on screen.
    render();
    let waiter = scope.clone();
    scope.spawn_local(async move {
        waiter.delay(MATERIAL_SETTLE)?.await?;
        sync_material(&waiter, window_ref.get().as_ref(), &wb, &material_state);
        Ok::<(), rustolonia::Error>(())
    })?;
    Ok(())
}

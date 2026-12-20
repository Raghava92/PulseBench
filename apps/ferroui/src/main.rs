//! PulseBench Workbench, FerroUI contender.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.
//!
//! API shape follows the published 0.5.0 `hello` example (application class,
//! `Window`, `StackPanel`, `TextBlock`, `Button::click`, `DispatcherTimer`).
//! Members used beyond that example are Avalonia's, in FerroUI's snake_case
//! naming, and are listed in `apps/ferroui/ASSUMPTIONS.md` for the first
//! compile.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use ferroui::base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui::base::media::{FontFamily, FontWeight, TextWrapping};
use ferroui::base::input::{InputElement, Key, KeyEventArgs, KeyModifiers};
use ferroui::base::interactivity::RoutingStrategies;
use ferroui::base::styling::ThemeVariant;
use ferroui::base::media::ScaleTransform;
use ferroui::base::rendering::composition::system_backdrops::MicaKind;
use ferroui::controls::media::{DesktopAcrylicBackdrop, MicaBackdrop, SystemBackdrop};
use ferroui::themes_winui::WinUITheme;
use ferroui::controls::{
    CheckBox, Dock, DockPanel, IItemsList, ItemsSource, LayoutTransformControl, ListBox, ProgressBar, RadioButton, ScrollViewer, Slider,
    ToggleSwitch,
};
use ferroui::prelude::*;
use ferroui_system::Subscription;
use pulsebench_fluent::{Icon, ICON_FONT};
use pulsebench_core::app::{AUTOSAVE_DELAY, FONT_SCALES};
use pulsebench_core::gallery;
use pulsebench_core::markdown::{self, Block, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{action_for, help_line};
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use pulsebench_core::markers;
use pulsebench_material::{self as material, WindowMaterial};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const CANDIDATE: &str = "ferroui";
const TITLE: &str = "PulseBench Workbench (FerroUI)";
/// Everything the event handlers share. One instance per window, owned by
/// the closures through `Rc`; the UI thread is the only thread that touches
/// it.
struct Ui {
    wb: RefCell<Workbench>,
    status: Ref<TextBlock>,
    content: Ref<StackPanel>,
    autosave: RefCell<Option<Subscription>>,
    /// The note editor of the current page, if the Notes page shows one.
    editor_box: RefCell<Option<Ref<TextBox>>>,
    /// A pending one-shot that focuses the editor after layout.
    focus_later: RefCell<Option<Subscription>>,
    /// Scales the whole window content by the font-scale setting.
    zoom: Ref<LayoutTransformControl>,
    /// The main window, once created (stage 5 sets its system backdrop).
    window: RefCell<Option<Ref<Window>>>,
    /// The (mica, dark) pair last applied, once the window was open.
    material: Cell<Option<(WindowMaterial, bool)>>,
    /// A pending one-shot that reads the backdrop back from DWM.
    material_check: RefCell<Option<Subscription>>,
}

thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
    static BOOT: RefCell<Option<Workbench>> = const { RefCell::new(None) };
    /// Layout spacing unit from the density setting, read by `row`/`column`.
    static UNIT: Cell<f64> = const { Cell::new(8.0) };
}

/// The font scale zooms the whole content, so every control and its layout
/// grow together; FerroUI has no global text-size setting.
fn apply_scale(ui: &Rc<Ui>) {
    let factor = f64::from(ui.wb.borrow().font_scale) / 100.0;
    let transform = (factor != 1.0).then(|| ScaleTransform::with_scale(factor, factor).into());
    ui.zoom.set_layout_transform(transform);
}

/// WinUI 3's `SolidBackgroundFillColorBase`, light theme (#F3F3F3).
const WINUI_BASE_LIGHT: (u8, u8, u8) = (0xF3, 0xF3, 0xF3);
/// WinUI 3's `SolidBackgroundFillColorBase`, dark theme (#202020).
const WINUI_BASE_DARK: (u8, u8, u8) = (0x20, 0x20, 0x20);

/// Toolkit setting holding the window material chosen while the backdrop setting is on.
const MATERIAL_KEY: &str = "ferroui.material";

/// The material the settings ask for: Solid while the backdrop setting is off.
fn window_material(wb: &Workbench) -> WindowMaterial {
    WindowMaterial::resolve(wb.mica, wb.toolkit_setting(MATERIAL_KEY).as_deref())
}

/// Stage 5: FerroUI's own system backdrop, Mica, Mica Alt or Desktop Acrylic (DWM draws it behind the
/// transparent client area) when the setting is on. What DWM holds is read
/// back shortly after and reported.
fn apply_material(ui: &Rc<Ui>) {
    let want = {
        let wb = ui.wb.borrow();
        (window_material(&wb), wb.dark)
    };
    if ui.material.get() == Some(want) {
        return;
    }
    let Some(window) = ui.window.borrow().clone() else { return };
    let previous = ui.material.get();
    ui.material.set(Some(want));
    // A theme switch alone keeps the live backdrop: FerroUI's backdrop follows the theme itself, and replacing
    // it tears the controller down and up, which flashed the window (user report, 17 Dec).
    if previous.map(|(material, _)| material) != Some(want.0) {
        window.set_system_backdrop(backdrop_for(want.0));
    }
    // Over a backdrop the window stays clear; Solid repaints the WinUI base fill only when needed.
    if want.0 == WindowMaterial::Solid || previous.is_none_or(|(material, _)| material == WindowMaterial::Solid) {
        window.set_background(Some(window_fill(want)));
    }
    schedule_material_check(ui);
}

/// FerroUI's system backdrop object for a material; `None` for Solid.
fn backdrop_for(material: WindowMaterial) -> Option<Ref<SystemBackdrop>> {
    match material {
        WindowMaterial::Solid => None,
        WindowMaterial::Mica | WindowMaterial::MicaAlt => {
            let mica = MicaBackdrop::new();
            mica.set_kind(if material == WindowMaterial::MicaAlt { MicaKind::BaseAlt } else { MicaKind::Base });
            Some(mica.upcast())
        }
        WindowMaterial::Acrylic => Some(DesktopAcrylicBackdrop::new().upcast()),
    }
}

/// The window background: clear over a backdrop so it shows; otherwise WinUI's own base fill (the WinUI
/// theme sets no window background, which showed black).
fn window_fill(want: (WindowMaterial, bool)) -> Rc<dyn ferroui::base::media::IBrush> {
    if want.0 != WindowMaterial::Solid {
        return ferroui::base::media::Brushes::transparent();
    }
    let (r, g, b) = if want.1 { WINUI_BASE_DARK } else { WINUI_BASE_LIGHT };
    let color = ferroui::base::media::Color::from_rgb(r, g, b);
    Rc::new(ferroui::base::media::immutable::ImmutableSolidColorBrush::new(color))
}

/// Reads back, shortly after, what DWM holds for the window and reports it.
fn schedule_material_check(ui: &Rc<Ui>) {
    let check = DispatcherTimer::run_once(
        || {
            let Some(ui) = current_ui() else { return };
            let held = material::own_window(TITLE).and_then(|hwnd| material::backdrop_type(hwnd).ok());
            let mut wb = ui.wb.borrow_mut();
            let expected = window_material(&wb).dwm();
            let detail = match (wb.mica, held) {
                (false, _) => markers::MATERIAL_NEUTRAL,
                (true, Some(kind)) if kind == expected => markers::MATERIAL_MICA,
                (true, _) => markers::MATERIAL_UNAVAILABLE,
            };
            wb.material_applied(detail);
            drop(wb);
            *ui.material_check.borrow_mut() = None;
        },
        std::time::Duration::from_millis(250),
        DispatcherPriority::NORMAL,
    );
    *ui.material_check.borrow_mut() = Some(check);
}

fn current_ui() -> Option<Rc<Ui>> {
    UI.with(|slot| slot.borrow().clone())
}

fn text(content: &str) -> Ref<TextBlock> {
    let block = TextBlock::new();
    block.set_text(Some(content));
    block
}

fn button(label: &str, on_click: impl Fn(&Rc<Ui>) + 'static) -> Ref<Button> {
    let b = Button::new();
    b.set_content(Some(Rc::new(label.to_string())));
    b.click(move |_, _| {
        if let Some(ui) = current_ui() {
            on_click(&ui);
            refresh(&ui);
        }
    });
    b
}

/// A list item: `ItemCollection::add` takes an optional dynamic value.
fn item(text: String) -> Option<Rc<dyn ferroui::base::AnyValue>> {
    Some(Rc::new(text))
}

fn row() -> Ref<StackPanel> {
    let panel = StackPanel::new();
    panel.set_orientation(Orientation::Horizontal);
    panel.set_spacing(UNIT.get());
    panel
}

fn column() -> Ref<StackPanel> {
    let panel = StackPanel::new();
    panel.set_spacing(UNIT.get() - 2.0);
    panel
}

fn apply_theme(dark: bool) {
    if let Some(app) = Application::current() {
        app.set_requested_theme_variant(Some(if dark {
            ThemeVariant::dark()
        } else {
            ThemeVariant::light()
        }));
    }
}

#[repr(C)]
/// The FerroUI application class: installs the WinUI theme (Windows 11's
/// WinUI 3 control styles) and opens the
/// main window once the framework has initialised.
pub struct App {
    base: Application,
}

ferro_class!(App: Application);
ferro_impl_classes!(App: FerroObjectImpl);

impl NewApplication for App {
    fn new_application() -> Ref<Self> {
        instantiate(Self {
            base: Application::construct(),
        })
    }
}

impl ApplicationImpl for App {
    fn initialize(this: &Self) {
        Self::parent_initialize(this);
        this.set_name(Some(TITLE.to_string()));
        this.styles().add(WinUITheme::new().as_style());
    }

    fn on_framework_initialization_completed(this: &Self) {
        let lifetime = this.application_lifetime();
        if let Some(desktop) = lifetime
            .as_ref()
            .and_then(|lifetime| lifetime.as_classic_desktop_style_application_lifetime())
        {
            if let Some(wb) = BOOT.with(|slot| slot.borrow_mut().take()) {
                desktop.set_main_window(Some(create_main_window(wb)));
            }
        }
        Self::parent_on_framework_initialization_completed(this);
    }
}

fn schedule_autosave(ui: &Rc<Ui>) {
    // Replacing the guard drops (cancels) the previous timer: one pending
    // timer at most, and none while nothing is unsaved.
    let timer = DispatcherTimer::run_once(
        || {
            if let Some(ui) = current_ui() {
                ui.wb.borrow_mut().tick();
                *ui.autosave.borrow_mut() = None;
                refresh_status(&ui);
            }
        },
        AUTOSAVE_DELAY,
        DispatcherPriority::NORMAL,
    );
    *ui.autosave.borrow_mut() = Some(timer);
}

fn refresh_status(ui: &Rc<Ui>) {
    let status = ui.wb.borrow().status.clone();
    ui.status.set_text(Some(status.as_str()));
}

fn preview(body: &str) -> Ref<StackPanel> {
    let panel = column();
    for block in markdown::parse(body) {
        let line = match block {
            Block::Heading { level, spans } => {
                let t = text(&markdown::plain(&spans));
                t.set_font_size(26.0 - f64::from(level) * 2.0);
                t.set_font_weight(FontWeight::Bold);
                t
            }
            Block::Paragraph(spans) => {
                let t = text(&markdown::plain(&spans));
                t.set_text_wrapping(TextWrapping::Wrap);
                t
            }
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
                let t = text(&format!("{bullet} {}", markdown::plain(&spans)));
                t.set_margin(Thickness::new(f64::from(depth) * 16.0, 0.0, 0.0, 0.0));
                t
            }
            Block::Code { text: code, .. } => {
                let t = text(&code);
                t.set_font_family(FontFamily::new("Consolas"));
                t
            }
            Block::Table { header, rows } => {
                let mut lines = vec![header.join(" | ")];
                lines.extend(rows.iter().map(|cells| cells.join(" | ")));
                let t = text(&lines.join("\n"));
                t.set_font_family(FontFamily::new("Consolas"));
                t
            }
            Block::Rule => text("────────────"),
        };
        panel.children().add(line);
    }
    panel
}

fn notes_page(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let page = row();
    let left = column();
    left.set_width(300.0);
    left.children().add(button("New note", |ui| {
        ui.wb.borrow_mut().new_note();
    }));

    // A ListBox virtualises its items by default (VirtualizingStackPanel).
    let list = ListBox::new();
    list.set_height(600.0);
    let wb = ui.wb.borrow();
    let ids: Vec<String> = wb.heads.iter().map(|h| h.id.clone()).collect();
    for head in &wb.heads {
        list.items()
            .add(item(format!("{}  ·  {}", head.title, head.folder)));
    }
    if let Some(current) = wb.current.as_ref() {
        if let Some(index) = ids.iter().position(|id| *id == current.id) {
            list.set_selected_index(index as i32);
        }
    }
    let current_body = wb.current.as_ref().map(|head| head.id.clone());
    drop(wb);
    // A weak reference: the handler must not keep its own list alive.
    let list_ref = list.downgrade();
    let _ = list.selection_changed(move |_, _| {
        let Some(sender) = list_ref.upgrade() else { return };
        let Ok(index) = usize::try_from(sender.selected_index()) else {
            return;
        };
        let (Some(ui), Some(id)) = (current_ui(), ids.get(index)) else {
            return;
        };
        let already = ui.wb.borrow().current.as_ref().map(|h| h.id == *id) == Some(true);
        if !already && ui.wb.borrow_mut().open_note(id).is_some() {
            refresh(&ui);
        }
    });
    left.children().add(list);
    page.children().add(left);

    if current_body.is_some() {
        page.children().add(editor(ui));
    } else {
        page.children().add(text("Select a note"));
    }
    page
}

fn editor(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let right = column();
    let id = ui.wb.borrow().current.as_ref().map(|h| h.id.clone());
    let title_text = ui
        .wb
        .borrow()
        .current
        .as_ref()
        .map(|h| h.title.clone())
        .unwrap_or_default();
    // Re-reading the body keeps the editor equal to the store; a pending
    // edit is flushed by `open_note` first.
    let body = id
        .as_deref()
        .and_then(|id| ui.wb.borrow_mut().open_note(id))
        .unwrap_or_default();

    let bar = row();
    let title = TextBox::new();
    title.set_text(Some(title_text.as_str()));
    title.set_width(320.0);
    let title_for_rename = title.clone();
    bar.children().add(title);
    bar.children().add(button("Rename", move |ui| {
        let new_title = title_for_rename.text().unwrap_or_default();
        ui.wb.borrow_mut().rename_current(&new_title);
    }));
    bar.children().add(button("Archive", |ui| {
        ui.wb.borrow_mut().archive_current();
    }));
    right.children().add(bar);

    let panes = row();
    let source = TextBox::new();
    *ui.editor_box.borrow_mut() = Some(source.clone());
    source.set_accepts_return(true);
    source.set_text_wrapping(TextWrapping::Wrap);
    source.set_width(460.0);
    source.set_height(560.0);
    source.set_text(Some(body.as_str()));
    let preview_host = ScrollViewer::new();
    preview_host.set_width(460.0);
    preview_host.set_height(560.0);
    preview_host.set_content(Some(Control::boxed(preview(&body))));
    let preview_for_edit = preview_host.clone();
    let source_ref = source.downgrade();
    let _ = source.text_changed(move |_, _| {
            let Some(sender) = source_ref.upgrade() else { return };
            let Some(ui) = current_ui() else { return };
            let body = sender.text().unwrap_or_default();
            preview_for_edit.set_content(Some(Control::boxed(preview(&body))));
            ui.wb.borrow_mut().edited(body);
            schedule_autosave(&ui);
        });
    panes.children().add(source);
    if ui.wb.borrow().show_preview {
        panes.children().add(preview_host);
    }
    right.children().add(panes);
    right
}

fn tasks_page(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let page = column();
    let filters = row();
    for filter in TaskFilter::ALL {
        filters.children().add(button(filter.label(), move |ui| {
            ui.wb.borrow_mut().set_task_filter(filter);
        }));
    }
    filters.children().add(button("Complete visible", |ui| {
        ui.wb.borrow_mut().complete_visible();
    }));
    page.children().add(filters);

    // Per-task buttons act on the selected task: one toolbar instead of six
    // controls per row. The old per-row layout built ~2,400 controls on every
    // action (300 tasks) and took ~330 ms, long enough for the hub's S07 to
    // see Windows' ghost window replace a hung FerroUI.
    let tools = row();
    tools.children().add(button("Toggle done", |ui| {
        let index = ui.wb.borrow().selected_index();
        if let Some(index) = index {
            ui.wb.borrow_mut().toggle_task(index);
        }
    }));
    tools.children().add(button("Priority", |ui| {
        let index = ui.wb.borrow().selected_index();
        if let Some(index) = index {
            ui.wb.borrow_mut().cycle_priority(index);
        }
    }));
    tools.children().add(button("Due −", |ui| {
        let index = ui.wb.borrow().selected_index();
        if let Some(index) = index {
            ui.wb.borrow_mut().shift_due(index, -1);
        }
    }));
    tools.children().add(button("Due +", |ui| {
        let index = ui.wb.borrow().selected_index();
        if let Some(index) = index {
            ui.wb.borrow_mut().shift_due(index, 1);
        }
    }));
    page.children().add(tools);

    // A ListBox virtualises its items, so only visible rows get containers.
    let list = ListBox::new();
    list.set_height(600.0);
    let wb = ui.wb.borrow();
    for index in wb.visible_tasks() {
        let task = &wb.tasks[index];
        let check = if task.status == Status::Done { "☑" } else { "☐" };
        let reminder = if task.reminder_day.is_some() { "  ⏰" } else { "" };
        list.items().add(item(format!(
            "{check}  {:<6}  {:<12}  {}{reminder}",
            task.priority.label(),
            Workbench::due_label(task),
            task.title
        )));
    }
    if wb.selected_index().is_some() {
        list.set_selected_index(i32::try_from(wb.selected_task).unwrap_or(-1));
    }
    drop(wb);
    // Choosing a row moves the shared selection; no rebuild, so the list
    // keeps its scroll position and focus.
    let list_ref = list.downgrade();
    let _ = list.selection_changed(move |_, _| {
        let Some(sender) = list_ref.upgrade() else { return };
        let Ok(position) = usize::try_from(sender.selected_index()) else {
            return;
        };
        if let Some(ui) = current_ui() {
            ui.wb.borrow_mut().selected_task = position;
        }
    });
    page.children().add(list);
    page
}

fn data_page(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let page = column();
    let filter = TextBox::new();
    filter.set_width(260.0);
    filter.set_placeholder_text(Some("Filter rows"));
    filter.set_text(Some(ui.wb.borrow().row_filter()));
    // Updating the source and totals keeps the filter box focused.
    let list = rows_view(ui);
    let list_for_filter = list.downgrade();
    let chart = row();
    fill_totals(&chart, &ui.wb.borrow());
    let chart_for_filter = chart.downgrade();
    let filter_ref = filter.downgrade();
    let _ = filter.text_changed(move |_, _| {
            let Some(sender) = filter_ref.upgrade() else { return };
            let Some(ui) = current_ui() else { return };
            let value = sender.text().unwrap_or_default();
            ui.wb.borrow_mut().filter_rows(&value);
            if let Some(list) = list_for_filter.upgrade() {
                list.set_items_source(Some(data_source(&ui)));
            }
            if let Some(chart) = chart_for_filter.upgrade() {
                fill_totals(&chart, &ui.wb.borrow());
            }
            refresh_status(&ui);
        });
    page.children().add(filter);

    page.children().add(chart);

    let (sort_key, descending) = ui.wb.borrow().sort();
    let header = row();
    for key in SortKey::ALL {
        let arrow = match (key == sort_key, descending) {
            (true, false) => " ▲",
            (true, true) => " ▼",
            (false, _) => "",
        };
        header.children().add(button(&format!("{}{arrow}", key.label()), move |ui| {
            ui.wb.borrow_mut().sort_rows(key);
        }));
    }
    page.children().add(header);

    page.children().add(list);
    page
}

fn fill_totals(chart: &StackPanel, wb: &Workbench) {
    chart.children().clear();
    for (name, sum) in wb.category_totals() {
        chart.children().add(text(&format!("{name}: {}", money(sum))));
    }
}

/// Supplies row strings to FerroUI's virtualising ListBox on demand.
/// The weak pointer avoids a cycle through the window's content.
struct DataRows(Weak<Ui>);

impl IItemsList for DataRows {
    fn count(&self) -> usize {
        self.0.upgrade().map_or(0, |ui| ui.wb.borrow().row_order.len())
    }

    fn get_at(&self, position: usize) -> Option<ferroui::base::BoxedValue> {
        let ui = self.0.upgrade()?;
        let wb = ui.wb.borrow();
        wb.row_at(position).and_then(|r| {
            item(format!(
                "{:>6}  {:<28} {:<10} {:<8} {:>14} {:>5} {:>8}",
                r.id,
                r.name,
                r.category,
                r.region,
                money(r.amount_cents),
                r.quantity,
                score(r.score_milli)
            ))
        })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn rows_view(ui: &Rc<Ui>) -> Ref<ListBox> {
    let list = ListBox::new();
    list.set_height(520.0);
    list.set_items_source(Some(data_source(ui)));
    list
}

fn data_source(ui: &Rc<Ui>) -> ItemsSource {
    ItemsSource::new(Rc::new(DataRows(Rc::downgrade(ui))))
}

fn heading(label: &str) -> Ref<TextBlock> {
    let t = text(label);
    t.set_font_size(20.0);
    t
}

/// A toggle switch whose click flips one setting and rebuilds the page.
fn switch(label: &str, on: bool, flip: impl Fn(&Rc<Ui>, bool) + 'static) -> Ref<ToggleSwitch> {
    let s = ToggleSwitch::new();
    s.set_content(Some(Rc::new(label.to_string())));
    s.set_is_checked(Some(on));
    s.click(move |_, _| {
        if let Some(ui) = current_ui() {
            flip(&ui, !on);
            refresh(&ui);
        }
    });
    s
}

fn check(label: &str, on: bool, flip: impl Fn(&Rc<Ui>, bool) + 'static) -> Ref<CheckBox> {
    let c = CheckBox::new();
    c.set_content(Some(Rc::new(label.to_string())));
    c.set_is_checked(Some(on));
    c.click(move |_, _| {
        if let Some(ui) = current_ui() {
            flip(&ui, !on);
            refresh(&ui);
        }
    });
    c
}

fn radio(label: &str, group: &str, on: bool, pick: impl Fn(&Rc<Ui>) + 'static) -> Ref<RadioButton> {
    let r = RadioButton::new();
    r.set_content(Some(Rc::new(label.to_string())));
    r.set_group_name(Some(group.to_string()));
    r.set_is_checked(Some(on));
    r.click(move |_, _| {
        if let Some(ui) = current_ui() {
            pick(&ui);
            refresh(&ui);
        }
    });
    r
}

fn settings_page(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let page = column();
    let wb = ui.wb.borrow();
    page.children().add(heading("Appearance"));
    page.children().add(switch("Dark theme", wb.dark, |ui, on| {
        ui.wb.borrow_mut().set_dark(on);
        apply_theme(on);
        apply_material(ui);
    }));
    page.children().add(switch("Compact density", wb.compact, |ui, on| {
        ui.wb.borrow_mut().set_compact(on);
    }));
    let scales = row();
    scales.children().add(text("Font scale"));
    for scale in FONT_SCALES {
        scales.children().add(radio(&format!("{scale}%"), "font-scale", wb.font_scale == scale, move |ui| {
            ui.wb.borrow_mut().set_font_scale(scale);
            apply_scale(ui);
        }));
    }
    page.children().add(scales);
    page.children().add(switch("Animations", wb.animations, |ui, on| {
        ui.wb.borrow_mut().set_animations(on);
    }));
    let materials = row();
    materials.children().add(text("Window material"));
    let chosen = window_material(&wb);
    for choice in WindowMaterial::ALL {
        materials.children().add(radio(choice.label(), "window-material", choice == chosen, move |ui| {
            {
                let mut wb = ui.wb.borrow_mut();
                wb.set_mica(choice != WindowMaterial::Solid);
                if choice != WindowMaterial::Solid {
                    wb.set_toolkit_setting(MATERIAL_KEY, choice.key());
                }
            }
            apply_material(ui);
        }));
    }
    page.children().add(materials);
    page.children().add(switch("Minimise to tray", wb.minimise_to_tray, |ui, on| {
        ui.wb.borrow_mut().set_minimise_to_tray(on);
    }));
    page.children().add(switch("Show preview beside the editor", wb.show_preview, |ui, on| {
        ui.wb.borrow_mut().set_show_preview(on);
    }));
    page.children().add(heading("Keyboard shortcuts"));
    let help = text(&help_line());
    help.set_text_wrapping(TextWrapping::Wrap);
    page.children().add(help);
    page
}

/// Buttons, switch, check box, radios, choice and the stepper fields.
fn gallery_inputs(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let panel = column();
    let g = ui.wb.borrow().gallery.clone();
    let buttons = row();
    buttons.children().add(button(&format!("Pressed {} times", g.clicks), |ui| {
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.clicks = gallery.clicks.saturating_add(1);
    }));
    buttons.children().add(button("⭐", |ui| {
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.clicks = gallery.clicks.saturating_add(1);
    }));
    panel.children().add(buttons);
    let label = if g.switch_on { "Switch: on" } else { "Switch: off" };
    panel.children().add(switch(label, g.switch_on, |ui, on| ui.wb.borrow_mut().gallery.switch_on = on));
    panel.children().add(check("Remember me", g.checked, |ui, on| ui.wb.borrow_mut().gallery.checked = on));
    let radios = row();
    for (i, name) in gallery::RADIOS.iter().enumerate() {
        radios.children().add(radio(name, "gallery-radio", g.radio == i, move |ui| {
            ui.wb.borrow_mut().gallery.radio = i;
        }));
    }
    panel.children().add(radios);
    let choices = row();
    choices.children().add(text("Choice"));
    for (i, name) in gallery::CHOICES.iter().enumerate() {
        choices.children().add(radio(name, "gallery-choice", g.choice == i, move |ui| {
            ui.wb.borrow_mut().gallery.choice = i;
        }));
    }
    panel.children().add(choices);
    panel.children().add(gallery_fields(&g));
    panel
}

/// Slider, text, number, date and progress. The slider and text box update
/// the core without a page rebuild, so dragging and typing are not cut off.
fn gallery_fields(g: &gallery::Gallery) -> Ref<StackPanel> {
    let panel = column();
    let slider_row = row();
    let slider_label = text(&format!("Slider {}", g.slider));
    let slider = Slider::new();
    slider.set_minimum(0.0);
    slider.set_maximum(f64::from(gallery::SLIDER_MAX));
    slider.set_range_value(f64::from(g.slider));
    slider.set_width(240.0);
    let label_for_slide = slider_label.clone();
    let slider_ref = slider.downgrade();
    let _ = slider.value_changed(move |_, _| {
        let (Some(sender), Some(ui)) = (slider_ref.upgrade(), current_ui()) else { return };
        let value = sender.value().round() as i32;
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.slider = value;
        gallery.clamp();
        label_for_slide.set_text(Some(format!("Slider {}", gallery.slider).as_str()));
    });
    slider_row.children().add(slider_label);
    slider_row.children().add(slider);
    panel.children().add(slider_row);

    let field = TextBox::new();
    field.set_width(260.0);
    field.set_text(Some(g.text.as_str()));
    let field_ref = field.downgrade();
    let _ = field.text_changed(move |_, _| {
        let (Some(sender), Some(ui)) = (field_ref.upgrade(), current_ui()) else { return };
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.text = sender.text().unwrap_or_default();
        gallery.clamp();
    });
    panel.children().add(field);

    let steppers = row();
    steppers.children().add(text("Number"));
    steppers.children().add(button("−", |ui| step_gallery(ui, |g| g.number -= 1)));
    steppers.children().add(text(&g.number.to_string()));
    steppers.children().add(button("+", |ui| step_gallery(ui, |g| g.number += 1)));
    steppers.children().add(button("◀", |ui| step_gallery(ui, |g| g.date_day -= 1)));
    steppers.children().add(text(&g.date_label()));
    steppers.children().add(button("▶", |ui| step_gallery(ui, |g| g.date_day += 1)));
    panel.children().add(steppers);

    let progress = ProgressBar::new();
    progress.set_minimum(0.0);
    progress.set_maximum(100.0);
    progress.set_range_value(f64::from(g.progress));
    progress.set_width(240.0);
    panel.children().add(progress);
    panel
}

fn step_gallery(ui: &Rc<Ui>, change: impl FnOnce(&mut gallery::Gallery)) {
    let gallery = &mut ui.wb.borrow_mut().gallery;
    change(gallery);
    gallery.clamp();
}

/// Toolbar, tabs and the outline.
fn gallery_structure(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let panel = column();
    let g = ui.wb.borrow().gallery.clone();
    let toolbar = row();
    for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
        let mark = if g.tool == Some(i) { "● " } else { "" };
        toolbar.children().add(button(&format!("{mark}{tool}"), move |ui| {
            ui.wb.borrow_mut().gallery.tool = Some(i);
        }));
    }
    panel.children().add(toolbar);
    let tabs = row();
    for (i, tab) in gallery::TABS.iter().enumerate() {
        tabs.children().add(radio(tab, "gallery-tab", g.tab == i, move |ui| {
            ui.wb.borrow_mut().gallery.tab = i;
        }));
    }
    panel.children().add(tabs);
    let tab_name = gallery::TABS.get(g.tab).copied().unwrap_or_default();
    panel.children().add(text(&format!("{tab_name} tab content")));
    for (b, (name, leaves)) in gallery::TREE.iter().enumerate() {
        let open = g.tree_open.get(b).copied().unwrap_or(false);
        panel.children().add(button(&format!("{} {name}", if open { "▾" } else { "▸" }), move |ui| {
            if let Some(slot) = ui.wb.borrow_mut().gallery.tree_open.get_mut(b) {
                *slot = !*slot;
            }
        }));
        if open {
            for leaf in *leaves {
                let t = text(leaf);
                t.set_margin(Thickness::new(28.0, 0.0, 0.0, 0.0));
                panel.children().add(t);
            }
        }
    }
    panel
}

/// Popover, menu, dialog and toast, drawn as panels in the page.
fn gallery_overlays(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let panel = column();
    let g = ui.wb.borrow().gallery.clone();
    let openers = row();
    openers.children().add(button("Popover", |ui| {
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.popover_open = !gallery.popover_open;
    }));
    openers.children().add(button("Menu", |ui| {
        let gallery = &mut ui.wb.borrow_mut().gallery;
        gallery.menu_open = !gallery.menu_open;
    }));
    openers.children().add(button("Open dialog", |ui| ui.wb.borrow_mut().gallery.modal_open = true));
    openers.children().add(button("Show toast", |ui| ui.wb.borrow_mut().gallery.notify("Saved to Inbox")));
    if let Some(entry) = g.menu_choice.and_then(|i| gallery::MENU.get(i)) {
        openers.children().add(text(&format!("Menu: {entry}")));
    }
    panel.children().add(openers);
    if g.popover_open {
        panel.children().add(text("A popover anchored to its button"));
        panel.children().add(button("Close popover", |ui| ui.wb.borrow_mut().gallery.popover_open = false));
    }
    if g.menu_open {
        let menu = column();
        for (i, entry) in gallery::MENU.iter().enumerate() {
            menu.children().add(button(entry, move |ui| {
                let gallery = &mut ui.wb.borrow_mut().gallery;
                gallery.menu_choice = Some(i);
                gallery.menu_open = false;
            }));
        }
        panel.children().add(menu);
    }
    if g.modal_open {
        panel.children().add(heading("Dialog"));
        panel.children().add(text("A modal dialog: Escape or Close dismisses it."));
        panel.children().add(button("Close", |ui| ui.wb.borrow_mut().gallery.modal_open = false));
    }
    if let Some(message) = g.toast {
        let toast = row();
        toast.children().add(text(&message));
        toast.children().add(button("Dismiss", |ui| ui.wb.borrow_mut().gallery.toast = None));
        panel.children().add(toast);
    }
    panel
}

fn controls_page(ui: &Rc<Ui>) -> Ref<StackPanel> {
    let page = column();
    page.children().add(heading("Controls & accessibility"));
    page.children().add(gallery_structure(ui));
    page.children().add(gallery_inputs(ui));
    page.children().add(gallery_overlays(ui));
    page
}

/// Rebuilds the page area from the controller. Pages are small trees (the
/// lists are virtualised), so a rebuild per action stays cheap; the search
/// box and navigation are never rebuilt, so focus and typing are kept.
fn refresh(ui: &Rc<Ui>) {
    *ui.editor_box.borrow_mut() = None;
    let (page, unit) = {
        let wb = ui.wb.borrow();
        (wb.page, f64::from(wb.spacing()))
    };
    UNIT.set(unit);
    let view = match page {
        Page::Notes => notes_page(ui),
        Page::Tasks => tasks_page(ui),
        Page::Data => data_page(ui),
        Page::Settings => settings_page(ui),
        Page::Controls => controls_page(ui),
    };
    ui.content.children().clear();
    ui.content.children().add(view);
    refresh_status(ui);
}

/// The shared keyboard contract's character for a virtual key.
fn contract_key(key: Key) -> Option<char> {
    Some(match key {
        Key::D1 => '1',
        Key::D2 => '2',
        Key::D3 => '3',
        Key::D4 => '4',
        Key::D5 => '5',
        Key::G => 'g',
        Key::O => 'o',
        Key::R => 'r',
        Key::S => 's',
        Key::Return => '\n',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::N => 'n',
        Key::P => 'p',
        Key::T => 't',
        _ => return None,
    })
}

fn on_key(e: &KeyEventArgs) {
    let mods = e.key_modifiers;
    if e.key == Key::Escape && mods.is_empty() {
        let Some(ui) = current_ui() else { return };
        let closed = ui.wb.borrow_mut().dismiss_top();
        if closed {
            e.set_handled(true);
            refresh(&ui);
        }
        return;
    }
    if mods.contains(KeyModifiers::ALT) || !mods.contains(KeyModifiers::CONTROL) {
        return;
    }
    let Some(action) = contract_key(e.key).and_then(|c| action_for(c, true, mods.contains(KeyModifiers::SHIFT))) else {
        return;
    };
    let Some(ui) = current_ui() else { return };
    e.set_handled(true);
    let effect = ui.wb.borrow_mut().apply(action);
    apply_theme(ui.wb.borrow().dark);
    apply_material(&ui);
    refresh(&ui);
    if matches!(effect, Effect::OpenEditor(_)) {
        // The page was rebuilt; focus once the new editor has been laid out.
        let timer = DispatcherTimer::run_once(
            || {
                if let Some(ui) = current_ui() {
                    if let Some(editor) = ui.editor_box.borrow().as_ref() {
                        editor.focus();
                    }
                    *ui.focus_later.borrow_mut() = None;
                }
            },
            std::time::Duration::from_millis(1),
            DispatcherPriority::NORMAL,
        );
        *ui.focus_later.borrow_mut() = Some(timer);
    }
}

fn create_main_window(wb: Workbench) -> Ref<Window> {
    let dark = wb.dark;
    let status = text("");
    status.set_font_size(11.0);
    status.set_text_wrapping(TextWrapping::Wrap);
    let content = column();
    let zoom = LayoutTransformControl::new();
    let shared = Rc::new(Ui {
        wb: RefCell::new(wb),
        status: status.clone(),
        content: content.clone(),
        autosave: RefCell::new(None),
        editor_box: RefCell::new(None),
        focus_later: RefCell::new(None),
        zoom: zoom.clone(),
        window: RefCell::new(None),
        material: Cell::new(None),
        material_check: RefCell::new(None),
    });
    UI.with(|slot| *slot.borrow_mut() = Some(shared.clone()));
    apply_theme(dark);
    apply_scale(&shared);

    let nav = column();
    nav.set_width(180.0);
    let heading = text("PulseBench");
    heading.set_font_size(22.0);
    nav.children().add(heading);
    for page in Page::ALL {
        let item = button(page.label(), move |ui| {
            ui.wb.borrow_mut().show(page);
        });
        let content = row();
        let glyph = text(&Icon::page_glyph(page as usize).to_string());
        glyph.set_font_family(FontFamily::new(ICON_FONT));
        content.children().add(glyph);
        content.children().add(text(page.label()));
        item.set_content(Some(Control::boxed(content)));
        nav.children().add(item);
    }
    nav.children().add(status);
    let help = text(help_line());
    help.set_font_size(10.0);
    help.set_text_wrapping(TextWrapping::Wrap);
    nav.children().add(help);

    let search = TextBox::new();
    search.set_placeholder_text(Some("Search notes"));
    let search_ref = search.downgrade();
    let _ = search.text_changed(move |_, _| {
            let Some(sender) = search_ref.upgrade() else { return };
            let Some(ui) = current_ui() else { return };
            let query = sender.text().unwrap_or_default();
            ui.wb.borrow_mut().search(&query);
            refresh(&ui);
        });

    let main = column();
    main.children().add(search.clone());
    main.children().add(content);

    // A dock panel, not a horizontal stack: the page column gets the width
    // that is left, so long lines wrap and the search box ends at the edge.
    let shell = DockPanel::new();
    shell.set_horizontal_spacing(8.0);
    DockPanel::set_dock(&nav, Dock::Left);
    shell.children().add(nav);
    shell.children().add(main);
    zoom.set_child(shell);

    let window = Window::new();
    window.set_title(Some(TITLE.to_string()));
    window.set_width(1180.0);
    window.set_height(760.0);
    window.set_min_width(720.0);
    window.set_min_height(480.0);
    window.set_padding(Thickness::uniform(8.0));
    window.set_content(Some(Control::boxed(zoom)));
    *shared.window.borrow_mut() = Some(window.clone());
    // Tunnel phase and handled events too: the window sees every Ctrl chord
    // before the focused TextBox can consume it.
    let _ = window.add_handler_with(
        &InputElement::key_down_event(),
        |_, e: &KeyEventArgs| on_key(e),
        RoutingStrategies::TUNNEL,
        true,
    );

    window
        .opened(move || {
            // The search box owns the keyboard at startup.
            search.focus();
            if let Some(ui) = current_ui() {
                ui.wb.borrow_mut().frame_presented("window-opened");
                apply_material(&ui);
            }
        })
        .detach();
    window
        .closed(|| {
            if let Some(ui) = current_ui() {
                ui.wb.borrow_mut().flush();
            }
        })
        .detach();

    refresh(&shared);
    window
}

/// Stage 6 A/B: Skia's GPU resource budget in MiB (FerroUI's default 128).
const SKIA_CACHE_ENV: &str = "PULSEBENCH_SKIA_CACHE_MIB";
/// Stage 8 A/B: `1` lets Skia make effect pipelines after the first frame.
/// Off by default: off was 150 ms faster to the validated search and 9 MiB
/// smaller in private memory, with the same scroll rate (see docs/PulseBench_Final_Report.docx).
const SKIA_PREWARM_ENV: &str = "PULSEBENCH_SKIA_PREWARM";

/// FerroUI's Skia options, with the stage 6 A/B variables applied.
fn skia_options() -> ferroui::skia::SkiaOptions {
    let mut options = ferroui::skia::SkiaOptions::default();
    if let Some(mib) = std::env::var(SKIA_CACHE_ENV).ok().and_then(|v| v.parse::<i64>().ok()) {
        options.max_gpu_resource_size_bytes = Some(mib.saturating_mul(1024 * 1024));
    }
    if !std::env::var(SKIA_PREWARM_ENV).is_ok_and(|v| v == "1") {
        options.prewarm_effect_pipelines = false;
    }
    options
}

fn main() -> std::process::ExitCode {
    match Workbench::open(CANDIDATE) {
        Ok(wb) => {
            pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
            BOOT.with(|slot| *slot.borrow_mut() = Some(wb));
        }
        Err(error) => {
            eprintln!("cannot open the workbench: {error}");
            return std::process::ExitCode::FAILURE;
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exit_code = AppBuilder::configure::<App>()
        .with(Rc::new(skia_options()))
        .use_platform_detect()
        .start_with_classic_desktop_lifetime(&args);
    std::process::ExitCode::from(u8::try_from(exit_code).unwrap_or(1))
}

//! PulseBench Workbench, CUI contender through the cui-rs safe bindings.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.
//!
//! CUI itself is C99; cui-rs compiles it into this binary. The C side's
//! memory safety is CUI's and is not claimed here (see SECURE_C_STATE.md).
//! The hand-written C99 variant of this contender is `src/main.c`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use cui::{
    App, AppDesc, Button, ButtonVariant, Column, Input, Key, ListItem, Mods, Row, Size, Text, ThemeMode,
    Ui,
};
use pulsebench_core::app::FONT_SCALES;
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{help_line, Action};
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use pulsebench_material::{self as material, WindowMaterial};

const CANDIDATE: &str = "cui";
const TITLE: &str = "PulseBench Workbench (CUI)";
/// The OpenGL surface is opaque, so Mica shows only in the title bar.
const CLIENT_ALPHA: bool = false;
const ROW_HEIGHT: f32 = 34.0;
const COLUMN_WIDTHS: [f32; 7] = [60.0, 220.0, 110.0, 90.0, 110.0, 60.0, 80.0];
/// CUI edits a field in place up to the `String`'s capacity, so every
/// editable buffer is given room beyond its current text.
const FIELD_CAPACITY: usize = 256;
const BODY_HEADROOM: usize = 64 * 1024;
/// CUI redraws on input only; while an edit waits for its autosave, ask for
/// one more frame after the quiet period.
const AUTOSAVE_WAKE_SECONDS: f32 = 0.45;

struct State {
    wb: Workbench,
    query: String,
    title: String,
    body: String,
    row_filter: String,
    status: String,
    frames: u32,
    /// Set by the new-note shortcut: the next editor to appear takes focus.
    focus_body: bool,
    /// The gallery's text field buffer, with typing room.
    gallery_text: String,
    /// The (mica, dark) pair last applied to the window (stage 5).
    material: Option<(WindowMaterial, bool)>,
    /// The current gallery toast was already handed to CUI's toast queue.
    toast_shown: bool,
}

/// A text buffer with room to type into, holding `text`.
fn editable(text: &str, headroom: usize) -> String {
    let mut s = String::with_capacity(text.len().saturating_add(headroom));
    s.push_str(text);
    s
}

/// The `cui_size` meaning "fill the parent", for the generated (raw-opts)
/// virtual-list call.
fn fill() -> cui_sys::cui_size {
    cui_sys::cui_size {
        kind: cui_sys::cui_size_kind::CUI_SIZE_GROW,
        value: 1.0,
    }
}

fn clamp_count(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

fn variant_for(selected: bool) -> ButtonVariant {
    if selected {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Ghost
    }
}

/// Visits the visible part `[first, last)` of a `count`-row virtual list.
fn virtual_rows(ui: &mut Ui, id: &str, count: usize, mut row: impl FnMut(&mut Ui, usize)) {
    let count = clamp_count(count);
    let (mut first, mut last) = (0_i32, 0_i32);
    ui.virtual_list_begin(id, count, ROW_HEIGHT, fill(), &mut first, &mut last);
    for i in first.max(0)..last.min(count) {
        let _id = ui.push_id_int(i);
        if let Ok(position) = usize::try_from(i) {
            row(ui, position);
        }
    }
    ui.virtual_list_end();
}

impl State {
    fn load(&mut self, body: Option<String>) {
        if let Some(body) = body {
            self.body = editable(&body, BODY_HEADROOM);
            let title = self
                .wb
                .current
                .as_ref()
                .map(|h| h.title.clone())
                .unwrap_or_default();
            self.title = editable(&title, FIELD_CAPACITY);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let column = Column {
            width: Size::px(180.0),
            height: Size::FILL,
            pad: 12.0,
            gap: 6.0,
            ..Default::default()
        };
        ui.column(&column, |ui| {
            ui.heading("PulseBench", 3);
            for (i, page) in Page::ALL.into_iter().enumerate() {
                let _id = ui.push_id_int(clamp_count(i));
                let options = Button {
                    variant: variant_for(self.wb.page == page),
                    full_width: true,
                    ..Default::default()
                };
                if ui.button_with(page.label(), &options) {
                    self.wb.show(page);
                }
            }
            ui.spacer();
            ui.secondary(&self.status);
            ui.secondary(help_line());
        });
    }

    fn notes_list(&mut self, ui: &mut Ui) {
        let column = Column {
            width: Size::px(300.0),
            height: Size::FILL,
            gap: 6.0,
            ..Default::default()
        };
        let mut open: Option<String> = None;
        let mut create = false;
        ui.column(&column, |ui| {
            create = ui.button("New note");
            let current = self.wb.current.as_ref().map(|h| h.id.clone());
            let heads = &self.wb.heads;
            virtual_rows(ui, "notes", heads.len(), |ui, i| {
                let Some(head) = heads.get(i) else { return };
                let options = ListItem {
                    trailing: Some(head.folder.as_str()),
                    selected: current.as_deref() == Some(head.id.as_str()),
                    ..Default::default()
                };
                if ui.list_item_with(&head.title, &options) {
                    open = Some(head.id.clone());
                }
            });
        });
        // Applied after the list is drawn, so it never changes mid-walk.
        if create {
            let body = self.wb.new_note();
            self.load(body);
        }
        if let Some(id) = open {
            let body = self.wb.open_note(&id);
            self.load(body);
        }
    }

    fn title_bar(&mut self, ui: &mut Ui) {
        ui.row(&Row { gap: 8.0, ..Default::default() }, |ui| {
            let options = Input {
                placeholder: Some("Title"),
                ..Default::default()
            };
            let title = ui.input_with("title", &mut self.title, &options);
            if title.submitted() || ui.button("Rename") {
                self.wb.rename_current(&self.title);
            }
            if ui.button("Archive") {
                self.wb.archive_current();
                self.body.clear();
            }
        });
    }

    fn source_and_preview(&mut self, ui: &mut Ui) {
        let panes = Row {
            width: Size::FILL,
            height: Size::FILL,
            gap: 8.0,
            ..Default::default()
        };
        ui.row(&panes, |ui| {
            let source = Column {
                width: Size::FILL,
                height: Size::FILL,
                ..Default::default()
            };
            ui.column(&source, |ui| {
                let options = Input {
                    placeholder: Some("Start writing"),
                    autofocus: self.focus_body,
                    ..Default::default()
                };
                // One editor id per note: a newly opened note's editor
                // "appears", so autofocus applies to it.
                let id = self.wb.current.as_ref().map_or(String::new(), |h| format!("body-{}", h.id));
                self.focus_body = false;
                if ui.textarea_with(id, &mut self.body, &options).changed() {
                    // Keep typing room once the text nears capacity.
                    if self.body.capacity() - self.body.len() < BODY_HEADROOM / 4 {
                        self.body.reserve(BODY_HEADROOM);
                    }
                    self.wb.edited(self.body.clone());
                }
            });
            if !self.wb.show_preview {
                return;
            }
            let preview = cui::Scroll {
                id: Some("preview"),
                width: Size::FILL,
                height: Size::FILL,
                ..Default::default()
            };
            ui.scroll(&preview, |ui| {
                // CUI's own Markdown view: its rendering may differ from the
                // shared parser the other contenders use.
                let _ = ui.markdown("preview-md", &self.body, &Default::default());
            });
        });
    }

    fn note_editor(&mut self, ui: &mut Ui) {
        let column = Column {
            width: Size::FILL,
            height: Size::FILL,
            gap: 8.0,
            ..Default::default()
        };
        ui.column(&column, |ui| {
            if self.wb.current.is_none() {
                ui.secondary("Select a note");
                return;
            }
            self.title_bar(ui);
            if self.wb.current.is_some() {
                self.source_and_preview(ui);
            }
        });
    }

    fn notes_page(&mut self, ui: &mut Ui) {
        let row = Row {
            width: Size::FILL,
            height: Size::FILL,
            gap: 8.0,
            ..Default::default()
        };
        ui.row(&row, |ui| {
            self.notes_list(ui);
            ui.separator();
            self.note_editor(ui);
        });
    }

    fn task_bar(&mut self, ui: &mut Ui) {
        ui.row(&Row { gap: 6.0, ..Default::default() }, |ui| {
            for (i, filter) in TaskFilter::ALL.into_iter().enumerate() {
                let _id = ui.push_id_int(clamp_count(i));
                let options = Button {
                    variant: variant_for(self.wb.task_filter == filter),
                    ..Default::default()
                };
                if ui.button_with(filter.label(), &options) {
                    self.wb.set_task_filter(filter);
                }
            }
            let primary = Button {
                variant: ButtonVariant::Primary,
                ..Default::default()
            };
            if ui.button_with("Complete visible", &primary) {
                self.wb.complete_visible();
            }
        });
    }

    fn tasks_page(&mut self, ui: &mut Ui) {
        self.task_bar(ui);
        enum Action {
            Toggle(usize),
            Priority(usize),
            Due(usize, i32),
        }
        let mut action: Option<Action> = None;
        let visible = self.wb.visible_tasks();
        let selected = self.wb.selected_task;
        let tasks = &self.wb.tasks;
        virtual_rows(ui, "tasks", visible.len(), |ui, position| {
            let Some(&index) = visible.get(position) else { return };
            let Some(task) = tasks.get(index) else { return };
            ui.row(&Row { gap: 8.0, ..Default::default() }, |ui| {
                let mut done = task.status == Status::Done;
                if ui.checkbox("", &mut done) {
                    action = Some(Action::Toggle(index));
                }
                if ui.button(task.priority.label()) {
                    action = Some(Action::Priority(index));
                }
                if ui.button("-") {
                    action = Some(Action::Due(index, -1));
                }
                let one_line = Text {
                    nowrap: true,
                    ..Default::default()
                };
                ui.text_with(Workbench::due_label(task), &one_line);
                if ui.button("+") {
                    action = Some(Action::Due(index, 1));
                }
                if task.reminder_day.is_some() {
                    ui.text("reminder");
                }
                let title = Text {
                    nowrap: true,
                    width: Size::FILL,
                    ..Default::default()
                };
                if position == selected {
                    ui.text_with(format!("> {}", task.title), &title);
                } else {
                    ui.text_with(&task.title, &title);
                }
            });
        });
        // One action per frame, after the list is drawn.
        match action {
            Some(Action::Toggle(i)) => self.wb.toggle_task(i),
            Some(Action::Priority(i)) => self.wb.cycle_priority(i),
            Some(Action::Due(i, days)) => self.wb.shift_due(i, days),
            None => {}
        }
    }

    fn data_header(&mut self, ui: &mut Ui) {
        let (sort_key, descending) = self.wb.sort();
        let mut sort: Option<SortKey> = None;
        ui.row(&Row { gap: 4.0, ..Default::default() }, |ui| {
            for (i, (key, width)) in SortKey::ALL.into_iter().zip(COLUMN_WIDTHS).enumerate() {
                let _id = ui.push_id_int(clamp_count(i));
                let arrow = match (key == sort_key, descending) {
                    (true, false) => " ▲",
                    (true, true) => " ▼",
                    (false, _) => "",
                };
                let cell = cui::BoxOpts {
                    width: Size::px(width),
                    ..Default::default()
                };
                ui.box_(&cell, |ui| {
                    let ghost = Button {
                        variant: ButtonVariant::Ghost,
                        ..Default::default()
                    };
                    if ui.button_with(format!("{}{arrow}", key.label()), &ghost) {
                        sort = Some(key);
                    }
                });
            }
        });
        if let Some(key) = sort {
            self.wb.sort_rows(key);
        }
    }

    fn data_page(&mut self, ui: &mut Ui) {
        let options = Input {
            placeholder: Some("Filter rows"),
            ..Default::default()
        };
        if ui.input_with("row-filter", &mut self.row_filter, &options).changed() {
            self.wb.filter_rows(&self.row_filter);
        }
        ui.row(&Row { gap: 16.0, ..Default::default() }, |ui| {
            for (name, sum) in self.wb.category_totals() {
                ui.text(format!("{name}: {}", money(sum)));
            }
        });
        self.data_header(ui);
        let wb = &self.wb;
        virtual_rows(ui, "rows", wb.row_order.len(), |ui, position| {
            let Some(r) = wb.row_at(position) else { return };
            let cells = [
                r.id.to_string(),
                r.name.clone(),
                r.category.clone(),
                r.region.clone(),
                money(r.amount_cents),
                r.quantity.to_string(),
                score(r.score_milli),
            ];
            ui.row(&Row { gap: 4.0, ..Default::default() }, |ui| {
                for (cell, width) in cells.into_iter().zip(COLUMN_WIDTHS) {
                    let options = Text {
                        nowrap: true,
                        width: Size::px(width),
                        ..Default::default()
                    };
                    ui.text_with(cell, &options);
                }
            });
        });
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        ui.heading("Appearance", 3);
        let wb = &mut self.wb;
        let mut dark = wb.dark;
        if ui.switch("Dark theme", &mut dark) {
            wb.set_dark(dark);
        }
        let mut compact = wb.compact;
        if ui.switch("Compact density", &mut compact) {
            wb.set_compact(compact);
        }
        let labels = ["90%", "100%", "110%", "125%"];
        let mut scale = FONT_SCALES
            .iter()
            .position(|s| *s == wb.font_scale)
            .map_or(1, clamp_count);
        ui.text("Font scale");
        if ui.radio_group("font-scale", &labels, &mut scale) {
            if let Some(&s) = usize::try_from(scale).ok().and_then(|i| FONT_SCALES.get(i)) {
                wb.set_font_scale(s);
            }
        }
        let mut animations = wb.animations;
        if ui.switch("Animations", &mut animations) {
            wb.set_animations(animations);
        }
        let kinds = WindowMaterial::ALL.map(WindowMaterial::label);
        let chosen = material::chosen_material(wb);
        let mut kind = WindowMaterial::ALL.iter().position(|m| *m == chosen).map_or(0, clamp_count);
        ui.text("Window material (backdrop shows in the title bar)");
        if ui.radio_group("window-material", &kinds, &mut kind) {
            if let Some(&choice) = usize::try_from(kind).ok().and_then(|i| WindowMaterial::ALL.get(i)) {
                material::choose_material(wb, choice);
            }
        }
        let mut to_tray = wb.minimise_to_tray;
        if ui.switch("Minimise to tray", &mut to_tray) {
            wb.set_minimise_to_tray(to_tray);
        }
        let mut split = wb.show_preview;
        if ui.switch("Show preview beside the editor", &mut split) {
            wb.set_show_preview(split);
        }
        ui.heading("Keyboard shortcuts", 3);
        ui.text(help_line());
        apply_appearance(ui, &self.wb);
    }

    fn controls_page(&mut self, ui: &mut Ui) {
        // The page scrolls so every control ("Open dialog" last) can be
        // reached at any window size; the overlays stay outside the scroll.
        let area = cui::Scroll {
            id: Some("controls"),
            width: Size::FILL,
            height: Size::FILL,
            ..Default::default()
        };
        let gallery_text = &mut self.gallery_text;
        let g = &mut self.wb.gallery;
        ui.scroll(&area, |ui| controls_body(ui, g, gallery_text));
        gallery_overlays(ui, g, &mut self.toast_shown);
        g.clamp();
    }
}

/// The scrolled part of the Controls page: every control of the gallery.
fn controls_body(ui: &mut Ui, g: &mut Gallery, gallery_text: &mut String) {
    {
        ui.heading("Controls & accessibility", 3);
        ui.row(&Row { gap: 4.0, ..Default::default() }, |ui| {
            for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
                let _id = ui.push_id_int(clamp_count(i));
                if ui.button_with(*tool, &Button { variant: variant_for(g.tool == Some(i)), ..Default::default() }) {
                    g.tool = Some(i);
                }
            }
        });
        gallery_inputs(ui, g, gallery_text);
        let mut tab = clamp_count(g.tab);
        if ui.tabs("tabs", &gallery::TABS, &mut tab) {
            g.tab = usize::try_from(tab).unwrap_or(0);
        }
        ui.text(format!("{} tab content", gallery::TABS[g.tab]));
        for (branch, (name, leaves)) in gallery::TREE.iter().enumerate() {
            let _id = ui.push_id_int(clamp_count(branch));
            let arrow = if g.tree_open[branch] { "▾" } else { "▸" };
            let ghost = Button { variant: ButtonVariant::Ghost, ..Default::default() };
            if ui.button_with(format!("{arrow} {name}"), &ghost) {
                g.tree_open[branch] = !g.tree_open[branch];
            }
            if g.tree_open[branch] {
                for leaf in *leaves {
                    ui.secondary(format!("      {leaf}"));
                }
            }
        }
    }
}

impl State {

    fn content(&mut self, ui: &mut Ui) {
        let options = Input {
            placeholder: Some("Search notes"),
            autofocus: true,
            ..Default::default()
        };
        if ui.search_with("q", &mut self.query, &options).changed() {
            self.wb.search(&self.query);
        }
        match self.wb.page {
            Page::Notes => self.notes_page(ui),
            Page::Tasks => self.tasks_page(ui),
            Page::Data => self.data_page(ui),
            Page::Settings => self.settings_page(ui),
            Page::Controls => self.controls_page(ui),
        }
    }

    /// The shared keyboard contract, checked before anything is drawn.
    fn shortcuts(&mut self, ui: &mut Ui) {
        for action in Action::ALL {
            let (key, _, shift) = action.chord();
            let Some(key) = cui_key(key) else {
                continue;
            };
            let mods = if shift {
                Mods(Mods::CTRL.0 | Mods::SHIFT.0)
            } else {
                Mods::CTRL
            };
            if !ui.shortcut(mods, key) {
                continue;
            }
            let was_dark = self.wb.dark;
            if let Effect::OpenEditor(body) = self.wb.apply(action) {
                self.load(Some(body));
                self.focus_body = true;
            }
            if self.wb.dark != was_dark {
                apply_appearance(ui, &self.wb);
            }
        }
    }

    /// Stage 5: applies the Mica and theme settings through DWM whenever they
    /// differ from what was last applied. CUI draws an opaque OpenGL surface,
    /// so Mica can show only in the title bar.
    fn sync_material(&mut self) {
        let want = (material::chosen_material(&self.wb), self.wb.dark);
        if self.material == Some(want) || material::own_window(TITLE).is_none() {
            return;
        }
        let detail = material::apply_material(TITLE, want.0, want.1, CLIENT_ALPHA);
        self.wb.material_applied(detail);
        self.material = Some(want);
    }

    fn frame(&mut self, ui: &mut Ui) {
        self.frames = self.frames.saturating_add(1);
        if self.frames == 1 {
            apply_appearance(ui, &self.wb);
        }
        if self.frames == 2 {
            // The first frame has been drawn and presented when the second
            // begins.
            self.wb.frame_presented("second-frame");
        }
        if self.frames >= 2 {
            self.sync_material();
        }
        self.shortcuts(ui);
        self.wb.tick();
        if self.wb.has_unsaved() {
            ui.request_wakeup(AUTOSAVE_WAKE_SECONDS);
        }
        self.status.clone_from(&self.wb.status);

        let shell = Row {
            width: Size::FILL,
            height: Size::FILL,
            ..Default::default()
        };
        // Read before drawing: no modifier keys exist in CUI's key enum.
        let escape = ui.key_pressed(cui::Key::Escape);
        ui.row(&shell, |ui| {
            self.sidebar(ui);
            ui.separator();
            let main = Column {
                width: Size::FILL,
                height: Size::FILL,
                pad: 8.0,
                gap: 8.0,
                ..Default::default()
            };
            ui.column(&main, |ui| self.content(ui));
        });
        // CUI's dialog sees Escape but stayed open (hub esc probe: GAP), so the
        // shared rule closes the top layer; the dialog follows next frame.
        if escape {
            self.wb.dismiss_top();
            ui.request_wakeup(0.0);
        }
    }
}

/// Font scale and reduced motion from the saved settings.
fn apply_appearance(ui: &mut Ui, wb: &Workbench) {
    ui.set_theme(theme(wb.dark));
    ui.set_font_scale(f32::from(wb.font_scale) / 100.0);
    ui.set_reduced_motion(!wb.animations);
}

/// The labelled input controls of the gallery.
fn gallery_inputs(ui: &mut Ui, g: &mut Gallery, text: &mut String) {
    if ui.button(format!("Pressed {} times", g.clicks)) {
        g.clicks += 1;
    }
    if ui.button("⭐ Favourite") {
        g.clicks += 1;
    }
    let label = if g.switch_on { "Switch: on" } else { "Switch: off" };
    ui.switch(label, &mut g.switch_on);
    ui.checkbox("Remember me", &mut g.checked);
    let mut radio = clamp_count(g.radio);
    if ui.radio_group("radio", &gallery::RADIOS, &mut radio) {
        g.radio = usize::try_from(radio).unwrap_or(0);
    }
    let mut slider = g.slider as f32;
    if ui.slider("Slider", &mut slider, 0.0, gallery::SLIDER_MAX as f32) {
        g.slider = slider.round() as i32;
    }
    let mut choice = clamp_count(g.choice);
    if ui.select("choice", &gallery::CHOICES, &mut choice) {
        g.choice = usize::try_from(choice).unwrap_or(0);
    }
    // The text field keeps its own buffer with typing room (see FIELD_CAPACITY).
    if text.as_str() != g.text {
        *text = editable(&g.text, FIELD_CAPACITY);
    }
    let options = Input {
        placeholder: Some("Type here"),
        ..Default::default()
    };
    if ui.input_with("gallery-text", text, &options).changed() {
        g.text.clone_from(text);
    }
    let (low, high) = gallery::NUMBER_RANGE;
    let mut number = f64::from(g.number);
    if ui.number("number", &mut number, f64::from(low), f64::from(high)) {
        g.number = number.round() as i32;
    }
    ui.row(&Row { gap: 8.0, ..Default::default() }, |ui| {
        if ui.button("◀ day") {
            g.date_day -= 1;
        }
        ui.text(g.date_label());
        if ui.button("day ▶") {
            g.date_day += 1;
        }
    });
    ui.progress_ring("Progress", g.progress as f32 / 100.0, 36.0);
}

/// Popover, context menu, dialog and toast.
fn gallery_overlays(ui: &mut Ui, g: &mut Gallery, toast_shown: &mut bool) {
    ui.row(&Row { gap: 8.0, ..Default::default() }, |ui| {
        if ui.button("Popover") {
            g.popover_open = !g.popover_open;
        }
        let _ = ui.button("Right-click me");
        ui.context_menu("gallery-menu", |ui| {
            for (i, entry) in gallery::MENU.iter().enumerate() {
                if ui.menu_item(*entry) {
                    g.menu_choice = Some(i);
                }
            }
        });
        if ui.button("Open dialog") {
            g.modal_open = true;
        }
        if ui.button("Show toast") {
            g.notify("Saved to Inbox");
        }
        if let Some(i) = g.menu_choice {
            ui.text(format!("Menu: {}", gallery::MENU[i]));
        }
    });
    if g.popover_open {
        ui.column(&Column { pad: 8.0, gap: 4.0, ..Default::default() }, |ui| {
            ui.text("A popover anchored to its button");
            if ui.button("Close popover") {
                g.popover_open = false;
            }
        });
    }
    if g.menu_open {
        ui.column(&Column { pad: 8.0, gap: 2.0, ..Default::default() }, |ui| {
            for (i, entry) in gallery::MENU.iter().enumerate() {
                let _id = ui.push_id_int(clamp_count(i));
                if ui.button(*entry) {
                    g.menu_choice = Some(i);
                    g.menu_open = false;
                }
            }
        });
    }
    let mut open = g.modal_open;
    ui.dialog("Dialog", &mut open, |ui| {
        ui.text("A modal dialog: Close or Escape dismisses it.");
        if ui.button("Close") {
            g.modal_open = false;
        }
    });
    if !open {
        g.modal_open = false;
    }
    match (&g.toast, *toast_shown) {
        (Some(message), false) => {
            let _ = ui.toast(message);
            *toast_shown = true;
        }
        (None, true) => *toast_shown = false,
        _ => {}
    }
    if let Some(message) = g.toast.clone() {
        ui.row(&Row { gap: 8.0, ..Default::default() }, |ui| {
            ui.secondary(message);
            if ui.button("Dismiss toast") {
                g.toast = None;
            }
        });
    }
}

/// The CUI key for a contract key character.
fn cui_key(key: char) -> Option<Key> {
    Some(match key {
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        'g' => Key::G,
        'o' => Key::O,
        'r' => Key::R,
        's' => Key::S,
        '\n' => Key::Enter,
        'd' => Key::D,
        'e' => Key::E,
        'f' => Key::F,
        'j' => Key::J,
        'k' => Key::K,
        'l' => Key::L,
        'n' => Key::N,
        'p' => Key::P,
        't' => Key::T,
        _ => return None,
    })
}

fn theme(dark: bool) -> ThemeMode {
    if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

fn main() -> std::process::ExitCode {
    let wb = match Workbench::open(CANDIDATE) {
        Ok(wb) => wb,
        Err(error) => {
            eprintln!("cannot open the workbench: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let mut state = State {
        wb,
        query: String::with_capacity(FIELD_CAPACITY),
        title: String::with_capacity(FIELD_CAPACITY),
        body: String::with_capacity(BODY_HEADROOM),
        row_filter: String::with_capacity(FIELD_CAPACITY),
        status: String::new(),
        frames: 0,
        focus_body: false,
        gallery_text: String::with_capacity(FIELD_CAPACITY),
        toast_shown: false,
        material: None,
    };
    let desc = AppDesc {
        title: Some(TITLE),
        width: 1180,
        height: 760,
        min_width: 720,
        min_height: 480,
        ..Default::default()
    };
    let code = App::run(&desc, |ui| state.frame(ui));
    // The window is gone: write any edit still waiting for its autosave.
    state.wb.flush();
    std::process::ExitCode::from(u8::try_from(code).unwrap_or(1))
}

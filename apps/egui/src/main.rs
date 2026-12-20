//! PulseBench Workbench, egui contender.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use pulsebench_core::app::{AUTOSAVE_DELAY, FONT_SCALES};
use pulsebench_core::gallery;
use pulsebench_core::markdown::{self, Block, Inline, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{help_line, Action};
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use pulsebench_material as material;
use std::cell::RefCell;
use std::rc::Rc;

const CANDIDATE: &str = "egui";
const TITLE: &str = "PulseBench Workbench (egui)";
const EDITOR_ID: &str = "note-source";
const COLUMN_WIDTHS: [f32; 7] = [60.0, 220.0, 110.0, 90.0, 110.0, 60.0, 80.0];
/// Opacity of the panels' theme surface over a backdrop: a layer, as WinUI draws content over Mica, so the
/// material tints through while text keeps the theme's contrast whatever tint DWM draws.
const MICA_TINT: f32 = 0.6;
/// The wgpu build presents through a DX12 DirectComposition swapchain, which composites alpha, so the
/// backdrop shows through translucent panels. The glow surface does not (the stage 5 screenshot showed
/// translucent panels blended over black), so there the backdrop reaches the title bar only.
const CLIENT_ALPHA: bool = cfg!(feature = "wgpu");
/// Toolkit setting holding the backdrop kind chosen while the backdrop setting is on.
const BACKDROP_KEY: &str = "egui.backdrop";
/// The backdrop kinds offered in Settings: label, stored value, `DWM_SYSTEMBACKDROP_TYPE`.
const BACKDROPS: [(&str, &str, i32); 3] = [
    ("Mica", "mica", material::BACKDROP_MICA),
    ("Mica Alt", "micaalt", material::BACKDROP_MICA_ALT),
    ("Acrylic", "acrylic", material::BACKDROP_ACRYLIC),
];

struct Shell {
    wb: Workbench,
    query: String,
    editor: String,
    title: String,
    row_filter: String,
    preview: Vec<Block>,
    passes: u32,
    /// The (backdrop on, dark, kind) last applied to the window, once it was located.
    material: Option<(bool, bool, usize)>,
    /// Index into `BACKDROPS` of the chosen kind.
    backdrop: usize,
    /// The window theme last sent to the viewport (dark or not).
    window_dark: std::cell::Cell<Option<bool>>,
}

fn spans(ui: &mut egui::Ui, items: &[Inline]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for item in items {
            match item {
                Inline::Text(text) => {
                    ui.label(text.as_str());
                }
                Inline::Bold(text) => {
                    ui.label(egui::RichText::new(text.as_str()).strong());
                }
                Inline::Italic(text) => {
                    ui.label(egui::RichText::new(text.as_str()).italics());
                }
                Inline::Code(text) => {
                    ui.label(egui::RichText::new(text.as_str()).code());
                }
                Inline::Link { label, url } => {
                    // Shown, never opened: note content is untrusted.
                    ui.link(label.as_str()).on_hover_text(url.as_str());
                }
            }
        }
    });
}

fn preview(ui: &mut egui::Ui, blocks: &[Block]) {
    for (index, block) in blocks.iter().enumerate() {
        match block {
            Block::Heading { level, spans: items } => {
                let size = 26.0 - f32::from(*level) * 2.0;
                ui.label(
                    egui::RichText::new(markdown::plain(items))
                        .size(size)
                        .strong(),
                );
            }
            Block::Paragraph(items) => spans(ui, items),
            Block::ListItem {
                depth,
                marker,
                spans: items,
            } => {
                ui.horizontal(|ui| {
                    ui.add_space(f32::from(*depth) * 16.0);
                    ui.label(match marker {
                        Marker::Bullet => "•".to_string(),
                        Marker::Number(n) => format!("{n}."),
                        Marker::Check(true) => "☑".to_string(),
                        Marker::Check(false) => "☐".to_string(),
                    });
                    spans(ui, items);
                });
            }
            Block::Code { text, .. } => {
                ui.label(egui::RichText::new(text.as_str()).monospace());
            }
            Block::Table { header, rows } => {
                egui::Grid::new(("preview-table", index))
                    .striped(true)
                    .show(ui, |ui| {
                        for cell in header {
                            ui.label(egui::RichText::new(cell.as_str()).strong());
                        }
                        ui.end_row();
                        for row in rows {
                            for cell in row {
                                ui.label(cell.as_str());
                            }
                            ui.end_row();
                        }
                    });
            }
            Block::Rule => {
                ui.separator();
            }
        }
        ui.add_space(4.0);
    }
}

impl Shell {
    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(if self.wb.dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        // The window's own theme decides DWM's dark or light material tint; without this it follows the
        // system setting and a dark app could sit over light Mica.
        // Sent only on change: Settings re-applies the appearance every frame.
        if self.window_dark.get() != Some(self.wb.dark) {
            self.window_dark.set(Some(self.wb.dark));
            let window = if self.wb.dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(window));
        }
    }

    fn load(&mut self, body: String) {
        self.preview = markdown::parse(&body);
        self.editor = body;
        self.title = self
            .wb
            .current
            .as_ref()
            .map(|head| head.title.clone())
            .unwrap_or_default();
    }

    fn notes(&mut self, ui: &mut egui::Ui) {
        let mut open: Option<String> = None;
        let mut create = false;
        egui::Panel::left("notes-list").show(ui, |ui| {
            create = ui.button("New note").clicked();
            ui.separator();
            let row_height = ui.spacing().interact_size.y;
            let current = self.wb.current.as_ref().map(|head| head.id.as_str());
            let heads = &self.wb.heads;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                ui,
                row_height,
                heads.len(),
                |ui, rows| {
                    for head in &heads[rows] {
                        let selected = current == Some(head.id.as_str());
                        let label = format!("{}  ·  {}", head.title, head.folder);
                        if ui.selectable_label(selected, label).clicked() {
                            open = Some(head.id.clone());
                        }
                    }
                },
            );
        });
        if create {
            if let Some(body) = self.wb.new_note() {
                self.load(body);
            }
        }
        if let Some(id) = open {
            if let Some(body) = self.wb.open_note(&id) {
                self.load(body);
            }
        }

        egui::CentralPanel::default().show(ui, |ui| self.note_editor(ui));
    }

    fn note_editor(&mut self, ui: &mut egui::Ui) {
        {
            if self.wb.current.is_none() {
                ui.label("Select a note");
                return;
            }
            let mut archive = false;
            ui.horizontal(|ui| {
                let title = ui.add(
                    egui::TextEdit::singleline(&mut self.title)
                        .hint_text("Title")
                        .desired_width(320.0),
                );
                if title.lost_focus() {
                    self.wb.rename_current(&self.title);
                }
                archive = ui.button("Archive").clicked();
            });
            if archive {
                self.wb.archive_current();
                self.editor.clear();
                self.preview.clear();
                return;
            }
            ui.separator();
            if !self.wb.show_preview {
                let source = ui.add(
                    egui::TextEdit::multiline(&mut self.editor)
                        .id(egui::Id::unique(EDITOR_ID))
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30),
                );
                if source.changed() {
                    self.preview = markdown::parse(&self.editor);
                    self.wb.edited(self.editor.clone());
                }
                return;
            }
            ui.columns(2, |columns| {
                egui::ScrollArea::vertical()
                    .id_salt("source")
                    .auto_shrink(false)
                    .show(&mut columns[0], |ui| {
                        let source = ui.add(
                            egui::TextEdit::multiline(&mut self.editor)
                                .id(egui::Id::unique(EDITOR_ID))
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(30),
                        );
                        if source.changed() {
                            self.preview = markdown::parse(&self.editor);
                            self.wb.edited(self.editor.clone());
                        }
                    });
                egui::ScrollArea::vertical()
                    .id_salt("preview")
                    .auto_shrink(false)
                    .show(&mut columns[1], |ui| preview(ui, &self.preview));
            });
        }
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for filter in TaskFilter::ALL {
                if ui
                    .selectable_label(self.wb.task_filter == filter, filter.label())
                    .clicked()
                {
                    self.wb.set_task_filter(filter);
                }
            }
            ui.separator();
            if ui.button("Complete visible").clicked() {
                self.wb.complete_visible();
            }
        });
        ui.separator();

        enum Action {
            Toggle(usize),
            Priority(usize),
            Due(usize, i32),
        }
        let mut action: Option<Action> = None;
        let visible = self.wb.visible_tasks();
        let row_height = ui.spacing().interact_size.y;
        let tasks = &self.wb.tasks;
        let selected = self.wb.selected_index();
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_height,
            visible.len(),
            |ui, rows| {
                for &index in &visible[rows] {
                    let task = &tasks[index];
                    ui.horizontal(|ui| {
                        let mut done = task.status == Status::Done;
                        if ui.checkbox(&mut done, "").changed() {
                            action = Some(Action::Toggle(index));
                        }
                        if ui.small_button(task.priority.label()).clicked() {
                            action = Some(Action::Priority(index));
                        }
                        if ui.small_button("−").clicked() {
                            action = Some(Action::Due(index, -1));
                        }
                        ui.label(Workbench::due_label(task));
                        if ui.small_button("+").clicked() {
                            action = Some(Action::Due(index, 1));
                        }
                        if task.reminder_day.is_some() {
                            ui.label("⏰");
                        }
                        if selected == Some(index) {
                            ui.label(egui::RichText::new(format!("▶ {}", task.title)).strong());
                        } else {
                            ui.label(task.title.as_str());
                        }
                    });
                }
            },
        );
        match action {
            Some(Action::Toggle(index)) => self.wb.toggle_task(index),
            Some(Action::Priority(index)) => self.wb.cycle_priority(index),
            Some(Action::Due(index, days)) => self.wb.shift_due(index, days),
            None => {}
        }
    }

    fn data(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let filter = ui.add(
                egui::TextEdit::singleline(&mut self.row_filter)
                    .hint_text("Filter rows")
                    .desired_width(260.0),
            );
            if filter.changed() {
                self.wb.filter_rows(&self.row_filter);
            }
        });

        let totals = self.wb.category_totals();
        let largest = totals.iter().map(|(_, sum)| *sum).max().unwrap_or(0).max(1);
        ui.horizontal_wrapped(|ui| {
            for (name, sum) in &totals {
                let fraction = (*sum as f64 / largest as f64) as f32;
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(150.0)
                        .text(format!("{name} {}", money(*sum))),
                );
            }
        });
        ui.separator();

        let mut sort: Option<SortKey> = None;
        let (sort_key, descending) = self.wb.sort();
        ui.horizontal(|ui| {
            for (key, width) in SortKey::ALL.into_iter().zip(COLUMN_WIDTHS) {
                let arrow = match (key == sort_key, descending) {
                    (true, false) => " ▲",
                    (true, true) => " ▼",
                    (false, _) => "",
                };
                let header = egui::Button::new(format!("{}{arrow}", key.label()));
                if ui.add_sized([width, 22.0], header).clicked() {
                    sort = Some(key);
                }
            }
        });
        if let Some(key) = sort {
            self.wb.sort_rows(key);
        }

        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let wb = &self.wb;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_height,
            wb.row_order.len(),
            |ui, rows| {
                for position in rows {
                    let Some(row) = wb.row_at(position) else {
                        continue;
                    };
                    let cells = [
                        row.id.to_string(),
                        row.name.clone(),
                        row.category.clone(),
                        row.region.clone(),
                        money(row.amount_cents),
                        row.quantity.to_string(),
                        score(row.score_milli),
                    ];
                    ui.horizontal(|ui| {
                        for (cell, width) in cells.into_iter().zip(COLUMN_WIDTHS) {
                            ui.add_sized(
                                [width, row_height],
                                egui::Label::new(cell).truncate(),
                            );
                        }
                    });
                }
            },
        );
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Appearance");
        let mut dark = self.wb.dark;
        if ui.checkbox(&mut dark, "Dark theme").changed() {
            self.wb.set_dark(dark);
        }
        let mut compact = self.wb.compact;
        if ui.checkbox(&mut compact, "Compact density").changed() {
            self.wb.set_compact(compact);
        }
        ui.horizontal(|ui| {
            ui.label("Font scale");
            for scale in FONT_SCALES {
                if ui
                    .selectable_label(self.wb.font_scale == scale, format!("{scale}%"))
                    .clicked()
                {
                    self.wb.set_font_scale(scale);
                }
            }
        });
        let mut animations = self.wb.animations;
        if ui.checkbox(&mut animations, "Animations").changed() {
            self.wb.set_animations(animations);
        }
        let mut mica = self.wb.mica;
        if ui
            .checkbox(&mut mica, "Window backdrop")
            .on_hover_text("A Windows 11 system material behind the window")
            .changed()
        {
            self.wb.set_mica(mica);
        }
        ui.add_enabled_ui(self.wb.mica, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                for (index, (label, value, _)) in BACKDROPS.into_iter().enumerate() {
                    if ui.radio(self.backdrop == index, label).clicked() && self.backdrop != index {
                        self.backdrop = index;
                        self.wb.set_toolkit_setting(BACKDROP_KEY, value);
                    }
                }
            });
        });
        let mut to_tray = self.wb.minimise_to_tray;
        if ui
            .checkbox(&mut to_tray, "Minimise to tray")
            .on_hover_text("Minimising hides the window; the tray icon brings it back")
            .changed()
        {
            self.wb.set_minimise_to_tray(to_tray);
        }
        let mut split = self.wb.show_preview;
        if ui.checkbox(&mut split, "Show preview beside the editor").changed() {
            self.wb.set_show_preview(split);
        }
        ui.separator();
        ui.heading("Keyboard shortcuts");
        ui.label(help_line());
        self.apply_appearance(ui.ctx());
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let g = &mut self.wb.gallery;
        ui.heading("Controls & accessibility");
        ui.horizontal(|ui| {
            for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
                if ui
                    .selectable_label(g.tool == Some(i), *tool)
                    .on_hover_text(format!("Toolbar: {tool}"))
                    .clicked()
                {
                    g.tool = Some(i);
                }
            }
        });
        ui.separator();
        egui::Grid::new("gallery")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| gallery_grid(ui, g));
        ui.separator();
        ui.horizontal(|ui| {
            for (i, tab) in gallery::TABS.iter().enumerate() {
                ui.selectable_value(&mut g.tab, i, *tab);
            }
        });
        ui.label(format!("{} tab content", gallery::TABS[g.tab]));
        ui.separator();
        for (branch, (name, leaves)) in gallery::TREE.iter().enumerate() {
            let header = egui::CollapsingHeader::new(*name)
                .id_salt(("outline", branch))
                .open(Some(g.tree_open[branch]))
                .show(ui, |ui| {
                    for leaf in *leaves {
                        ui.label(*leaf);
                    }
                });
            if header.header_response.clicked() {
                g.tree_open[branch] = !g.tree_open[branch];
            }
        }
        ui.separator();
        ui.horizontal(|ui| overlays(ui, g));
        if g.modal_open {
            let modal = egui::Modal::new(egui::Id::unique("modal")).show(ui.ctx(), |ui| {
                ui.heading("Dialog");
                ui.label("A modal dialog: Escape or Close dismisses it.");
                ui.button("Close").clicked()
            });
            if modal.inner || modal.should_close() {
                g.modal_open = false;
            }
        }
        if let Some(message) = g.toast.clone() {
            egui::Area::new(egui::Id::unique("toast"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(message);
                            if ui.small_button("✕").on_hover_text("Dismiss").clicked() {
                                g.toast = None;
                            }
                        });
                    });
                });
        }
        g.clamp();
    }

    /// Theme, font scale, density and animations from the saved settings.
    fn apply_appearance(&self, ctx: &egui::Context) {
        self.apply_theme(ctx);
        // Start from each theme's own colours, then let Mica through.
        let alpha = if self.wb.mica && CLIENT_ALPHA { MICA_TINT } else { 1.0 };
        for (theme, base) in [(egui::Theme::Dark, egui::Visuals::dark()), (egui::Theme::Light, egui::Visuals::light())] {
            ctx.style_mut_of(theme, |style| {
                style.visuals = fluent_visuals(base.clone(), theme == egui::Theme::Dark, alpha);
            });
        }
        ctx.set_zoom_factor(f32::from(self.wb.font_scale) / 100.0);
        let (spacing, animation) = (self.wb.spacing(), self.wb.animations);
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(spacing, spacing / 2.0 + 2.0);
            style.animation_time = if animation { 1.0 / 12.0 } else { 0.0 };
        });
    }

    /// Stage 5: applies the Mica and theme settings to the window whenever
    /// they differ from what was last applied; waits until the window is shown.
    fn sync_material(&mut self) {
        let want = (self.wb.mica, self.wb.dark, self.backdrop);
        if self.material == Some(want) || material::own_window(TITLE).is_none() {
            return;
        }
        let kind = if want.0 { BACKDROPS[want.2].2 } else { material::BACKDROP_NONE };
        let detail = material::apply_backdrop(TITLE, kind, want.1, CLIENT_ALPHA);
        self.wb.material_applied(detail);
        self.material = Some(want);
    }

    /// The shared keyboard contract. Chords are consumed before any widget
    /// sees them, so a focused text box never swallows one.
    /// `consume_key` matches logically and ignores an extra Shift, so the
    /// Shift chords are consumed first; otherwise Ctrl+D would swallow
    /// Ctrl+Shift+D.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let shifted = Action::ALL.into_iter().filter(|a| a.chord().2);
        let plain = Action::ALL.into_iter().filter(|a| !a.chord().2);
        for action in shifted.chain(plain) {
            let (key, _, shift) = action.chord();
            let Some(key) = egui_key(key) else {
                continue;
            };
            let modifiers = if shift {
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::CTRL
            };
            let pressed = ctx.input_mut(|input| input.consume_key(modifiers, key));
            if !pressed {
                continue;
            }
            if let Effect::OpenEditor(body) = self.wb.apply(action) {
                self.load(body);
                // Focus before the editor is laid out, so the next typed
                // character already lands in it.
                ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique(EDITOR_ID)));
            }
            self.apply_appearance(ctx);
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        self.passes = self.passes.saturating_add(1);
        if self.passes == 1 {
            self.apply_appearance(ui.ctx());
        }
        if self.passes == 2 {
            // egui gives no after-present hook here: the first pass has been
            // handed to the renderer when the second begins.
            self.wb.frame_presented("second-pass");
        }
        if self.passes >= 2 {
            self.sync_material();
        }
        self.shortcuts(ui.ctx());
        self.wb.tick();
        if self.wb.has_unsaved() {
            ui.ctx().request_repaint_after(AUTOSAVE_DELAY);
        }

        egui::Panel::left("navigation").show(ui, |ui| {
            ui.heading("PulseBench");
            for page in Page::ALL {
                let label = egui::RichText::new(format!("{}   {}", page_icon(page).glyph(), page.label()));
                if ui
                    .selectable_label(self.wb.page == page, label)
                    .clicked()
                {
                    self.wb.show(page);
                }
            }
            ui.separator();
            ui.label(self.wb.status.as_str());
            ui.separator();
            ui.small(help_line());
        });

        egui::Panel::top("search").show(ui, |ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search notes")
                    .desired_width(f32::INFINITY),
            );
            if self.passes == 1 {
                // The search box owns the keyboard at startup.
                search.request_focus();
            }
            if search.changed() {
                self.wb.search(&self.query);
            }
        });

        // egui's Modal closes itself on Escape; read the key before drawing.
        let escape = ui
            .ctx()
            .input(|input| input.key_pressed(egui::Key::Escape) && input.modifiers.is_none());
        let modal_before = self.wb.gallery.modal_open;
        egui::CentralPanel::default().show(ui, |ui| match self.wb.page {
            Page::Notes => self.notes(ui),
            Page::Tasks => self.tasks(ui),
            Page::Data => self.data(ui),
            Page::Settings => self.settings(ui),
            Page::Controls => self.controls(ui),
        });
        if escape {
            if modal_before {
                self.wb.escape_seen();
            } else {
                self.wb.dismiss_top();
            }
        }
    }
}

/// The labelled input controls of the gallery, two columns per row.
fn gallery_grid(ui: &mut egui::Ui, g: &mut gallery::Gallery) {
    ui.label("Button");
    if ui.button(format!("Pressed {} times", g.clicks)).clicked() {
        g.clicks += 1;
    }
    ui.end_row();
    ui.label("Icon button");
    if ui.button("⭐").on_hover_text("Favourite (icon button)").clicked() {
        g.clicks += 1;
    }
    ui.end_row();
    ui.label("Switch");
    let label = if g.switch_on { "On" } else { "Off" };
    ui.toggle_value(&mut g.switch_on, label);
    ui.end_row();
    ui.label("Checkbox");
    ui.checkbox(&mut g.checked, "Remember me");
    ui.end_row();
    ui.label("Radio");
    ui.horizontal(|ui| {
        for (i, label) in gallery::RADIOS.iter().enumerate() {
            ui.radio_value(&mut g.radio, i, *label);
        }
    });
    ui.end_row();
    ui.label("Slider");
    ui.add(egui::Slider::new(&mut g.slider, 0..=gallery::SLIDER_MAX));
    ui.end_row();
    ui.label("Dropdown");
    egui::ComboBox::from_id_salt("choice")
        .selected_text(gallery::CHOICES[g.choice])
        .show_ui(ui, |ui| {
            for (i, label) in gallery::CHOICES.iter().enumerate() {
                ui.selectable_value(&mut g.choice, i, *label);
            }
        });
    ui.end_row();
    ui.label("Text");
    ui.add(egui::TextEdit::singleline(&mut g.text).hint_text("Type here"));
    ui.end_row();
    ui.label("Number");
    let (low, high) = gallery::NUMBER_RANGE;
    ui.add(egui::DragValue::new(&mut g.number).range(low..=high));
    ui.end_row();
    ui.label("Date");
    ui.horizontal(|ui| {
        if ui.small_button("◀").on_hover_text("Previous day").clicked() {
            g.date_day -= 1;
        }
        ui.label(g.date_label());
        if ui.small_button("▶").on_hover_text("Next day").clicked() {
            g.date_day += 1;
        }
    });
    ui.end_row();
    ui.label("Progress");
    ui.add(egui::ProgressBar::new(g.progress as f32 / 100.0).show_percentage());
    ui.end_row();
}

/// Popover, context menu, dialog and toast triggers; the popover and menu
/// are drawn as foreground areas anchored to their buttons.
fn overlays(ui: &mut egui::Ui, g: &mut gallery::Gallery) {
    let popover = ui.button("Popover");
    if popover.clicked() {
        g.popover_open = !g.popover_open;
    }
    if g.popover_open {
        egui::Area::new(egui::Id::unique("popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(popover.rect.left_bottom())
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label("A popover anchored to its button");
                    if ui.button("Close").clicked() {
                        g.popover_open = false;
                    }
                });
            });
    }
    let target = ui.button("Right-click me");
    if target.secondary_clicked() {
        g.menu_open = true;
    }
    if g.menu_open {
        egui::Area::new(egui::Id::unique("context-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(target.rect.left_bottom())
            .show(ui.ctx(), |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    for (i, entry) in gallery::MENU.iter().enumerate() {
                        if ui.button(*entry).clicked() {
                            g.menu_choice = Some(i);
                            g.menu_open = false;
                        }
                    }
                });
            });
    }
    if let Some(i) = g.menu_choice {
        ui.label(format!("Menu: {}", gallery::MENU[i]));
    }
    if ui.button("Open dialog").clicked() {
        g.modal_open = true;
    }
    if ui.button("Show toast").clicked() {
        g.notify("Saved to Inbox");
    }
}

/// The egui key for a contract key character.
fn egui_key(key: char) -> Option<egui::Key> {
    use egui::Key as K;
    Some(match key {
        '1' => K::Num1,
        '2' => K::Num2,
        '3' => K::Num3,
        '4' => K::Num4,
        '5' => K::Num5,
        'g' => K::G,
        'o' => K::O,
        'r' => K::R,
        's' => K::S,
        '\n' => K::Enter,
        'd' => K::D,
        'e' => K::E,
        'f' => K::F,
        'j' => K::J,
        'k' => K::K,
        'l' => K::L,
        'n' => K::N,
        'p' => K::P,
        't' => K::T,
        _ => return None,
    })
}

/// Fluent tokens over egui's own visuals: the Windows 11 accent for selection and links, 4 px control
/// and 8 px window corners, the neutral surface ramp, and panels at `alpha` so a backdrop shows through.
fn fluent_visuals(mut v: egui::Visuals, dark: bool, alpha: f32) -> egui::Visuals {
    use egui::{Color32, CornerRadius, Stroke};
    let accent = if dark { Color32::from_rgb(0x60, 0xcd, 0xff) } else { Color32::from_rgb(0x00, 0x5f, 0xb8) };
    let (surface, card, text) = if dark {
        (Color32::from_rgb(0x20, 0x20, 0x20), Color32::from_rgb(0x2d, 0x2d, 0x2d), Color32::WHITE)
    } else {
        (Color32::from_rgb(0xf3, 0xf3, 0xf3), Color32::WHITE, Color32::from_rgb(0x1b, 0x1b, 0x1b))
    };
    v.panel_fill = surface.gamma_multiply(alpha);
    v.window_fill = card;
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.hyperlink_color = accent;
    v.override_text_color = Some(text);
    v.selection.bg_fill = accent.gamma_multiply(if dark { 0.45 } else { 0.25 });
    v.selection.stroke = Stroke::new(1.0, accent);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(4);
    }
    v.widgets.noninteractive.corner_radius = CornerRadius::same(4);
    v.widgets.inactive.weak_bg_fill = card;
    v.widgets.inactive.bg_fill = card;
    v.widgets.hovered.weak_bg_fill = card.gamma_multiply(0.85);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent.gamma_multiply(0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v
}

/// Segoe Fluent Icons, the Windows 11 system icon font the shared Fluent icons map to.
const ICON_FONT_FILE: &str = r"C:\Windows\Fonts\SegoeIcons.ttf";

/// Adds Segoe Fluent Icons as a fallback after egui's own fonts, so the shared icons' private-use
/// glyphs draw inline with text. Without the font (older Windows) the icons are simply missing.
fn install_icon_font(ctx: &egui::Context) {
    let Ok(bytes) = std::fs::read(ICON_FONT_FILE) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("fluent-icons".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("fluent-icons".into());
    }
    ctx.set_fonts(fonts);
}

/// The navigation icon for a page.
fn page_icon(page: Page) -> pulsebench_fluent::Icon {
    use pulsebench_fluent::Icon;
    match page {
        Page::Notes => Icon::Notes,
        Page::Tasks => Icon::Tasks,
        Page::Data => Icon::Data,
        Page::Settings => Icon::Settings,
        Page::Controls => Icon::Controls,
    }
}

/// eframe's app: draws the shell and clears to nothing while a backdrop is on, so the system material
/// is what shows under the translucent panels.
struct App {
    shell: Rc<RefCell<Shell>>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shell.borrow_mut().draw(ui);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if CLIENT_ALPHA && self.shell.borrow().wb.mica {
            [0.0; 4]
        } else {
            visuals.panel_fill.to_normalized_gamma_f32()
        }
    }
}

/// wgpu on DX12 with a DirectComposition swapchain: the presentation that composites alpha, so the
/// DWM backdrop shows where the frame is translucent (a plain HWND swapchain is opaque).
#[cfg(feature = "wgpu")]
fn composited_wgpu() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{wgpu, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    setup.instance_descriptor.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..WgpuConfiguration::default()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let wb = Workbench::open(CANDIDATE)?;
    let kind = wb.toolkit_setting(BACKDROP_KEY).unwrap_or_default();
    let backdrop = BACKDROPS.iter().position(|b| b.1 == kind).unwrap_or(0);
    let shell = Rc::new(RefCell::new(Shell {
        wb,
        query: String::new(),
        editor: String::new(),
        title: String::new(),
        row_filter: String::new(),
        preview: Vec::new(),
        passes: 0,
        material: None,
        backdrop,
        window_dark: std::cell::Cell::new(None),
    }));
    pulsebench_tray::start(TITLE, TITLE, shell.borrow().wb.tray_switch());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([720.0, 480.0])
            .with_transparent(CLIENT_ALPHA),
        #[cfg(feature = "wgpu")]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(feature = "wgpu")]
        wgpu_options: composited_wgpu(),
        ..Default::default()
    };
    let app = Box::new(App { shell: shell.clone() });
    let result = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            install_icon_font(&cc.egui_ctx);
            Ok(app)
        }),
    );
    // The window is gone: write any edit still waiting for its autosave.
    shell.borrow_mut().wb.flush();
    result.map_err(|error| error.to_string())?;
    Ok(())
}

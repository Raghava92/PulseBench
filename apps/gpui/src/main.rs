//! PulseBench Workbench, GPUI Kit contender.
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::base::{h_flex, v_flex, Disableable};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Root, Theme, ThemeMode};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use gpui_kit::component::Icon;
use pulsebench_fluent::Icon as FluentIcon;
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::gallery;
use pulsebench_core::markdown::{self, Block, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::markers;
use pulsebench_core::shortcut::{action_for, help_line};
use pulsebench_material as material;
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use std::ops::Range;

const CANDIDATE: &str = "gpui";
const TITLE: &str = "PulseBench Workbench (GPUI Kit)";
const COLUMN_WIDTHS: [f32; 7] = [60.0, 220.0, 110.0, 90.0, 110.0, 60.0, 80.0];
/// Opacity kept on the theme background over Mica, so text stays readable.
const MICA_TINT: f32 = 0.55;
/// Opacity of layer surfaces (sidebar, lists, tables, tabs) over the backdrop: a light tint, as WinUI's
/// layer fills over Mica.
const LAYER_TINT: f32 = 0.3;
/// Toolkit setting holding the backdrop kind chosen while the backdrop setting is on.
const BACKDROP_KEY: &str = "gpui.backdrop";
/// The backdrop kinds offered in Settings: label, stored value, GPUI's composited background and the
/// `DWM_SYSTEMBACKDROP_TYPE` DWM must hold. GPUI has no Acrylic background of its own: Acrylic uses
/// GPUI's composited Mica background with DWM's backdrop type then set to Acrylic.
const BACKDROPS: [(&str, &str, WindowBackgroundAppearance, i32); 3] = [
    ("Mica", "mica", WindowBackgroundAppearance::MicaBackdrop, material::BACKDROP_MICA),
    ("Mica Alt", "micaalt", WindowBackgroundAppearance::MicaAltBackdrop, material::BACKDROP_MICA_ALT),
    ("Acrylic", "acrylic", WindowBackgroundAppearance::MicaBackdrop, material::BACKDROP_ACRYLIC),
];

struct Shell {
    wb: Workbench,
    search: Entity<InputState>,
    title: Entity<InputState>,
    editor: Entity<TextareaState>,
    row_filter: Entity<InputState>,
    gallery_text: Entity<InputState>,
    slider: Entity<SliderState>,
    preview: Vec<Block>,
    /// Set while the editor is being filled from the store, so that the
    /// change event it raises is not taken for a user edit.
    loading: bool,
    autosave: Option<Task<()>>,
    rendered: bool,
    /// The stage 5 material marker has been emitted once the window showed.
    material_reported: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    fn new(wb: Workbench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search notes"));
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let editor = cx.new(|cx| TextareaState::new(window, cx));
        let row_filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter rows"));
        let gallery_text = cx.new(|cx| InputState::new(window, cx).placeholder("Type here"));
        let start = wb.gallery.slider as f32;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(gallery::SLIDER_MAX as f32)
                .step(1.0)
                .default_value(start)
        });

        let subscriptions = vec![
            cx.subscribe_in(&search, window, Self::on_search),
            cx.subscribe_in(&title, window, Self::on_title),
            cx.subscribe_in(&editor, window, Self::on_editor),
            cx.subscribe_in(&row_filter, window, Self::on_row_filter),
            cx.subscribe_in(&gallery_text, window, Self::on_gallery_text),
            cx.subscribe_in(&slider, window, Self::on_slider),
        ];
        // The search box owns the keyboard at startup.
        search.update(cx, |state, cx| state.focus(window, cx));

        Self {
            wb,
            search,
            title,
            editor,
            row_filter,
            gallery_text,
            slider,
            preview: Vec::new(),
            loading: false,
            autosave: None,
            rendered: false,
            material_reported: false,
            _subscriptions: subscriptions,
        }
    }

    fn on_search(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            let query = state.read(cx).value().to_string();
            self.wb.search(&query);
            cx.notify();
        }
    }

    fn on_title(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
            let title = state.read(cx).value().to_string();
            self.wb.rename_current(&title);
            cx.notify();
        }
    }

    fn on_editor(
        &mut self,
        state: &Entity<TextareaState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || !matches!(event, InputEvent::Change) {
            return;
        }
        let body = state.read(cx).value().to_string();
        self.preview = markdown::parse(&body);
        self.wb.edited(body);
        self.schedule_autosave(cx);
        cx.notify();
    }

    fn on_row_filter(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            let filter = state.read(cx).value().to_string();
            self.wb.filter_rows(&filter);
            cx.notify();
        }
    }

    fn on_gallery_text(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.wb.gallery.text = state.read(cx).value().to_string();
            self.wb.gallery.clamp();
            cx.notify();
        }
    }

    fn on_slider(
        &mut self,
        _: &Entity<SliderState>,
        event: &SliderEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SliderEvent::Change(value) = event else {
            return;
        };
        self.wb.gallery.slider = value.end().round() as i32;
        self.wb.gallery.clamp();
        cx.notify();
    }

    /// Pushes gallery state that a shortcut changed back into the widgets
    /// that keep their own copy (the slider and the text field).
    fn sync_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.wb.gallery.slider as f32;
        self.slider
            .update(cx, |state, cx| state.set_value(value, window, cx));
        let text: SharedString = self.wb.gallery.text.clone().into();
        if self.gallery_text.read(cx).value() != text {
            self.gallery_text
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
    }

    /// One pending timer at a time: each edit replaces (and so cancels) the
    /// previous one, and the timer only asks the core whether the quiet
    /// period has passed. No timer exists while nothing is unsaved.
    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_CHECK_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.wb.tick();
                this.autosave = None;
                // Not due yet (early timer) or a failed write: check again.
                if this.wb.has_unsaved() {
                    this.schedule_autosave(cx);
                }
                cx.notify();
            });
        }));
    }

    fn load(&mut self, body: String, window: &mut Window, cx: &mut Context<Self>) {
        self.preview = markdown::parse(&body);
        let title: SharedString = self
            .wb
            .current
            .as_ref()
            .map(|head| head.title.clone())
            .unwrap_or_default()
            .into();
        self.loading = true;
        self.editor
            .update(cx, |state, cx| state.set_value(body, window, cx));
        self.title
            .update(cx, |state, cx| state.set_value(title, window, cx));
        self.loading = false;
    }

    fn open(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(body) = self.wb.open_note(&id) {
            self.load(body, window, cx);
        }
        cx.notify();
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(body) = self.wb.new_note() {
            self.load(body, window, cx);
        }
        cx.notify();
    }

    /// The shared keyboard contract, seen in the capture phase so a focused
    /// input never swallows a Ctrl chord.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        if stroke.key == "escape" && !stroke.modifiers.modified() {
            if self.wb.dismiss_top() {
                cx.stop_propagation();
                self.sync_gallery(window, cx);
                cx.notify();
            }
            return;
        }
        if stroke.modifiers.alt || !stroke.modifiers.control {
            return;
        }
        let key = match stroke.key.as_str() {
            "enter" => '\n',
            single if single.chars().count() == 1 => match single.chars().next() {
                Some(c) => c,
                None => return,
            },
            _ => return,
        };
        let Some(action) = action_for(key, true, stroke.modifiers.shift) else {
            return;
        };
        cx.stop_propagation();
        let was_dark = self.wb.dark;
        if let Effect::OpenEditor(body) = self.wb.apply(action) {
            self.load(body, window, cx);
            self.editor.update(cx, |state, cx| state.focus(window, cx));
        }
        if self.wb.dark != was_dark {
            self.apply_theme(window, cx);
        }
        if self.wb.page == Page::Controls {
            self.sync_gallery(window, cx);
        }
        cx.notify();
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = if self.wb.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        fluent_colors(Theme::global_mut(cx), self.wb.dark);
        self.apply_scale(window, cx);
        self.apply_material(window, cx);
    }

    /// Stage 5: GPUI's own DWM Mica backdrop when the setting is on. The
    /// window background turns translucent so the backdrop shows through;
    /// with the setting off the theme's opaque background is kept.
    /// The marker reports what DWM then holds for the window, read back.
    fn apply_material(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let expected = BACKDROPS[backdrop_kind(&self.wb)].3;
        window.set_background_appearance(backdrop(&self.wb));
        if self.wb.mica && expected == material::BACKDROP_ACRYLIC {
            // The material's own detail is replaced by the read-back below.
            let _ = material::apply_backdrop(TITLE, expected, self.wb.dark, false);
        }
        if self.wb.mica {
            let theme = Theme::global_mut(cx);
            // Mica UI (as in WinUI): the root is fully clear so the system material is the window's
            // surface; navigation, lists, tables and tabs are light translucent layers over it; inputs keep
            // more body for legibility. Popovers, menus and dialogs stay opaque, like WinUI flyouts.
            let clear = theme.colors.background.opacity(0.0);
            theme.colors.background = clear;
            theme.tokens.background = component::ThemeToken::new(clear, clear.into());
            let c = &mut theme.colors;
            for layer in [
                &mut c.sidebar, &mut c.title_bar, &mut c.tab_bar, &mut c.list, &mut c.list_head,
                &mut c.table, &mut c.table_head, &mut c.accordion, &mut c.group_box, &mut c.muted,
            ] {
                *layer = layer.opacity(LAYER_TINT);
            }
            for layer in [&mut c.list_even, &mut c.table_even, &mut c.tab] {
                *layer = layer.opacity(LAYER_TINT / 2.0);
            }
            for control in [&mut c.input, &mut c.secondary, &mut c.button_secondary] {
                *control = control.opacity(MICA_TINT);
            }
        }
        window.refresh();
        let held = material::own_window(TITLE).and_then(|hwnd| material::backdrop_type(hwnd).ok());
        let detail = match (self.wb.mica, held) {
            (false, _) => markers::MATERIAL_NEUTRAL,
            (true, Some(kind)) if kind == expected => markers::MATERIAL_MICA,
            (true, _) => markers::MATERIAL_UNAVAILABLE,
        };
        self.wb.material_applied(detail);
    }

    /// The font scale sets GPUI Kit's base size, which is also the window's
    /// rem size, so every widget scales with it, not only plain text.
    fn apply_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = px(16.0 * f32::from(self.wb.font_scale) / 100.0);
        Theme::global_mut(cx).font_size = size;
        window.set_rem_size(size);
        window.refresh();
    }

    fn set_dark(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wb.set_dark(dark);
        self.apply_theme(window, cx);
        cx.notify();
    }

    fn nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut column = v_flex()
            .w(px(180.0))
            .flex_shrink_0()
            .h_full()
            .p_3()
            .gap_2()
            .child(div().text_lg().child("PulseBench"));
        for page in Page::ALL {
            let selected = self.wb.page == page;
            let button = Button::new(page.label())
                .icon(Icon::empty().path(fluent_path(page_icon(page))))
                .label(page.label())
                .when(selected, |b| b.primary())
                .when(!selected, |b| b.ghost())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.wb.show(page);
                    cx.notify();
                }));
            column = column.child(button);
        }
        column
            .child(div().flex_1())
            .child(div().text_xs().child(SharedString::from(self.wb.status.clone())))
            .child(div().text_xs().opacity(0.7).child(help_line()))
    }

    fn notes_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.wb.heads.len();
        v_flex()
            .w(px(300.0))
            .flex_shrink_0()
            .h_full()
            .gap_2()
            .child(
                Button::new("new-note")
                    .label("New note")
                    .on_click(cx.listener(|this, _, window, cx| this.new_note(window, cx))),
            )
            .child(
                uniform_list(
                    "notes",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        let current = this.wb.current.as_ref().map(|h| h.id.clone());
                        range
                            .filter_map(|index| this.wb.heads.get(index).map(|h| (index, h)))
                            .map(|(index, head)| {
                                let id = head.id.clone();
                                let selected = current.as_deref() == Some(head.id.as_str());
                                div()
                                    .id(index)
                                    .px_2()
                                    .py_1()
                                    .truncate()
                                    .when(selected, |d| d.bg(cx.theme().accent))
                                    .child(format!("{}  ·  {}", head.title, head.folder))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open(id.clone(), window, cx);
                                    }))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1(),
            )
    }

    fn preview_view(&self) -> impl IntoElement {
        let mut column = v_flex().gap_1();
        for block in &self.preview {
            column = column.child(match block {
                Block::Heading { level, spans } => div()
                    .text_size(px(26.0 - f32::from(*level) * 2.0))
                    .font_weight(FontWeight::BOLD)
                    .child(markdown::plain(spans)),
                Block::Paragraph(spans) => div().child(markdown::plain(spans)),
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
                    div()
                        .pl(px(f32::from(*depth) * 16.0))
                        .child(format!("{bullet} {}", markdown::plain(spans)))
                }
                Block::Code { text, .. } => div().font_family("Consolas").child(text.clone()),
                Block::Table { header, rows } => {
                    let mut table = v_flex().child(h_flex().gap_4().children(
                        header.iter().map(|c| div().w(px(140.0)).font_weight(FontWeight::BOLD).child(c.clone())),
                    ));
                    for cells in rows {
                        table = table.child(
                            h_flex()
                                .gap_4()
                                .children(cells.iter().map(|c| div().w(px(140.0)).child(c.clone()))),
                        );
                    }
                    table
                }
                Block::Rule => div().h(px(1.0)).w_full().bg(gpui_kit::rgb(0x888888)),
            });
        }
        div().id("preview").flex_1().min_w_0().h_full().overflow_y_scroll().child(column)
    }

    fn notes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor: AnyElement = if self.wb.current.is_some() {
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().w(px(320.0)).child(Input::new(&self.title)))
                        .child(Button::new("archive").label("Archive").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.wb.archive_current();
                                this.preview.clear();
                                cx.notify();
                            },
                        ))),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .gap_2()
                        .child(div().flex_1().min_w_0().h_full().child(Textarea::new(&self.editor).h_full()))
                        .when(self.wb.show_preview, |row| row.child(self.preview_view())),
                )
                .into_any_element()
        } else {
            div().child("Select a note").into_any_element()
        };
        h_flex()
            .size_full()
            .gap_2()
            .child(self.notes_list(cx))
            .child(editor)
    }

    fn tasks(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut filters = h_flex().gap_2();
        for filter in TaskFilter::ALL {
            let selected = self.wb.task_filter == filter;
            filters = filters.child(
                Button::new(filter.label())
                    .label(filter.label())
                    .when(selected, |b| b.primary())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wb.set_task_filter(filter);
                        cx.notify();
                    })),
            );
        }
        filters = filters.child(Button::new("complete").label("Complete visible").on_click(
            cx.listener(|this, _, _, cx| {
                this.wb.complete_visible();
                cx.notify();
            }),
        ));
        let count = self.wb.visible_task_count();
        v_flex().size_full().gap_2().child(filters).child(
            uniform_list(
                "tasks",
                count,
                cx.processor(|this, range: Range<usize>, _window, cx| {
                    let visible = this.wb.visible_tasks();
                    let selected = this.wb.selected_index();
                    range
                        .filter_map(|position| visible.get(position).copied())
                        .filter_map(|index| this.wb.tasks.get(index).map(|t| (index, t)))
                        .map(|(index, task)| {
                            let check = if task.status == Status::Done { "☑" } else { "☐" };
                            h_flex()
                                .id(index)
                                .gap_2()
                                .when(selected == Some(index), |d| d.bg(cx.theme().accent))
                                .child(Button::new(("toggle", index)).label(check).ghost().on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.wb.toggle_task(index);
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    Button::new(("priority", index))
                                        .label(task.priority.label())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.wb.cycle_priority(index);
                                            cx.notify();
                                        })),
                                )
                                .child(Button::new(("earlier", index)).label("−").ghost().on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.wb.shift_due(index, -1);
                                        cx.notify();
                                    }),
                                ))
                                .child(div().child(Workbench::due_label(task)))
                                .child(Button::new(("later", index)).label("+").ghost().on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.wb.shift_due(index, 1);
                                        cx.notify();
                                    }),
                                ))
                                .child(div().child(if task.reminder_day.is_some() { "⏰" } else { "" }))
                                .child(div().child(task.title.clone()))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1(),
        )
    }

    fn data(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (sort_key, descending) = self.wb.sort();
        let mut header = h_flex().gap_1();
        for (key, width) in SortKey::ALL.into_iter().zip(COLUMN_WIDTHS) {
            let arrow = match (key == sort_key, descending) {
                (true, false) => " ▲",
                (true, true) => " ▼",
                (false, _) => "",
            };
            header = header.child(
                div().w(px(width)).child(
                    Button::new(key.label())
                        .label(format!("{}{arrow}", key.label()))
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.wb.sort_rows(key);
                            cx.notify();
                        })),
                ),
            );
        }
        let mut chart = h_flex().gap_4();
        for (name, sum) in self.wb.category_totals() {
            chart = chart.child(div().child(format!("{name}: {}", money(sum))));
        }
        let count = self.wb.row_order.len();
        v_flex()
            .size_full()
            .gap_2()
            .child(div().w(px(260.0)).child(Input::new(&self.row_filter)))
            .child(chart)
            .child(header)
            .child(
                uniform_list(
                    "rows",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, _cx| {
                        range
                            .filter_map(|position| this.wb.row_at(position))
                            .map(|row| {
                                let cells = [
                                    row.id.to_string(),
                                    row.name.clone(),
                                    row.category.clone(),
                                    row.region.clone(),
                                    money(row.amount_cents),
                                    row.quantity.to_string(),
                                    score(row.score_milli),
                                ];
                                h_flex().gap_1().children(
                                    cells
                                        .into_iter()
                                        .zip(COLUMN_WIDTHS)
                                        .map(|(cell, width)| div().w(px(width)).truncate().child(cell)),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1(),
            )
    }

    fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let wb = &self.wb;
        let mut scales = h_flex().gap_2().child(div().child("Font scale"));
        for scale in FONT_SCALES {
            scales = scales.child(
                Radio::new(("scale", usize::from(scale)))
                    .label(format!("{scale}%"))
                    .checked(wb.font_scale == scale)
                    .on_click(cx.listener(move |this, _: &bool, window, cx| {
                        this.wb.set_font_scale(scale);
                        this.apply_scale(window, cx);
                        cx.notify();
                    })),
            );
        }
        v_flex()
            .gap_3()
            .child(div().text_lg().child("Appearance"))
            .child(
                Switch::new("dark")
                    .label("Dark theme")
                    .checked(wb.dark)
                    .on_click(cx.listener(|this, on: &bool, window, cx| this.set_dark(*on, window, cx))),
            )
            .child(
                Switch::new("compact")
                    .label("Compact density")
                    .checked(wb.compact)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.set_compact(*on);
                        cx.notify();
                    })),
            )
            .child(scales)
            .child(
                Switch::new("animations")
                    .label("Animations")
                    .checked(wb.animations)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.set_animations(*on);
                        cx.notify();
                    })),
            )
            .child(
                Switch::new("mica")
                    .label("Window backdrop")
                    .checked(wb.mica)
                    .on_click(cx.listener(|this, on: &bool, window, cx| {
                        this.wb.set_mica(*on);
                        // Re-applying the theme restores the opaque colours
                        // when the backdrop goes off, then applies the material.
                        this.apply_theme(window, cx);
                        cx.notify();
                    })),
            )
            .child(backdrop_choices(wb, cx))
            .child(
                Switch::new("tray")
                    .label("Minimise to tray")
                    .checked(wb.minimise_to_tray)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.set_minimise_to_tray(*on);
                        cx.notify();
                    })),
            )
            .child(
                Switch::new("split")
                    .label("Show preview beside the editor")
                    .checked(wb.show_preview)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.set_show_preview(*on);
                        cx.notify();
                    })),
            )
            .child(div().text_lg().child("Keyboard shortcuts"))
            .child(div().w_full().child(help_line()))
    }

    fn gallery_inputs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.wb.gallery;
        let mut radios = h_flex().gap_3();
        for (i, name) in gallery::RADIOS.iter().enumerate() {
            radios = radios.child(
                Radio::new(("radio", i))
                    .label(*name)
                    .checked(g.radio == i)
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.wb.gallery.radio = i;
                        cx.notify();
                    })),
            );
        }
        let mut choices = h_flex().gap_1().child(div().child("Choice"));
        for (i, name) in gallery::CHOICES.iter().enumerate() {
            choices = choices.child(
                Button::new(("choice", i))
                    .label(*name)
                    .when(g.choice == i, |b| b.primary())
                    .when(g.choice != i, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wb.gallery.choice = i;
                        cx.notify();
                    })),
            );
        }
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("press").label(format!("Pressed {} times", g.clicks)).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.wb.gallery.clicks = this.wb.gallery.clicks.saturating_add(1);
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("favourite")
                            .label("⭐")
                            .tooltip("Favourite (icon button)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.wb.gallery.clicks = this.wb.gallery.clicks.saturating_add(1);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Switch::new("g-switch")
                    .label(if g.switch_on { "Switch: on" } else { "Switch: off" })
                    .checked(g.switch_on)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.gallery.switch_on = *on;
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("g-check")
                    .label("Remember me")
                    .checked(g.checked)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.wb.gallery.checked = *on;
                        cx.notify();
                    })),
            )
            .child(radios)
            .child(
                h_flex()
                    .gap_2()
                    .child(div().child(format!("Slider {}", g.slider)))
                    .child(div().w(px(240.0)).child(Slider::new(&self.slider).accessibility_label("Slider"))),
            )
            .child(choices)
            .child(div().w(px(260.0)).child(Input::new(&self.gallery_text)))
            .child(self.gallery_steppers(cx))
    }

    /// Number field, date stepper and progress bar.
    fn gallery_steppers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.wb.gallery;
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().child("Number"))
                    .child(Button::new("num-down").label("−").ghost().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.number -= 1;
                            this.wb.gallery.clamp();
                            cx.notify();
                        },
                    )))
                    .child(div().child(g.number.to_string()))
                    .child(Button::new("num-up").label("+").ghost().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.number += 1;
                            this.wb.gallery.clamp();
                            cx.notify();
                        },
                    ))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("day-back").label("◀").ghost().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.date_day -= 1;
                            this.wb.gallery.clamp();
                            cx.notify();
                        },
                    )))
                    .child(div().child(g.date_label()))
                    .child(Button::new("day-next").label("▶").ghost().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.date_day += 1;
                            this.wb.gallery.clamp();
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .w(px(240.0))
                    .child(Progress::new("progress").value(g.progress as f32).accessibility_label("Progress")),
            )
    }

    fn gallery_structure(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.wb.gallery;
        let mut toolbar = h_flex().gap_1();
        for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
            toolbar = toolbar.child(
                Button::new(("tool", i))
                    .label(*tool)
                    .when(g.tool == Some(i), |b| b.primary())
                    .when(g.tool != Some(i), |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wb.gallery.tool = Some(i);
                        cx.notify();
                    })),
            );
        }
        let mut tabs = h_flex().gap_1();
        for (i, tab) in gallery::TABS.iter().enumerate() {
            tabs = tabs.child(
                Button::new(("tab", i))
                    .label(*tab)
                    .when(g.tab == i, |b| b.primary())
                    .when(g.tab != i, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wb.gallery.tab = i;
                        cx.notify();
                    })),
            );
        }
        let mut outline = v_flex().gap_1();
        for (b, (name, leaves)) in gallery::TREE.iter().enumerate() {
            let open = g.tree_open.get(b).copied().unwrap_or(false);
            outline = outline.child(
                Button::new(("branch", b))
                    .label(format!("{} {name}", if open { "▾" } else { "▸" }))
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(slot) = this.wb.gallery.tree_open.get_mut(b) {
                            *slot = !*slot;
                        }
                        cx.notify();
                    })),
            );
            if open {
                for leaf in *leaves {
                    outline = outline.child(div().pl(px(28.0)).child(*leaf));
                }
            }
        }
        let tab_name = gallery::TABS.get(g.tab).copied().unwrap_or_default();
        v_flex()
            .gap_2()
            .child(toolbar)
            .child(tabs)
            .child(div().child(format!("{tab_name} tab content")))
            .child(outline)
    }

    /// The buttons that open each overlay.
    fn overlay_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.wb.gallery;
        h_flex()
            .gap_2()
            .child(Button::new("popover").label("Popover").on_click(cx.listener(
                |this, _, _, cx| {
                    this.wb.gallery.popover_open = !this.wb.gallery.popover_open;
                    cx.notify();
                },
            )))
            .child(Button::new("menu").label("Menu").on_click(cx.listener(|this, _, _, cx| {
                this.wb.gallery.menu_open = !this.wb.gallery.menu_open;
                cx.notify();
            })))
            .child(Button::new("dialog").label("Open dialog").on_click(cx.listener(
                |this, _, _, cx| {
                    this.wb.gallery.modal_open = true;
                    cx.notify();
                },
            )))
            .child(Button::new("toast").label("Show toast").on_click(cx.listener(
                |this, _, _, cx| {
                    this.wb.gallery.notify("Saved to Inbox");
                    cx.notify();
                },
            )))
            .when_some(g.menu_choice.and_then(|i| gallery::MENU.get(i)), |row, entry| {
                row.child(div().child(format!("Menu: {entry}")))
            })
    }

    fn gallery_overlays(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = &self.wb.gallery;
        let mut column = v_flex().gap_2().child(self.overlay_buttons(cx));
        let panel = |id: &'static str| {
            v_flex()
                .id(id)
                .p_2()
                .gap_1()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .bg(cx.theme().popover)
        };
        if g.popover_open {
            column = column.child(
                panel("popover-panel")
                    .child("A popover anchored to its button")
                    .child(Button::new("popover-close").label("Close popover").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.popover_open = false;
                            cx.notify();
                        },
                    ))),
            );
        }
        if g.menu_open {
            let mut menu = panel("menu-panel");
            for (i, entry) in gallery::MENU.iter().enumerate() {
                menu = menu.child(Button::new(("menu-item", i)).label(*entry).ghost().on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.wb.gallery.menu_choice = Some(i);
                        this.wb.gallery.menu_open = false;
                        cx.notify();
                    }),
                ));
            }
            column = column.child(menu);
        }
        if g.modal_open {
            column = column.child(
                panel("dialog-panel")
                    .child(div().text_lg().child("Dialog"))
                    .child("A modal dialog: Escape or Close dismisses it.")
                    .child(Button::new("dialog-close").label("Close").primary().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.wb.gallery.modal_open = false;
                            cx.notify();
                        },
                    ))),
            );
        }
        if let Some(message) = g.toast.clone() {
            column = column.child(
                panel("toast-panel").child(
                    h_flex()
                        .gap_2()
                        .child(div().child(message))
                        .child(Button::new("toast-close").label("Dismiss").ghost().on_click(cx.listener(
                            |this, _, _, cx| {
                                this.wb.gallery.toast = None;
                                cx.notify();
                            },
                        ))),
                ),
            );
        }
        column
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("controls").size_full().overflow_y_scroll().child(
            v_flex()
                .gap_4()
                .child(div().text_lg().child("Controls & accessibility"))
                .child(self.gallery_structure(cx))
                .child(self.gallery_inputs(cx))
                .child(self.gallery_overlays(cx)),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.material_reported && self.rendered {
            // The window is shown by the second render, so DWM can be read back.
            self.material_reported = true;
            self.apply_material(window, cx);
        }
        if self.rendered {
            // The element tree of the first frame was built and handed to
            // the renderer before this second render.
            pulsebench_core::phase::mark("second render");
            self.wb.frame_presented("second-render");
        } else {
            self.rendered = true;
            cx.notify();
        }
        let page: AnyElement = match self.wb.page {
            Page::Notes => self.notes(cx).into_any_element(),
            Page::Tasks => self.tasks(cx).into_any_element(),
            Page::Data => self.data(cx).into_any_element(),
            Page::Settings => self.settings(cx).into_any_element(),
            Page::Controls => self.controls(cx).into_any_element(),
        };
        let scale = f32::from(self.wb.font_scale) / 100.0;
        h_flex()
            .size_full()
            .text_size(px(14.0 * scale))
            .capture_key_down(cx.listener(Self::on_key))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.nav(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .h_full()
                    .p_2()
                    .gap_2()
                    .child(Input::new(&self.search))
                    .child(page),
            )
    }
}

/// Prefix under which [`FluentAssets`] serves the shared Fluent System Icons.
const FLUENT_PREFIX: &str = "fluent/";

/// gpui-kit's own assets plus the shared Fluent System Icons (`fluent/{stem}.svg`), served from the
/// SVG text compiled into `pulsebench_fluent`; GPUI rasterises and caches each one once per size.
struct FluentAssets;

impl AssetSource for FluentAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let fluent = path.strip_prefix(FLUENT_PREFIX).and_then(|name| name.strip_suffix(".svg"));
        if let Some(stem) = fluent {
            let found = FluentIcon::ALL.into_iter().find(|icon| icon.file_stem() == stem);
            return Ok(found.map(|icon| std::borrow::Cow::Borrowed(icon.svg(false).as_bytes())));
        }
        assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        assets::Assets.list(path)
    }
}

/// The asset path of a shared Fluent icon.
fn fluent_path(icon: FluentIcon) -> SharedString {
    format!("{FLUENT_PREFIX}{}.svg", icon.file_stem()).into()
}

/// The Fluent icon for a page in the navigation.
fn page_icon(page: Page) -> FluentIcon {
    match page {
        Page::Notes => FluentIcon::Notes,
        Page::Tasks => FluentIcon::Tasks,
        Page::Data => FluentIcon::Data,
        Page::Settings => FluentIcon::Settings,
        Page::Controls => FluentIcon::Controls,
    }
}

/// Index into `BACKDROPS` of the saved backdrop kind.
fn backdrop_kind(wb: &Workbench) -> usize {
    let kind = wb.toolkit_setting(BACKDROP_KEY).unwrap_or_default();
    BACKDROPS.iter().position(|b| b.1 == kind).unwrap_or(0)
}

/// GPUI's own window background for the backdrop setting.
fn backdrop(wb: &Workbench) -> WindowBackgroundAppearance {
    if wb.mica {
        BACKDROPS[backdrop_kind(wb)].2
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// One button per backdrop kind; the chosen one is highlighted, all are disabled while the backdrop is off.
fn backdrop_choices(wb: &Workbench, cx: &mut Context<Shell>) -> impl IntoElement {
    let chosen = backdrop_kind(wb);
    let mut row = h_flex().gap_2().pl_8();
    for (index, (label, value, ..)) in BACKDROPS.into_iter().enumerate() {
        let mut choice = Button::new(("backdrop", index)).label(label).disabled(!wb.mica);
        if index == chosen {
            choice = choice.primary();
        }
        row = row.child(choice.on_click(cx.listener(move |this, _, window, cx| {
            this.wb.set_toolkit_setting(BACKDROP_KEY, value);
            this.apply_theme(window, cx);
            cx.notify();
        })));
    }
    row
}

/// A kit colour from a shared Fluent token.
fn token(color: pulsebench_fluent::Rgba) -> gpui::Hsla {
    gpui::rgba(color.rgba_u32()).into()
}

/// WinUI 3 colours over the kit theme: the accent for primary buttons, switches and focus; the subtle
/// selected fill (not a solid pill) for selected rows and list items, as WinUI's list and navigation do.
fn fluent_colors(theme: &mut Theme, dark: bool) {
    let p = pulsebench_fluent::palette(dark);
    let c = &mut theme.colors;
    let accent = token(p.accent);
    for primary in [&mut c.primary, &mut c.button_primary, &mut c.switch, &mut c.ring, &mut c.list_active_border] {
        *primary = accent;
    }
    for hover in [&mut c.primary_hover, &mut c.button_primary_hover] {
        *hover = accent.opacity(0.9);
    }
    for pressed in [&mut c.primary_active, &mut c.button_primary_active] {
        *pressed = accent.opacity(0.8);
    }
    for on_accent in [&mut c.primary_foreground, &mut c.button_primary_foreground] {
        *on_accent = token(p.on_accent);
    }
    c.accent = token(p.subtle_selected);
    c.list_active = token(p.subtle_selected);
    c.list_hover = token(p.subtle_hover);
    c.accent_foreground = token(p.text);
    c.selection = accent.opacity(0.35);
}


fn main() {
    pulsebench_core::phase::mark("main");
    let wb = match Workbench::open(CANDIDATE) {
        Ok(wb) => wb,
        Err(error) => {
            eprintln!("cannot open the workbench: {error}");
            std::process::exit(1);
        }
    };
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let dark = wb.dark;
    let base = px(16.0 * f32::from(wb.font_scale) / 100.0);
    let backdrop = backdrop(&wb);

    pulsebench_core::phase::mark("workbench open");
    application().with_assets(FluentAssets).run(move |cx| {
        pulsebench_core::phase::mark("gpui running");
        init(cx);
        pulsebench_core::phase::mark("kit init");
        Theme::change(
            if dark { ThemeMode::Dark } else { ThemeMode::Light },
            None,
            cx,
        );
        fluent_colors(Theme::global_mut(cx), dark);
        Theme::global_mut(cx).font_size = base;
        let options = WindowOptions {
            window_background: backdrop,
            titlebar: Some(TitlebarOptions {
                title: Some(TITLE.into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1180.0), px(760.0)),
                cx,
            ))),
            ..Default::default()
        };
        // 0.13: opening is async; dropping the task would cancel the window.
        open_window(options, cx, move |window, cx| {
            pulsebench_core::phase::mark("window open");
            let shell = cx.new(|cx| Shell::new(wb, window, cx));
            cx.new(|cx| Root::new(shell, window, cx))
        })
        .detach_and_log_err(cx);
    });
}

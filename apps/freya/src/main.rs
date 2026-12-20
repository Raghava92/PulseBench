#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freya::code_editor::{CodeEditor, CodeEditorData, Rope};
use freya::prelude::*;
use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use pulsebench_fluent::{Icon, ICON_FONT};
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::gallery::TOUR;
use pulsebench_core::markdown::plain_document;
use pulsebench_core::shortcut::help_line;
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{action_for, Action, Effect, Page, TaskFilter, Workbench};

#[path = "../../workbench_view.rs"]
mod workbench_view;
use workbench_view::{Area, AREA_COUNT, LIST_ROW_HEIGHT};

const TITLE: &str = "PulseBench Workbench (Freya)";
type Shared = Rc<RefCell<Workbench>>;

fn main() {
    let wb = Workbench::open("freya").expect("open Freya Workbench profile");
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    launch(
        LaunchConfig::new().with_window(
            WindowConfig::new_app(Desktop(Rc::new(RefCell::new(wb))))
                .with_title(TITLE)
                .with_size(1120.0, 780.0),
        ),
    );
}

struct Desktop(Shared);

#[derive(Clone)]
struct Ui {
    wb: Shared,
    revisions: [State<u64>; AREA_COUNT],
    task_order: Rc<RefCell<Vec<usize>>>,
    page: State<Page>,
    editor: State<CodeEditorData>,
    editor_focus: AccessibilityId,
    live_text: State<String>,
    title: State<String>,
    filter: State<String>,
    pending_save: Rc<Cell<Option<TaskHandle>>>,
}

impl Ui {
    fn sync(&mut self, area: Area) {
        if matches!(area, Area::Tasks) {
            *self.task_order.borrow_mut() = self.wb.borrow().visible_tasks();
        }
        let page = self.wb.borrow().page;
        if page != *self.page.peek() {
            *self.page.write() = page;
        }
        if !matches!(area, Area::Page | Area::Status) {
            self.bump(area);
        }
        self.bump(Area::Status);
    }

    fn bump(&mut self, area: Area) {
        *self.revisions[area as usize].write() += 1;
    }

    fn track(&self, area: Area) {
        let _ = self.revisions[area as usize].read();
    }

    fn update(&mut self, area: Area, f: impl FnOnce(&mut Workbench)) {
        f(&mut self.wb.borrow_mut());
        self.sync(area);
    }

    fn set_note(&mut self, text: String) {
        *self.title.write() = self
            .wb
            .borrow()
            .current
            .as_ref()
            .map_or(String::new(), |n| n.title.clone());
        let data = CodeEditorData::new(Rope::from_str(&text), None);
        *self.live_text.write() = text;
        *self.editor.write() = data;
        self.editor_focus.request_focus();
    }

    fn apply(&mut self, action: Action) {
        let effect = self.wb.borrow_mut().apply(action);
        if let Effect::OpenEditor(text) = effect {
            self.set_note(text);
        }
        if matches!(action, Action::ToggleTheme) {
            material(&mut self.wb.borrow_mut());
        }
        if matches!(action, Action::RowFilterNext) {
            *self.filter.write() = self.wb.borrow().row_filter().to_owned();
        }
        self.sync(Area::for_action(action));
    }

    fn handle_key(&mut self, event: &Event<KeyboardEventData>) {
        if event.key == Key::Named(NamedKey::Escape) {
            self.update(Area::Gallery, |wb| {
                wb.dismiss_top();
                wb.escape_seen();
            });
            event.prevent_default();
        } else if let Some(action) = workbench_shortcut(event) {
            event.prevent_default();
            self.apply(action);
        }
    }
}

fn workbench_shortcut(event: &Event<KeyboardEventData>) -> Option<Action> {
    let modifiers = event.modifiers;
    if !modifiers.contains(Modifiers::CONTROL) || modifiers.intersects(Modifiers::ALT | Modifiers::META) {
        return None;
    }
    let key = match event.key {
        Key::Named(NamedKey::Enter) => '\n',
        _ => event.try_as_str().filter(|text| text.len() == 1)?.chars().next()?,
    };
    action_for(key, true, modifiers.contains(Modifiers::SHIFT))
}

fn accepts_text_key(event: Event<KeyboardEventData>) -> bool {
    event.key != Key::Named(NamedKey::Escape) && workbench_shortcut(&event).is_none()
}

fn material(wb: &mut Workbench) {
    let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, false);
    wb.material_applied(detail);
}

impl App for Desktop {
    fn render(&self) -> impl IntoElement {
        let ui = Ui {
            wb: self.0.clone(),
            revisions: [
                use_state(|| 0), use_state(|| 0), use_state(|| 0), use_state(|| 0),
                use_state(|| 0), use_state(|| 0), use_state(|| 0),
            ],
            task_order: use_hook(|| Rc::new(RefCell::new(self.0.borrow().visible_tasks()))),
            page: use_state(|| Page::Notes),
            editor: use_state(|| CodeEditorData::new(Rope::new(), None)),
            editor_focus: use_a11y(),
            live_text: use_state(String::new),
            title: use_state(String::new),
            filter: use_state(String::new),
            pending_save: use_hook(|| Rc::new(Cell::new(None))),
        };
        let query = use_state(String::new);
        workbench_effects(&ui, query);
        ui.track(Area::Settings);
        let wb = ui.wb.borrow();
        let (bg, fg) = if wb.dark {
            (Color::from_rgb(25, 32, 40), Color::from_rgb(233, 239, 246))
        } else {
            (Color::from_rgb(246, 248, 251), Color::from_rgb(24, 34, 46))
        };
        let nav = Page::ALL.map(|page| {
            let mut ui = ui.clone();
            nav_click(page, move || ui.apply(Action::Show(page)))
        });
        let spacing = wb.spacing();
        let font_size = wb.text_size(14.0);
        drop(wb);
        let mut keyboard = ui.clone();
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .direction(Direction::Vertical)
            .padding(spacing)
            .spacing(spacing)
            .background(bg)
            .color(fg)
            .font_size(font_size)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                keyboard.handle_key(&e);
            })
            .child(row().spacing(6.0).children(nav))
            .child(PageView { ui: ui.clone(), query })
            .child(StatusLine(ui))
    }
}

fn workbench_effects(ui: &Ui, query: State<String>) {
    let close = ui.wb.clone();
    use_drop(move || {
        close.borrow_mut().flush();
    });
    let ready = ui.wb.clone();
    use_after_side_effect(move || {
        if pulsebench_material::own_window(TITLE).is_some() {
            let mut wb = ready.borrow_mut();
            material(&mut wb);
            wb.frame_presented("after-layout");
        }
    });
    let mut search = ui.clone();
    use_side_effect(move || {
        let text = query.read();
        if text.as_str() != search.wb.borrow().query {
            search.update(Area::Notes, |wb| wb.search(&text));
        }
    });
    let mut change = ui.clone();
    use_side_effect(move || {
        let text = change.editor.read().rope.to_string();
        if text == *change.live_text.peek() {
            return;
        }
        *change.live_text.write() = text.clone();
        change.wb.borrow_mut().edited(text);
        if let Some(task) = change.pending_save.take() {
            task.cancel();
        }
        let mut ui = change.clone();
        change.pending_save.set(Some(spawn_forever(async move {
            futures_timer::Delay::new(AUTOSAVE_CHECK_DELAY).await;
            ui.pending_save.set(None);
            if ui.wb.borrow_mut().tick() {
                ui.bump(Area::Status);
            }
        })));
    });
    let mut filter = ui.clone();
    use_side_effect(move || {
        let text = filter.filter.read();
        if text.as_str() != filter.wb.borrow().row_filter() {
            filter.update(Area::Rows, |wb| wb.filter_rows(&text));
        }
    });

}

impl PartialEq for Ui {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.wb, &other.wb)
    }
}

#[derive(Clone, PartialEq)]
struct PageView {
    ui: Ui,
    query: State<String>,
}

impl Component for PageView {
    fn render(&self) -> impl IntoElement {
        let ui = &self.ui;
        let page = *ui.page.read();
        ui.track(Area::for_page(page));
        ui.track(Area::Settings);
        let wb = ui.wb.borrow();
        let content = match page {
            Page::Notes => notes(ui, &wb, self.query),
            Page::Tasks => tasks(ui, &wb),
            Page::Data => data_lab(ui, &wb),
            Page::Settings => settings(ui, &wb),
            Page::Controls => controls(ui, &wb),
        };
        // A page owns its component scopes even when the adjacent page uses the same slot.
        rect().width(Size::fill()).height(Size::fill()).child(
            rect().key(page.label()).width(Size::fill()).height(Size::fill()).child(content),
        )
    }
}

#[derive(Clone, PartialEq)]
struct StatusLine(Ui);

impl Component for StatusLine {
    fn render(&self) -> impl IntoElement {
        self.0.track(Area::Status);
        label().text(self.0.wb.borrow().status.clone())
    }
}

fn row() -> Rect {
    rect().direction(Direction::Horizontal)
}

fn column() -> Rect {
    rect().direction(Direction::Vertical)
}

fn click(text: impl Into<String>, mut press: impl FnMut() + 'static) -> Element {
    let text = text.into();
    Button::new()
        .compact()
        .on_press(move |_| press())
        .child(label().text(text))
        .into()
}

/// A navigation button: the page's Fluent icon (Segoe Fluent Icons glyph) before its label.
fn nav_click(page: Page, mut press: impl FnMut() + 'static) -> Element {
    let glyph = Icon::page_glyph(page as usize).to_string();
    Button::new()
        .compact()
        .on_press(move |_| press())
        .child(
            rect()
                .direction(Direction::Horizontal)
                .spacing(8.)
                .child(label().text(glyph).font_family(ICON_FONT))
                .child(label().text(page.label())),
        )
        .into()
}

fn input(prefix: &'static str, value: State<String>) -> Input {
    Input::new(value)
        .placeholder(prefix)
        .on_pre_key_down(accepts_text_key)
}

fn notes(ui: &Ui, wb: &Workbench, search: State<String>) -> Element {
    let mut new = ui.clone();
    let heads = VirtualScrollView::new_with_data(ui.list_source(Area::Notes), note_row)
        .length(wb.heads.len())
        .item_size(LIST_ROW_HEIGHT);
    let pane: Element = if wb.current.is_some() {
        let mut rename = ui.clone();
        let mut archive = ui.clone();
        let editor = CodeEditor::new(ui.editor, ui.editor_focus)
            .gutter(false)
            .show_whitespace(false)
            .font_family("Consolas")
            .font_size(wb.text_size(14.0))
            .a11y_auto_focus(true)
            .on_pre_key_down(accepts_text_key);
        let mut panels = row()
            .width(Size::fill())
            .height(Size::fill())
            .spacing(8.0)
            .child(
                column()
                    .width(if wb.show_preview {
                        Size::percent(54.0)
                    } else {
                        Size::fill()
                    })
                    .height(Size::fill())
                    .child(editor),
            );
        if wb.show_preview {
            panels = panels.child(
                column()
                    .width(Size::fill())
                    .height(Size::fill())
                    .child(NotePreview { text: ui.live_text }),
            );
        }
        column()
            .width(Size::fill())
            .height(Size::fill())
            .spacing(6.0)
            .child(
                row()
                    .spacing(6.0)
                    .child(input("Note title", ui.title))
                    .child(click("Save title", move || {
                        let title = rename.title.peek().clone();
                        rename.update(Area::Notes, |wb| wb.rename_current(&title));
                    }))
                    .child(click("Archive", move || {
                        archive.update(Area::Notes, Workbench::archive_current)
                    })),
            )
            .child(panels)
            .into()
    } else {
        label().text("Select a note or start a new one.").into()
    };
    row()
        .width(Size::fill())
        .height(Size::fill())
        .spacing(8.0)
        .child(
            column()
                .width(Size::px(270.0))
                .height(Size::fill())
                .spacing(6.0)
                .child(
                    row()
                        .spacing(6.0)
                        .child(
                            input("Search notes", search)
                                .auto_focus(wb.current.is_none()),
                        )
                        .child(click("New", move || new.apply(Action::NewNote))),
                )
                .child(heads),
        )
        .child(pane)
        .into()
}

#[derive(Clone, PartialEq)]
struct NotePreview {
    text: State<String>,
}

impl Component for NotePreview {
    fn render(&self) -> impl IntoElement {
        let text = self.text;
        let body = use_memo(move || plain_document(&text.read()));
        ScrollView::new().child(label().text(body.read().clone()))
    }
}

fn tasks(ui: &Ui, _wb: &Workbench) -> Element {
    let filters = TaskFilter::ALL.map(|filter| {
        let mut ui = ui.clone();
        click(filter.label(), move || {
            ui.update(Area::Tasks, |w| w.set_task_filter(filter))
        })
    });
    let mut complete = ui.clone();
    let rows = VirtualScrollView::new_with_data(ui.list_source(Area::Tasks), task_row)
        .length(ui.task_order.borrow().len())
        .item_size(LIST_ROW_HEIGHT);
    column()
        .width(Size::fill())
        .height(Size::fill())
        .spacing(6.0)
        .child(
            row()
                .spacing(5.0)
                .children(filters)
                .child(click("Complete visible", move || {
                    complete.apply(Action::CompleteVisible)
                })),
        )
        .child(rows)
        .into()
}

#[derive(Clone, PartialEq)]
struct ListSource {
    ui: Ui,
    revision: u64,
}

impl Ui {
    fn list_source(&self, area: Area) -> ListSource {
        ListSource { ui: self.clone(), revision: *self.revisions[area as usize].peek() }
    }
}

fn note_row(position: usize, source: &ListSource) -> Element {
    let mut ui = source.ui.clone();
    let wb = ui.wb.borrow();
    let Some(head) = wb.heads.get(position) else { return label().text("").into() };
    let id = head.id.clone();
    let title = head.title.clone();
    drop(wb);
    rect().height(Size::px(LIST_ROW_HEIGHT)).child(click(title, move || {
        let result = ui.wb.borrow_mut().open_note(&id);
        if let Some(text) = result {
            ui.set_note(text);
        }
        ui.sync(Area::Notes);
    })).into()
}

fn task_row(position: usize, source: &ListSource) -> Element {
    let ui = &source.ui;
    let Some(index) = ui.task_order.borrow().get(position).copied() else { return label().text("").into() };
    let wb = ui.wb.borrow();
    let Some(task) = wb.tasks.get(index) else { return label().text("").into() };
    let title = format!(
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
    let mut toggle = ui.clone();
    let mut priority = ui.clone();
    let mut earlier = ui.clone();
    let mut later = ui.clone();
    row()
        .height(Size::px(LIST_ROW_HEIGHT))
        .spacing(6.0)
        .child(label().text(title))
        .child(click("Toggle", move || {
            toggle.update(Area::Tasks, |w| w.toggle_task(index))
        }))
        .child(click("Priority", move || {
            priority.update(Area::Tasks, |w| w.cycle_priority(index))
        }))
        .child(click("− day", move || {
            earlier.update(Area::Tasks, |w| w.shift_due(index, -1))
        }))
        .child(click("+ day", move || {
            later.update(Area::Tasks, |w| w.shift_due(index, 1))
        }))
        .into_element()
}

#[derive(Clone)]
struct RowSource {
    wb: Shared,
    rev: u64,
}

impl PartialEq for RowSource {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.wb, &other.wb) && self.rev == other.rev
    }
}

fn data_lab(ui: &Ui, wb: &Workbench) -> Element {
    let headers = SortKey::ALL.map(|key| {
        let mut ui = ui.clone();
        click(key.label(), move || ui.update(Area::Rows, |w| w.sort_rows(key)))
    });
    let totals = wb
        .category_totals()
        .into_iter()
        .map(|(name, cents)| format!("{name}: {}", money(cents)))
        .collect::<Vec<_>>()
        .join("   ");
    let source = RowSource {
        wb: ui.wb.clone(),
        rev: *ui.revisions[Area::Rows as usize].peek(),
    };
    let rows = VirtualScrollView::new_with_data(source, |index, source| {
        let wb = source.wb.borrow();
        let text = wb.row_at(index).map_or(String::new(), |r| {
            format!(
                "{:>6}  {:<28} {:<10} {:<8} {:>14} {:>5} {:>8}",
                r.id,
                r.name,
                r.category,
                r.region,
                money(r.amount_cents),
                r.quantity,
                score(r.score_milli)
            )
        });
        rect()
            .height(Size::px(wb.row_height()))
            .font_family("Consolas")
            .child(label().text(text))
            .into()
    })
    .length(wb.row_order.len())
    .item_size(wb.row_height());
    column()
        .width(Size::fill())
        .height(Size::fill())
        .spacing(6.0)
        .child(input("Filter rows", ui.filter))
        .child(label().text(totals))
        .child(row().spacing(5.0).children(headers))
        .child(rows)
        .into()
}

fn settings(ui: &Ui, wb: &Workbench) -> Element {
    type Toggle = (&'static str, bool, fn(&mut Workbench, bool));
    let options: [Toggle; 8] = [
        ("Dark theme", wb.dark, Workbench::set_dark),
        ("Compact density", wb.compact, Workbench::set_compact),
        ("Animations", wb.animations, Workbench::set_animations),
        ("Mica", chosen_material(&wb) == WindowMaterial::Mica, |w, on| set_kind(w, on, WindowMaterial::Mica)),
        ("Mica Alt", chosen_material(&wb) == WindowMaterial::MicaAlt, |w, on| set_kind(w, on, WindowMaterial::MicaAlt)),
        ("Acrylic", chosen_material(&wb) == WindowMaterial::Acrylic, |w, on| set_kind(w, on, WindowMaterial::Acrylic)),
        (
            "Minimise to tray",
            wb.minimise_to_tray,
            Workbench::set_minimise_to_tray,
        ),
        (
            "Preview beside editor",
            wb.show_preview,
            Workbench::set_show_preview,
        ),
    ];
    let toggles = options.map(|(name, enabled, set)| {
        let mut ui = ui.clone();
        click(
            format!("{name}: {}", if enabled { "On" } else { "Off" }),
            move || {
                ui.update(Area::Settings, |w| set(w, !enabled));
                if matches!(name, "Dark theme" | "Mica" | "Mica Alt" | "Acrylic") {
                    material(&mut ui.wb.borrow_mut());
                }
            },
        )
    });
    let scales = FONT_SCALES.map(|scale| {
        let mut ui = ui.clone();
        click(format!("{scale}%"), move || {
            ui.update(Area::Settings, |w| w.set_font_scale(scale))
        })
    });
    ScrollView::new()
        .child(
            column()
                .spacing(5.0)
                .children(toggles)
                .child(row().spacing(5.0).children(scales))
                .child(label().text(help_line())),
        )
        .into()
}

fn controls(ui: &Ui, wb: &Workbench) -> Element {
use pulsebench_core::gallery::TourStep;

    let steps = TOUR
        .into_iter()
        .filter(|step| {
            !matches!(
                step,
                TourStep::Switch | TourStep::Check | TourStep::SliderUp | TourStep::SliderDown
            )
        })
        .map(|step| {
            let mut ui = ui.clone();
            click(step.name(), move || ui.update(Area::Gallery, |w| w.gallery.step(step)))
        });
    let mut toggle = ui.clone();
    let mut check = ui.clone();
    let mut slide = ui.clone();
    let toggle = Switch::new()
        .toggled(wb.gallery.switch_on)
        .on_toggle(move |_| {
            toggle.update(Area::Gallery, |w| w.gallery.switch_on = !w.gallery.switch_on);
        });
    let checkbox = Button::new()
        .on_press(move |_| {
            check.update(Area::Gallery, |w| w.gallery.checked = !w.gallery.checked);
        })
        .child(Checkbox::new().selected(wb.gallery.checked))
        .child(label().text("Checkbox"));
    let slider = Slider::new(move |value: f64| {
        slide.update(Area::Gallery, |w| w.gallery.slider = value.round() as i32);
    })
    .value(f64::from(wb.gallery.slider))
    .size(Size::px(180.0));
    ScrollView::new()
        .child(
            column()
                .spacing(5.0)
                .child(label().text(wb.gallery.summary()))
                .child(
                    row()
                        .spacing(6.0)
                        .child(toggle)
                        .child(checkbox)
                        .child(slider),
                )
                .child(ProgressBar::new(wb.gallery.progress as f32).width(Size::px(180.0)))
                .children(steps),
        )
        .into()
}

/// A backdrop toggle row's setter: switched on chooses its own kind, switched off chooses Solid.
fn set_kind(wb: &mut Workbench, on: bool, kind: WindowMaterial) {
    choose_material(wb, if on { kind } else { WindowMaterial::Solid });
}
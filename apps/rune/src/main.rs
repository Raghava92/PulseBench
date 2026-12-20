//! PulseBench Workbench on Rune: Rune Kit controls, virtualized rows and the shared Workbench core.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use pulsebench_core::app::{AUTOSAVE_CHECK_DELAY, FONT_SCALES};
use pulsebench_core::gallery::{CHOICES, MENU, NUMBER_RANGE, RADIOS, SLIDER_MAX, TABS, TOOLBAR, TREE};
use pulsebench_core::shortcut::help_line;
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{action_for, Action, Effect, Page, Status, TaskFilter, Workbench};
use rune::tok::{self, Theme};
use rune::{
    col, el, row, text, AppSpec, Cx, El, FramePresented, GrowthSpec, Key, KeyEvent, QuitResponse, ScrollSpec, TextEdit, TextStyle,
    Tx,
};
use rune_kit::{
    Button, ButtonVariant, Checkbox, Kit, PaletteSeed, RadioGroup, RadioItem, SegmentedControl, Slider, Switch, TextArea,
    TextInput,
};

const TITLE: &str = "PulseBench Workbench (Rune)";
const LIST_ROW_HEIGHT: f32 = 34.0;
const TASK_ROW_HEIGHT: f32 = 40.0;

/// Window state: the shared Workbench plus the text models Rune Kit fields edit in place.
struct State {
    wb: Rc<RefCell<Workbench>>,
    search: TextEdit,
    title: TextEdit,
    body: TextEdit,
    filter: TextEdit,
    /// The Controls page's text box.
    gallery_text: TextEdit,
    /// Last text the Workbench saw for search, body and filter, so `poll` forwards only changes.
    seen: [String; 3],
    save_due: Option<f64>,
    task_order: Vec<usize>,
    /// Bumped on every model change so virtual rows rebuild; scrolling alone never bumps it.
    version: u64,
}

impl State {
    fn new(wb: Workbench) -> Self {
        let query = wb.query.clone();
        let filter = wb.row_filter().to_owned();
        let task_order = wb.visible_tasks();
        Self {
            search: TextEdit::new(query.as_str()),
            filter: TextEdit::new(filter.as_str()),
            title: TextEdit::new(""),
            body: TextEdit::new(""),
            gallery_text: TextEdit::new(wb.gallery.text.as_str()),
            seen: [query, String::new(), filter],
            save_due: None,
            task_order,
            version: 0,
            wb: Rc::new(RefCell::new(wb)),
        }
    }

    fn act(&mut self, action: Action) {
        let effect = self.wb.borrow_mut().apply(action);
        if let Effect::OpenEditor(body) = effect {
            self.load_note(body);
        }
        if matches!(action, Action::ToggleTheme) {
            self.material();
        }
        if matches!(action, Action::RowFilterNext) {
            let filter = self.wb.borrow().row_filter().to_owned();
            self.filter = TextEdit::new(filter.as_str());
            self.seen[2] = filter;
        }
        self.refresh();
    }

    fn change(&mut self, f: impl FnOnce(&mut Workbench)) {
        f(&mut self.wb.borrow_mut());
        self.refresh();
    }

    fn refresh(&mut self) {
        self.task_order = self.wb.borrow().visible_tasks();
        self.version = self.version.wrapping_add(1);
    }

    fn open(&mut self, id: &str) {
        let body = self.wb.borrow_mut().open_note(id);
        if let Some(body) = body {
            self.load_note(body);
        }
        self.refresh();
    }

    fn load_note(&mut self, body: String) {
        let title = self.wb.borrow().current.as_ref().map_or(String::new(), |n| n.title.clone());
        self.title = TextEdit::new(title.as_str());
        self.body = TextEdit::new(body.as_str());
        self.seen[1] = body;
    }

    fn material(&self) {
        let mut wb = self.wb.borrow_mut();
        let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, true);
        wb.material_applied(detail);
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if let Ok(mut wb) = self.wb.try_borrow_mut() {
            wb.flush();
        }
    }
}

fn main() {
    let wb = match Workbench::open("rune") {
        Ok(wb) => wb,
        Err(error) => {
            eprintln!("PulseBench (Rune): cannot open the Workbench profile: {error}");
            std::process::exit(1);
        }
    };
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    let state = State::new(wb);
    let hook = state.wb.clone();
    let mut presented = false;
    let spec = AppSpec {
        min_size: Some((720.0, 520.0)),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init(TITLE, (1120.0, 780.0), view)
    };
    let backdrop = rune_backdrop(pulsebench_material::chosen_material(&state.wb.borrow()));
    spec.with_state(state)
        // Transparent so a backdrop can fill the client area; the root paints the theme colour when Solid.
        .window_options(rune::WindowOptions::default().transparent(true))
        .window_backdrop(backdrop)
        .on_frame_presented(move |_: &FramePresented| {
            if presented {
                return;
            }
            if let Ok(mut wb) = hook.try_borrow_mut() {
                presented = true;
                let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&wb), wb.dark, true);
                wb.material_applied(detail);
                wb.frame_presented("frame-presented");
            }
        })
        .on_quit_request(|s: &mut State, _: &mut Tx| {
            s.wb.borrow_mut().flush();
            QuitResponse::Quit
        })
        .run();
}

/// Forwards field edits to the Workbench; the autosave check runs on its own wake, not a polling timer.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.search.text != s.seen[0] {
        s.seen[0].clone_from(&s.search.text);
        let query = s.seen[0].clone();
        s.change(|wb| wb.search(&query));
        changed = true;
    }
    if s.filter.text != s.seen[2] {
        s.seen[2].clone_from(&s.filter.text);
        let filter = s.seen[2].clone();
        s.change(|wb| wb.filter_rows(&filter));
        changed = true;
    }
    if s.body.text != s.seen[1] {
        s.seen[1].clone_from(&s.body.text);
        s.wb.borrow_mut().edited(s.seen[1].clone());
        let due = now + AUTOSAVE_CHECK_DELAY.as_secs_f64();
        s.save_due = Some(due);
        tx.wake_at(due);
        changed = true;
    }
    if s.save_due.is_some_and(|due| now >= due) {
        s.save_due = None;
        changed |= s.wb.borrow_mut().tick();
    }
    changed
}

fn on_key(s: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if matches!(event.key, Key::Escape) {
        s.change(|wb| {
            wb.dismiss_top();
            wb.escape_seen();
        });
        return true;
    }
    if event.mods.alt || event.mods.logo {
        return false;
    }
    let key = match &event.key {
        Key::Command(c) => Some(*c),
        Key::Enter => Some('\n'),
        Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
        _ => None,
    };
    match key.and_then(|c| action_for(c, event.mods.ctrl, event.mods.shift)) {
        Some(action) => {
            s.act(action);
            true
        }
        None => false,
    }
}

fn kit(dark: bool) -> &'static Kit {
    static LIGHT: OnceLock<Kit> = OnceLock::new();
    static DARK: OnceLock<Kit> = OnceLock::new();
    let seed = |bg: &str, fg: &str| {
        // Invariant: every argument is one of the `#rrggbb` literals below, which always parse.
        let c = |v: &str| rune::color::hex(v).expect("#rrggbb literal");
        PaletteSeed { bg: c(bg), fg: c(fg), accent: c("#0f6cbd") }
    };
    if dark {
        DARK.get_or_init(|| fluent_type(Kit::from_palette(seed("#202020", "#ffffff"))))
    } else {
        LIGHT.get_or_init(|| fluent_type(Kit::from_palette(seed("#f3f3f3", "#1b1b1b"))))
    }
}

/// WinUI 3 type ramp for the kit's controls: Body 14 for labels, switches, checkboxes and buttons,
/// Caption 12 for small text. The kit's own 11 to 13 point sizes read too small beside the other
/// contenders (user report, 17 Dec).
fn fluent_type(mut kit: Kit) -> Kit {
    let body = pulsebench_fluent::tokens::TEXT_BODY;
    let caption = pulsebench_fluent::tokens::TEXT_CAPTION;
    let ty = &mut kit.ty;
    for (slot, size, weight) in [
        (&mut ty.ui, body, 400.0),
        (&mut ty.ui_medium, body, 500.0),
        (&mut ty.ui_compact, body, 400.0),
        (&mut ty.body, body, 400.0),
        (&mut ty.body_medium, body, 500.0),
        (&mut ty.text_small, body, 400.0),
        (&mut ty.text_small_medium, body, 500.0),
        (&mut ty.small, caption, 400.0),
        (&mut ty.small_medium, caption, 500.0),
        (&mut ty.text_xsmall, caption, 400.0),
        (&mut ty.text_xsmall_medium, caption, 500.0),
    ] {
        *slot = TextStyle::new(size, weight);
    }
    kit
}

fn style(wb: &Workbench, base: f32, weight: f32) -> TextStyle {
    TextStyle::new(wb.text_size(base), weight)
}

fn button(label: impl Into<String>, k: &Kit, press: impl Fn(&mut State) + 'static) -> El {
    Button::new(label).variant(ButtonVariant::Outline).on_press(press).build(k)
}

thread_local! {
    /// The navigation icons, validated and parsed once from the shared Fluent System Icons SVGs.
    static NAV_ICONS: Vec<Option<rune::OwnedIcon>> = pulsebench_fluent::Icon::PAGES
        .iter()
        .map(|icon| rune::OwnedIcon::from_restricted_svg(icon.file_stem(), icon.svg(false)).ok())
        .collect();
}

/// The cached Fluent icon for a page; `None` if Rune's SVG check rejected it (the label then stands alone).
fn nav_icon(page: Page) -> Option<rune::OwnedIcon> {
    NAV_ICONS.with(|icons| icons.get(page as usize).cloned().flatten())
}

/// Rune's own backdrop for the starting material; later changes go through `pulsebench_material`.
fn rune_backdrop(material: pulsebench_material::WindowMaterial) -> rune::WindowBackdrop {
    use pulsebench_material::WindowMaterial;
    match material {
        WindowMaterial::Solid => rune::WindowBackdrop::None,
        WindowMaterial::Mica => rune::WindowBackdrop::Mica,
        WindowMaterial::MicaAlt => rune::WindowBackdrop::MicaAlt,
        WindowMaterial::Acrylic => rune::WindowBackdrop::Acrylic,
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let wb = s.wb.borrow();
    let k = kit(wb.dark);
    let t = tok::theme(wb.dark);
    let nav = Page::ALL.map(|page| {
        let variant = if page == wb.page { ButtonVariant::Contrast } else { ButtonVariant::Ghost };
        let button = Button::new(page.label()).variant(variant).on_press(move |s: &mut State| s.act(Action::Show(page))).build(k);
        match nav_icon(page) {
            Some(glyph) => row().gap(4.0).child(rune::icon(glyph, 16.0).color(t.text)).child(button),
            None => button,
        }
    });
    let body = match wb.page {
        Page::Notes => notes(s, &wb, k, t),
        Page::Tasks => tasks(s, &wb, k),
        Page::Data => data_lab(s, &wb, k, t),
        Page::Settings => settings(&wb, k, t),
        Page::Controls => controls(s, &wb, k, t),
    };
    let status = text(wb.status.clone()).font(style(&wb, 12.0, 400.0)).color(t.text_secondary).px(12.0).py(6.0);
    // Over a backdrop the root is clear (the window is a transparent DirectComposition surface), so the
    // system material is the window's surface; rows below are clear when unselected for the same reason.
    let root = if wb.mica { rune::Color::TRANSPARENT } else { t.bg };
    col()
        .w_full()
        .h_full()
        .fill(root)
        .child(row().gap(6.0).px(10.0).py(8.0).children(nav))
        .child(col().grow(1.0).min_h(0.0).px(10.0).gap(wb.spacing()).child(body))
        .child(status)
}

fn notes(s: &State, wb: &Workbench, k: &Kit, t: Theme) -> El {
    let search = TextInput::new(&s.search).placeholder("Search notes").on_edit(|s: &mut State| &mut s.search).build(k);
    let list = col()
        .key("note-rows")
        .growth(GrowthSpec::default())
        .virtual_rows_key_with(wb.heads.len(), LIST_ROW_HEIGHT, note_key, note_row)
        .virtual_rows_version(s.version);
    let sidebar = col()
        .w(300.0)
        .gap(8.0)
        .child(row().gap(6.0).child(search.grow(1.0)).child(button("New", k, |s| s.act(Action::NewNote))))
        .child(col().scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).child(list));
    let editor = match &wb.current {
        Some(_) => note_editor(s, wb, k, t),
        None => text("Select a note or start a new one.").font(style(wb, 13.0, 400.0)).color(t.text_secondary),
    };
    row().grow(1.0).min_h(0.0).gap(12.0).child(sidebar).child(col().grow(1.0).min_h(0.0).gap(8.0).child(editor))
}

fn note_key(s: &State, i: usize, emit: &mut dyn FnMut(&str)) {
    match s.wb.borrow().heads.get(i) {
        Some(head) => emit(&head.id),
        None => emit("missing"),
    }
}

fn note_row(s: &State, i: usize) -> El {
    let wb = s.wb.borrow();
    let Some(head) = wb.heads.get(i) else { return el() };
    let t = tok::theme(wb.dark);
    let open = wb.current.as_ref().is_some_and(|c| c.id == head.id);
    let id = head.id.clone();
    row()
        .h(LIST_ROW_HEIGHT)
        .px(10.0)
        .center_y()
        .radius(6.0)
        .fill(if open { t.press } else { rune::Color::TRANSPARENT })
        .hover(t.hover)
        .focusable(true)
        .role("button")
        .label(head.title.clone())
        .on_press(move |s: &mut State| s.open(&id))
        .child(text(head.title.clone()).font(style(&wb, 13.0, 400.0)).color(t.text))
}

fn note_editor(s: &State, wb: &Workbench, k: &Kit, t: Theme) -> El {
    let title = TextInput::new(&s.title).placeholder("Note title").on_edit(|s: &mut State| &mut s.title).build(k);
    let rename = button("Save title", k, |s| {
        let title = s.title.text.clone();
        s.change(|wb| wb.rename_current(&title));
    });
    let archive = Button::new("Archive")
        .variant(ButtonVariant::Danger)
        .on_press(|s: &mut State| s.change(Workbench::archive_current))
        .build(k);
    let source = TextArea::new(&s.body).placeholder("Markdown source").on_edit(|s: &mut State| &mut s.body).build(k);
    let mut panes = row().grow(1.0).min_h(0.0).gap(12.0).child(col().grow(1.0).min_h(0.0).child(source.grow(1.0)));
    if wb.show_preview {
        let preview = text(pulsebench_core::markdown::plain_document(&s.body.text))
            .font(style(wb, 13.0, 400.0))
            .color(t.text)
            .wrap();
        panes = panes.child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(preview));
    }
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(row().gap(6.0).center_y().child(title.grow(1.0)).child(rename).child(archive))
        .child(panes)
}

fn tasks(s: &State, wb: &Workbench, k: &Kit) -> El {
    let filters = TaskFilter::ALL.map(|filter| {
        let variant = if filter == wb.task_filter { ButtonVariant::Contrast } else { ButtonVariant::Ghost };
        Button::new(filter.label())
            .variant(variant)
            .on_press(move |s: &mut State| s.change(|wb| wb.set_task_filter(filter)))
            .build(k)
    });
    let list = col()
        .key("task-rows")
        .growth(GrowthSpec::default())
        .virtual_rows_key_with(s.task_order.len(), TASK_ROW_HEIGHT, task_key, task_row)
        .virtual_rows_version(s.version);
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(row().gap(6.0).children(filters).child(button("Complete visible", k, |s| s.act(Action::CompleteVisible))))
        .child(col().scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).child(list))
}

fn task_key(s: &State, i: usize, emit: &mut dyn FnMut(&str)) {
    let wb = s.wb.borrow();
    match s.task_order.get(i).and_then(|&index| wb.tasks.get(index)) {
        Some(task) => emit(&task.id),
        None => emit("missing"),
    }
}

fn task_row(s: &State, position: usize) -> El {
    let wb = s.wb.borrow();
    let Some(&index) = s.task_order.get(position) else { return el() };
    let Some(task) = wb.tasks.get(index) else { return el() };
    let k = kit(wb.dark);
    let t = tok::theme(wb.dark);
    let detail = format!(
        "{} · {} · {:?}{}",
        task.priority.label(),
        Workbench::due_label(task),
        task.status,
        if task.reminder_day.is_some() { " · reminder" } else { "" }
    );
    let check = Checkbox::new(task.status == Status::Done)
        .label(task.title.clone())
        .on_toggle(move |s: &mut State| s.change(|wb| wb.toggle_task(index)))
        .build(k);
    row()
        .h(TASK_ROW_HEIGHT)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .fill(if wb.selected_task == position { t.press } else { rune::Color::TRANSPARENT })
        .child(check.grow(1.0))
        .child(text(detail).font(style(&wb, 12.0, 400.0)).color(t.text_secondary))
        .child(button("Priority", k, move |s| s.change(|wb| wb.cycle_priority(index))))
        .child(button("− day", k, move |s| s.change(|wb| wb.shift_due(index, -1))))
        .child(button("+ day", k, move |s| s.change(|wb| wb.shift_due(index, 1))))
}

fn data_lab(s: &State, wb: &Workbench, k: &Kit, t: Theme) -> El {
    let filter = TextInput::new(&s.filter).placeholder("Filter rows").on_edit(|s: &mut State| &mut s.filter).build(k);
    let totals = wb
        .category_totals()
        .into_iter()
        .map(|(name, cents)| format!("{name}: {}", money(cents)))
        .collect::<Vec<_>>()
        .join("   ");
    let (sorted, ascending) = wb.sort();
    let header = SortKey::ALL.map(|key| {
        let arrow = if key != sorted { "" } else if ascending { " ↑" } else { " ↓" };
        Button::new(format!("{}{arrow}", key.label()))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| s.change(|wb| wb.sort_rows(key)))
            .build(k)
    });
    let list = col()
        .key("data-rows")
        .growth(GrowthSpec::default())
        .virtual_rows_key_with(wb.row_order.len(), wb.row_height(), data_key, data_row)
        .virtual_rows_version(s.version);
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(filter)
        .child(text(totals).font(style(wb, 12.0, 400.0)).color(t.text_secondary))
        .child(row().gap(4.0).children(header))
        .child(col().scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).child(list))
}

fn data_key(s: &State, i: usize, emit: &mut dyn FnMut(&str)) {
    let id = s.wb.borrow().row_at(i).map_or(u32::MAX, |r| r.id);
    let mut buf = [0u8; 10];
    emit(digits(id, &mut buf));
}

/// Formats `n` into `buf` without allocating, for per-row keys.
fn digits(mut n: u32, buf: &mut [u8; 10]) -> &str {
    let mut start = buf.len();
    loop {
        start -= 1;
        buf[start] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[start..]).unwrap_or("0")
}

fn data_row(s: &State, i: usize) -> El {
    let wb = s.wb.borrow();
    let Some(r) = wb.row_at(i) else { return el() };
    let t = tok::theme(wb.dark);
    let font = style(&wb, 12.0, 400.0);
    let cell = |value: String, width: f32| text(value).font(font).color(t.text).w(width);
    row()
        .h(wb.row_height())
        .px(10.0)
        .gap(8.0)
        .center_y()
        .fill(if i % 2 == 0 { rune::Color::TRANSPARENT } else { t.card })
        .child(cell(r.id.to_string(), 60.0))
        .child(cell(r.name.clone(), 240.0))
        .child(cell(r.category.clone(), 110.0))
        .child(cell(r.region.clone(), 90.0))
        .child(cell(money(r.amount_cents), 120.0))
        .child(cell(r.quantity.to_string(), 60.0))
        .child(cell(score(r.score_milli), 70.0))
}

type Toggle = (&'static str, fn(&Workbench) -> bool, fn(&mut Workbench, bool));

fn settings(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let options: [Toggle; 8] = [
        ("Dark theme", |w| w.dark, Workbench::set_dark),
        ("Compact density", |w| w.compact, Workbench::set_compact),
        ("Animations", |w| w.animations, Workbench::set_animations),
        ("Mica", |w| chosen_material(w) == WindowMaterial::Mica, |w, on| set_kind(w, on, WindowMaterial::Mica)),
        ("Mica Alt", |w| chosen_material(w) == WindowMaterial::MicaAlt, |w, on| set_kind(w, on, WindowMaterial::MicaAlt)),
        ("Acrylic", |w| chosen_material(w) == WindowMaterial::Acrylic, |w, on| set_kind(w, on, WindowMaterial::Acrylic)),
        ("Minimise to tray", |w| w.minimise_to_tray, Workbench::set_minimise_to_tray),
        ("Preview beside editor", |w| w.show_preview, Workbench::set_show_preview),
    ];
    let switches = options.map(|(label, get, set)| {
        Switch::new(get(wb))
            .label(label)
            .on_toggle(move |s: &mut State| {
                s.change(|w| set(w, !get(w)));
                if matches!(label, "Dark theme" | "Mica" | "Mica Alt" | "Acrylic") {
                    s.material();
                }
            })
            .build(k)
    });
    let scales = FONT_SCALES.map(|scale| {
        let variant = if scale == wb.font_scale { ButtonVariant::Contrast } else { ButtonVariant::Ghost };
        Button::new(format!("{scale}%"))
            .variant(variant)
            .on_press(move |s: &mut State| s.change(|w| w.set_font_scale(scale)))
            .build(k)
    });
    let sizes = row().gap(6.0).center_y().child(text("Text size").font(style(wb, 14.0, 500.0)).color(t.text)).children(scales);
    col()
        .gap(12.0)
        .children(switches)
        .child(sizes)
        .child(text(help_line()).font(style(wb, 14.0, 400.0)).color(t.text_secondary).wrap())
}

/// A titled Fluent card (layer fill, 8 point radius) holding one group of gallery controls.
fn card(title: &str, wb: &Workbench, t: Theme, body: El) -> El {
    col()
        .gap(10.0)
        .px(16.0)
        .py(14.0)
        .radius(8.0)
        .fill(t.card)
        .child(text(title).font(style(wb, 16.0, 600.0)).color(t.text))
        .child(body)
}

/// Body text in the theme colour.
fn body_text(value: impl Into<String>, wb: &Workbench, t: Theme) -> El {
    text(value.into()).font(style(wb, 14.0, 400.0)).color(t.text)
}

/// The Controls page: the shared gallery as WinUI-style cards, every control a kit widget.
fn controls(s: &State, wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    col()
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .grow(1.0)
        .min_h(0.0)
        .child(text("Controls").font(style(wb, 24.0, 600.0)).color(t.text))
        .child(row().gap(12.0).wrap().child(gallery_buttons(wb, k, t)).child(gallery_toggles(wb, k, t)))
        .child(row().gap(12.0).wrap().child(gallery_selection(wb, k, t)).child(gallery_values(wb, k, t)))
        .child(row().gap(12.0).wrap().child(gallery_text(s, wb, k, t)).child(gallery_navigation(wb, k, t)))
        .child(gallery_overlays(wb, k, t))
        .child(text(g.summary()).font(style(wb, 12.0, 400.0)).color(t.text_secondary).wrap())
}

fn gallery_buttons(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let press = Button::new(format!("Pressed {} times", g.clicks))
        .variant(ButtonVariant::Contrast)
        .on_press(|s: &mut State| s.change(|w| w.gallery.clicks += 1))
        .build(k);
    let toolbar = SegmentedControl::new(&TOOLBAR[..], g.tool)
        .label("Toolbar")
        .on_pick(|s: &mut State, i: usize, _: &mut Tx| s.change(|w| w.gallery.tool = Some(i)))
        .build(k);
    let body = col().gap(10.0).child(row().gap(8.0).child(press).child(button("Outline", k, |_| {}))).child(toolbar);
    card("Buttons", wb, t, body)
}

fn gallery_toggles(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let switch = Switch::new(g.switch_on)
        .label(if g.switch_on { "On" } else { "Off" })
        .on_toggle(|s: &mut State| s.change(|w| w.gallery.switch_on = !w.gallery.switch_on))
        .build(k);
    let check = Checkbox::new(g.checked)
        .label("Remember this choice")
        .on_toggle(|s: &mut State| s.change(|w| w.gallery.checked = !w.gallery.checked))
        .build(k);
    card("Toggle switch and check box", wb, t, col().gap(10.0).child(switch).child(check))
}

fn gallery_selection(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let mut radios = RadioGroup::new().label("View").horizontal();
    for (i, name) in RADIOS.iter().enumerate() {
        let item = RadioItem::new(*name, g.radio == i).on_select(move |s: &mut State| s.change(|w| w.gallery.radio = i));
        radios = radios.item(item);
    }
    let choice = SegmentedControl::new(&CHOICES[..], Some(g.choice))
        .label("Priority")
        .on_pick(|s: &mut State, i: usize, _: &mut Tx| s.change(|w| w.gallery.choice = i))
        .build(k);
    card("Radio buttons and selector", wb, t, col().gap(10.0).child(radios.build(k)).child(choice))
}

fn gallery_values(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let slider = Slider::new("gallery-slider", g.slider as f32)
        .range(0.0..=SLIDER_MAX as f32)
        .label("Volume")
        .value_text(g.slider.to_string())
        .on_change(|s: &mut State, value: f32, _: bool| s.change(|w| w.gallery.slider = value.round() as i32))
        .build(k);
    let (low, high) = NUMBER_RANGE;
    let number = row()
        .gap(8.0)
        .center_y()
        .child(button("−", k, move |s| s.change(|w| w.gallery.number = (w.gallery.number - 1).clamp(low, high))))
        .child(body_text(g.number.to_string(), wb, t))
        .child(button("+", k, move |s| s.change(|w| w.gallery.number = (w.gallery.number + 1).clamp(low, high))));
    let date = row()
        .gap(8.0)
        .center_y()
        .child(button("◀", k, |s| s.change(|w| w.gallery.date_day -= 1)))
        .child(body_text(g.date_label(), wb, t))
        .child(button("▶", k, |s| s.change(|w| w.gallery.date_day += 1)));
    let fraction = (g.progress as f32 / 100.0).clamp(0.0, 1.0);
    let bar = el().key("progress").w(280.0 * fraction).h(4.0).radius(2.0).fill(tok::accent(0, wb.dark));
    let track = el().w(280.0).h(4.0).radius(2.0).fill(t.control_off).role("progressbar").label("Progress").child(bar);
    let progress = row()
        .gap(8.0)
        .center_y()
        .child(track)
        .child(button("+10%", k, |s| s.change(|w| w.gallery.progress = (w.gallery.progress + 10).min(100))))
        .child(button("Reset", k, |s| s.change(|w| w.gallery.progress = 0)));
    let body = col().gap(10.0).child(slider.w(280.0)).child(number).child(date).child(progress);
    card("Slider, number, date and progress", wb, t, body)
}

fn gallery_text(s: &State, wb: &Workbench, k: &Kit, t: Theme) -> El {
    let input = TextInput::new(&s.gallery_text)
        .placeholder("Type something")
        .on_edit(|s: &mut State| &mut s.gallery_text)
        .build(k);
    card("Text box", wb, t, col().gap(10.0).child(input.w(280.0)))
}

fn gallery_navigation(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let tabs = SegmentedControl::new(&TABS[..], Some(g.tab))
        .as_tabs()
        .on_pick(|s: &mut State, i: usize, _: &mut Tx| s.change(|w| w.gallery.tab = i))
        .build(k);
    let mut outline = col().gap(4.0);
    for (i, (branch, leaves)) in TREE.iter().enumerate() {
        let open = g.tree_open[i];
        let chevron = if open { "▾" } else { "▸" };
        outline = outline.child(button(format!("{chevron} {branch}"), k, move |s| s.change(|w| w.gallery.tree_open[i] = !open)));
        if open {
            for leaf in leaves.iter() {
                outline = outline.child(body_text(*leaf, wb, t).px(28.0));
            }
        }
    }
    let content = body_text(format!("{} settings", TABS[g.tab.min(TABS.len() - 1)]), wb, t);
    card("Tabs and outline", wb, t, col().gap(10.0).child(tabs).child(content).child(outline))
}

fn gallery_overlays(wb: &Workbench, k: &Kit, t: Theme) -> El {
    let g = &wb.gallery;
    let actions = row()
        .gap(8.0)
        .wrap()
        .child(button("Flyout", k, |s| s.change(|w| w.gallery.popover_open = !w.gallery.popover_open)))
        .child(button("Menu", k, |s| s.change(|w| w.gallery.menu_open = !w.gallery.menu_open)))
        .child(button("Dialog", k, |s| s.change(|w| w.gallery.modal_open = true)))
        .child(button("Notification", k, |s| s.change(|w| w.gallery.notify("Saved to the gallery"))));
    let mut body = col().gap(10.0).child(actions);
    if g.popover_open {
        body = body.child(card("Flyout", wb, t, button("Close", k, |s| s.change(|w| w.gallery.popover_open = false))));
    }
    if g.menu_open {
        let mut menu = col().gap(2.0);
        for (i, entry) in MENU.iter().enumerate() {
            menu = menu.child(button(*entry, k, move |s| {
                s.change(|w| {
                    w.gallery.menu_choice = Some(i);
                    w.gallery.menu_open = false;
                })
            }));
        }
        body = body.child(card("Menu", wb, t, menu));
    }
    if g.modal_open {
        let dialog = col()
            .gap(10.0)
            .child(body_text("A dialog: Escape or Close dismisses it.", wb, t))
            .child(button("Close", k, |s| s.change(|w| w.gallery.modal_open = false)));
        body = body.child(card("Dialog", wb, t, dialog));
    }
    if let Some(message) = &g.toast {
        let toast = row()
            .gap(8.0)
            .center_y()
            .child(body_text(message.as_str(), wb, t))
            .child(button("Dismiss", k, |s| s.change(|w| w.gallery.toast = None)));
        body = body.child(card("Notification", wb, t, toast));
    }
    card("Flyout, menu, dialog and notification", wb, t, body)
}

/// A backdrop toggle row's setter: switched on chooses its own kind, switched off chooses Solid.
fn set_kind(wb: &mut Workbench, on: bool, kind: WindowMaterial) {
    choose_material(wb, if on { kind } else { WindowMaterial::Solid });
}
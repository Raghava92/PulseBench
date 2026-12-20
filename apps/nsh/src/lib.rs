//! PulseBench Workbench, Native Shell contender (Rust-only mode).
//! Presentation only: every behaviour lives in `pulsebench_core::Workbench`.
//!
//! The Workbench lives in a thread-local on the engine thread; every change
//! bumps one `revision` signal, and each bound text or count reads it, so a
//! change updates only the views that show changed data.

use pulsebench_fluent::Icon;
use nsh_base::{button, switch, ButtonElement};
use nsh_core::element::desktop::window;
use nsh_core::element::{input, scroll, when, ElementRef, Input};
use nsh_core::prelude::*;
use pulsebench_core::app::{AUTOSAVE_DELAY, FONT_SCALES};
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::markdown::{self, Block, Marker};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::shortcut::{help_line, Action};
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use nsh_core::desktop::window::{Backdrop, WindowAttributes};
use pulsebench_core::markers;
use pulsebench_material as material;
use std::cell::{Cell, RefCell};

const CANDIDATE: &str = "nsh";
const TITLE: &str = "PulseBench Workbench (NSH)";
/// How long after a backdrop change DWM is read back for the marker.
const MATERIAL_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);
/// How many DWM read-backs (one per settle period) before Mica is reported
/// unavailable: the window applies its backdrop some frames after mounting.
const MATERIAL_TRIES: u32 = 8;

/// The crate's registry: the nsh CLI requires one at the root of an app's
/// crate, and it names the root component the runner mounts.
#[native_module("app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}
const COLUMN_WIDTHS: [f32; 7] = [60.0, 220.0, 110.0, 90.0, 110.0, 60.0, 80.0];
/// Toolkit setting holding the backdrop kind chosen while the backdrop setting is on.
const BACKDROP_KEY: &str = "nsh.backdrop";
/// The backdrop kinds offered in Settings, their stored values, NSH's material for each and the
/// `DWM_SYSTEMBACKDROP_TYPE` DWM reports back (NSH maps Window to Mica, Sidebar to Mica Alt and
/// Popover to Acrylic).
const BACKDROPS: [(&str, &str, Backdrop, i32); 3] = [
    ("Mica", "mica", Backdrop::Window, material::BACKDROP_MICA),
    ("Mica Alt", "micaalt", Backdrop::Sidebar, material::BACKDROP_MICA_ALT),
    ("Acrylic", "acrylic", Backdrop::Popover, material::BACKDROP_ACRYLIC),
];
/// Icons from the shared Fluent System Icons set, drawn as their Segoe Fluent Icons glyphs (NSH draws
/// text through DirectWrite, which resolves the Windows 11 system icon font with nothing bundled).
const ICON_FONT: &str = pulsebench_fluent::ICON_FONT;
const ICON_ADD: char = Icon::Add.glyph();
const ICON_ACCEPT: char = Icon::Checkmark.glyph();
const ICON_FLAG: char = Icon::Flag.glyph();
const ICON_BACK: char = Icon::ChevronLeft.glyph();
const ICON_FORWARD: char = Icon::ChevronRight.glyph();
const ICON_ARCHIVE: char = Icon::Archive.glyph();

/// The navigation icon for a page.
const fn page_icon(page: Page) -> Icon {
    match page {
        Page::Notes => Icon::Notes,
        Page::Tasks => Icon::Tasks,
        Page::Data => Icon::Data,
        Page::Settings => Icon::Settings,
        Page::Controls => Icon::Controls,
    }
}
thread_local! {
    static WB: RefCell<Option<Workbench>> = const { RefCell::new(None) };
    /// The window attributes' copy of the backdrop wanted (stage 5).
    static BACKDROP: Cell<Option<Signal<Backdrop>>> = const { Cell::new(None) };
    /// Index into `BACKDROPS` of the chosen kind.
    static KIND: Cell<usize> = const { Cell::new(0) };
    /// The dark-mode value last written to the window through DWM; `None` until the window exists.
    static WINDOW_DARK: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Makes the window's DWM dark mode follow the app theme. NSH sets it from `appearance: system`, so with
/// the app in light theme on a dark system the backdrop kept its dark tint under dark-on-light text.
fn sync_window_dark(force: bool) {
    let dark = with_wb(false, |wb| wb.dark);
    if !force && WINDOW_DARK.with(Cell::get) == Some(dark) {
        return;
    }
    if material::set_own_window_dark(TITLE, dark).is_ok() {
        WINDOW_DARK.with(|slot| slot.set(Some(dark)));
    }
}

/// The backdrop the settings ask for.
fn wanted_backdrop() -> Backdrop {
    if with_wb(false, |wb| wb.mica) {
        BACKDROPS[KIND.with(Cell::get)].2
    } else {
        Backdrop::None
    }
}

/// Pushes a changed backdrop to the window and reports it once applied.
fn sync_mica() {
    let Some(backdrop) = BACKDROP.with(Cell::get) else { return };
    let want = wanted_backdrop();
    if backdrop.get() != want {
        backdrop.set(want);
        set_timeout(MATERIAL_SETTLE, report_material);
    }
    sync_window_dark(false);
}

/// Saves and applies backdrop kind `index` of `BACKDROPS`.
fn choose_backdrop(revision: Signal<u64>, index: usize) {
    KIND.with(|k| k.set(index));
    act(revision, |wb| {
        wb.set_toolkit_setting(BACKDROP_KEY, BACKDROPS[index].1);
    });
}

/// Runs `f` on the Workbench; `default` when it could not be opened.
fn with_wb<R>(default: R, f: impl FnOnce(&mut Workbench) -> R) -> R {
    WB.with(|slot| match slot.try_borrow_mut() {
        Ok(mut guard) => guard.as_mut().map_or(default, f),
        Err(_) => default,
    })
}

/// A mutation followed by one revision bump, so bound views re-read.
fn act(revision: Signal<u64>, f: impl FnOnce(&mut Workbench)) {
    with_wb((), f);
    revision.update(|r| *r = r.wrapping_add(1));
    sync_mica();
}

fn on_page(revision: Signal<u64>, page: Page) -> impl Fn() -> bool + 'static {
    move || {
        revision.get();
        with_wb(Page::Notes, |wb| wb.page) == page
    }
}

/// Fluent colour tokens for the current theme. Over a backdrop the surfaces are translucent fills, so
/// the system material shows through; without one they are the opaque Windows 11 neutral ramp.
#[derive(Clone, Copy)]
struct Palette {
    root: Rgba,
    card: Rgba,
    text: Rgba,
    muted: Rgba,
    line: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    hover: Rgba,
    selected: Rgba,
    code: Rgba,
}

fn palette() -> Palette {
    let (dark, backdrop) = with_wb((false, false), |wb| (wb.dark, wb.mica));
    match (dark, backdrop) {
        (true, _) => Palette {
            root: if backdrop { rgba(0x0000_0000) } else { rgb(0x0020_2020) },
            card: if backdrop { rgba(0xffff_ff0f) } else { rgb(0x002b_2b2b) },
            text: rgb(0x00ff_ffff),
            muted: rgb(0x00c5_c5c5),
            line: rgba(0xffff_ff1a),
            accent: rgb(0x0060_cdff),
            on_accent: rgb(0x0000_0000),
            hover: rgba(0xffff_ff0f),
            selected: rgba(0xffff_ff1a),
            code: rgba(0xffff_ff12),
        },
        (false, _) => Palette {
            root: if backdrop { rgba(0x0000_0000) } else { rgb(0x00f3_f3f3) },
            card: if backdrop { rgba(0xffff_ffb3) } else { rgb(0x00ff_ffff) },
            text: rgb(0x001b_1b1b),
            muted: rgb(0x005f_5f5f),
            line: rgba(0x0000_0024),
            accent: rgb(0x0000_5fb8),
            on_accent: rgb(0x00ff_ffff),
            hover: rgba(0x0000_000a),
            selected: rgba(0x0000_0012),
            code: rgba(0x0000_000d),
        },
    }
}

/// One palette token, re-read on each revision.
fn tone(revision: Signal<u64>, pick: fn(&Palette) -> Rgba) -> impl Fn() -> Rgba + Copy + 'static {
    move || {
        revision.get();
        pick(&palette())
    }
}

/// A Segoe Fluent Icons glyph.
fn icon(glyph: char) -> Text {
    text(glyph.to_string()).font_family(ICON_FONT)
}

/// A Fluent push button: card fill and hairline border, the accent fill while `on`, dimmed while
/// hovered or pressed, and an accent border while the keyboard focus is on it.
fn styled(revision: Signal<u64>, on: impl Fn() -> bool + Copy + 'static) -> ButtonElement {
    button()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(tone(revision, |p| p.line))
        .bg(move || {
            revision.get();
            let p = palette();
            if on() { p.accent } else { p.card }
        })
        .text_color(move || {
            revision.get();
            let p = palette();
            if on() { p.on_accent } else { p.text }
        })
        .cursor_pointer()
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.72))
        .focus_visible(|s| s.border_color(rgb(0x0060_cdff)))
}

/// A full-width list row: transparent, a hover fill, the selection fill and an accent bar while
/// `selected` says so, and the keyboard focus ring.
fn list_row(revision: Signal<u64>, selected: impl Fn() -> bool + Copy + 'static) -> ButtonElement {
    button()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .bg(move || {
            revision.get();
            if selected() { palette().selected } else { rgba(0x0000_0000) }
        })
        .hover(|s| s.opacity(0.85))
        .focus_visible(|s| s.border_1().border_color(rgb(0x0060_cdff)))
        .child(
            view()
                .w(px(3.0))
                .h(px(16.0))
                .rounded(px(2.0))
                .flex_shrink_0()
                .bg(move || {
                    revision.get();
                    if selected() { palette().accent } else { rgba(0x0000_0000) }
                }),
        )
}

fn nav(revision: Signal<u64>) -> impl IntoElement {
    let mut column = view()
        .w(px(200.0))
        .flex_shrink_0()
        .p(px(12.0))
        .gap(px(4.0))
        .child(
            text("PulseBench")
                .text_size(scaled(revision, 20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .pb(px(8.0)),
        );
    for page in Page::ALL {
        let current = move || {
            revision.get();
            with_wb(Page::Notes, |wb| wb.page) == page
        };
        column = column.child(
            list_row(revision, current)
                .accessibility_label(Some(page.label().into()))
                .on_press(move || act(revision, |wb| wb.show(page)))
                .child(icon(page_icon(page).glyph()))
                .child(text(page.label())),
        );
    }
    column
        .child(view().flex_1())
        .child(
            text(move || {
                revision.get();
                with_wb(String::new(), |wb| wb.status.clone())
            })
            .text_color(tone(revision, |p| p.muted))
            .text_size(scaled(revision, 11.0)),
        )
        .child(text(help_line()).text_color(tone(revision, |p| p.muted)).text_size(scaled(revision, 10.0)))
}

fn field() -> Input {
    input()
        .rounded(px(4.0))
        .border_1()
        .border_color(rgba(0x8080_8066))
        .px(px(10.0))
        .py(px(6.0))
        .focus(|s| s.border_color(rgb(0x0060_cdff)))
}

/// Inline markdown flattened to its text (emphasis is not drawn by plain texts).
fn spans_text(spans: &[markdown::Inline]) -> String {
    markdown::plain(spans)
}

/// One markdown block as elements: headings by level, lists with indent and marker, code in a
/// monospaced tinted box, tables as aligned rows and rules as hairlines.
fn block_element(revision: Signal<u64>, block: Block) -> AnyElement {
    match block {
        Block::Heading { level, spans } => {
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                3 => 18.0,
                _ => 15.0,
            };
            text(spans_text(&spans))
                .text_size(scaled(revision, size))
                .font_weight(FontWeight::SEMIBOLD)
                .pt(px(6.0))
                .into_element()
        }
        Block::Paragraph(spans) => text(spans_text(&spans)).into_element(),
        Block::ListItem { depth, marker, spans } => {
            let bullet = match marker {
                Marker::Bullet => "•".to_string(),
                Marker::Number(n) => format!("{n}."),
                Marker::Check(true) => "\u{E73A}".to_string(),
                Marker::Check(false) => "\u{E739}".to_string(),
            };
            let glyph = text(bullet).w(px(22.0)).flex_shrink_0();
            let glyph = if matches!(marker, Marker::Check(_)) { glyph.font_family(ICON_FONT) } else { glyph };
            view()
                .flex_row()
                .pl(px(16.0 * f32::from(depth)))
                .child(glyph)
                .child(text(spans_text(&spans)).flex_1())
                .into_element()
        }
        Block::Code { text: code, .. } => view()
            .p(px(10.0))
            .rounded(px(4.0))
            .bg(tone(revision, |p| p.code))
            .child(text(code).font_family("Cascadia Mono"))
            .into_element(),
        Block::Table { header, rows } => {
            let row = |cells: Vec<String>, bold: bool| {
                cells.into_iter().fold(view().flex_row().py(px(4.0)).border_b_1().border_color(tone(revision, |p| p.line)), |r, c| {
                    let cell = text(c).w(px(140.0)).px(px(6.0)).number_of_lines(1);
                    r.child(if bold { cell.font_weight(FontWeight::SEMIBOLD) } else { cell })
                })
            };
            rows.into_iter()
                .fold(view().child(row(header, true)), |table, cells| table.child(row(cells, false)))
                .into_element()
        }
        Block::Rule => view().h(px(1.0)).bg(tone(revision, |p| p.line)).into_element(),
    }
}

/// The rendered preview: structured blocks, scrolling inside its own clipped viewport.
fn preview(revision: Signal<u64>, body: Signal<String>) -> impl IntoElement {
    scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).overflow_hidden().rounded(px(4.0)).bg(tone(revision, |p| p.card)).child(
        view().p(px(12.0)).gap(px(8.0)).child(dynamic(move || {
            let source = body.get();
            markdown::parse(&source).into_iter().map(|b| block_element(revision, b)).collect::<Vec<_>>()
        })),
    )
}

/// The open note's editor state, owned by the shell so that a keyboard
/// shortcut can fill and focus the editor from outside the Notes page.
#[derive(Clone, Copy)]
struct NoteState {
    body: Signal<String>,
    title: Signal<String>,
    editor: ElementRef,
}

fn note_row(revision: Signal<u64>, at: Position, load: impl Fn(Option<String>) + Copy + 'static) -> impl IntoElement {
    let selected = move || {
        with_wb(false, |wb| {
            let id = wb.heads.get(at.index()).map(|h| h.id.as_str());
            id.is_some() && wb.current.as_ref().map(|c| c.id.as_str()) == id
        })
    };
    let field_of = move |folder: bool| {
        text(move || {
            revision.get();
            with_wb(String::new(), |wb| {
                wb.heads.get(at.index()).map(|h| if folder { h.folder.clone() } else { h.title.clone() }).unwrap_or_default()
            })
        })
        .number_of_lines(1)
    };
    list_row(revision, selected)
        .on_press(move || {
            let id = with_wb(None, |wb| wb.heads.get(at.index()).map(|h| h.id.clone()));
            if let Some(id) = id {
                load(with_wb(None, |wb| wb.open_note(&id)));
                revision.update(|r| *r = r.wrapping_add(1));
            }
        })
        .child(field_of(false).flex_1())
        .child(field_of(true).text_color(tone(revision, |p| p.muted)).text_size(scaled(revision, 12.0)))
}

/// The note body editor: clipped to its own box, autosaving after the quiet period.
fn note_editor(revision: Signal<u64>, body: Signal<String>, editor_ref: ElementRef) -> Input {
    field()
        .element_ref(&editor_ref)
        .multiline(true)
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .overflow_hidden()
        .value(move || body.get())
        .on_change(move |t: &str| {
            body.set(t.to_owned());
            with_wb((), |wb| wb.edited(t.to_owned()));
            // Each edit schedules one check; the core writes only once the
            // quiet period after the last edit has passed.
            set_timeout(AUTOSAVE_DELAY, move || {
                act(revision, |wb| {
                    wb.tick();
                });
            });
        })
}

fn notes(revision: Signal<u64>, state: NoteState) -> impl IntoElement {
    let NoteState { body, title, editor: editor_ref } = state;
    let load = move |text: Option<String>| {
        if let Some(text) = text {
            body.set(text);
            title.set(with_wb(String::new(), |wb| {
                wb.current.as_ref().map(|h| h.title.clone()).unwrap_or_default()
            }));
        }
    };
    let rows = list(
        move || {
            revision.get();
            with_wb(0, |wb| wb.heads.len())
        },
        move |at| note_row(revision, at, load),
    )
    .estimated_item_size(px(36.0))
    .flex_1()
    .min_h(px(0.0));

    let left = view()
        .w(px(300.0))
        .flex_shrink_0()
        .min_h(px(0.0))
        .gap(px(6.0))
        .child(
            styled(revision, || true)
                .on_press(move || {
                    load(with_wb(None, Workbench::new_note));
                    revision.update(|r| *r = r.wrapping_add(1));
                })
                .child(icon(ICON_ADD))
                .child(text("New note")),
        )
        .child(rows);

    let bar = view()
        .flex_row()
        .flex_shrink_0()
        .gap(px(8.0))
        .child(
            field()
                .flex_1()
                .value(move || title.get())
                .on_change(move |t: &str| title.set(t.to_owned()))
                .on_submit(move |t: &str| act(revision, |wb| wb.rename_current(t))),
        )
        .child(
            styled(revision, || false)
                .on_press(move || act(revision, Workbench::archive_current))
                .child(icon(ICON_ARCHIVE))
                .child(text("Archive")),
        );

    let editor = note_editor(revision, body, editor_ref);

    let right = view()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .gap(px(6.0))
        .child(bar)
        .child(
            view()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(8.0))
                .child(editor)
                .child(when(
                    move || {
                        revision.get();
                        with_wb(true, |wb| wb.show_preview)
                    },
                    move || preview(revision, body),
                )),
        );

    view().flex_row().flex_1().min_h(px(0.0)).gap(px(12.0)).child(left).child(right)
}

fn task_row(revision: Signal<u64>, at: Position) -> impl IntoElement {
    let task_at = move || with_wb(None, |wb| wb.visible_task_at(at.index()));
    let selected = move || task_at().is_some_and(|i| with_wb(false, |wb| wb.selected_index() == Some(i)));
    let small = move |glyph: char, label: &'static str, f: fn(&mut Workbench, usize)| {
        styled(revision, || false)
            .px(px(8.0))
            .accessibility_label(Some(label.into()))
            .on_press(move || {
                if let Some(index) = task_at() {
                    act(revision, |wb| f(wb, index));
                }
            })
            .child(icon(glyph))
    };
    let label = move |f: fn(&Workbench, usize) -> String| {
        text(move || {
            revision.get();
            task_at().map_or(String::new(), |i| with_wb(String::new(), |wb| f(wb, i)))
        })
        .number_of_lines(1)
    };
    list_row(revision, selected)
        .child(small(ICON_ACCEPT, "Toggle done", |wb, i| wb.toggle_task(i)))
        .child(small(ICON_FLAG, "Cycle priority", |wb, i| wb.cycle_priority(i)))
        .child(small(ICON_BACK, "Due one day earlier", |wb, i| wb.shift_due(i, -1)))
        .child(small(ICON_FORWARD, "Due one day later", |wb, i| wb.shift_due(i, 1)))
        .child(label(|wb, i| {
            let t = &wb.tasks[i];
            let done = if t.status == Status::Done { "Done · " } else { "" };
            format!("{done}{}", t.title)
        })
        .flex_1())
        .child(label(|wb, i| wb.tasks[i].priority.label().to_string()).w(px(80.0)))
        .child(label(|wb, i| Workbench::due_label(&wb.tasks[i])).w(px(110.0)))
}

fn tasks(revision: Signal<u64>) -> impl IntoElement {
    let mut filters = view().flex_row().flex_shrink_0().gap(px(6.0));
    for filter in TaskFilter::ALL {
        let on = move || {
            revision.get();
            with_wb(TaskFilter::All, |wb| wb.task_filter) == filter
        };
        filters = filters.child(
            styled(revision, on)
                .on_press(move || act(revision, |wb| wb.set_task_filter(filter)))
                .child(text(filter.label())),
        );
    }
    filters = filters.child(
        styled(revision, || false)
            .on_press(move || act(revision, Workbench::complete_visible))
            .child(icon(ICON_ACCEPT))
            .child(text("Complete visible")),
    );
    let rows = list(
        move || {
            revision.get();
            with_wb(0, |wb| wb.visible_task_count())
        },
        move |at| task_row(revision, at),
    )
    .estimated_item_size(px(40.0))
    .flex_1()
    .min_h(px(0.0));
    view().flex_1().min_h(px(0.0)).gap(px(8.0)).child(filters).child(rows)
}

fn data_cell(revision: Signal<u64>, at: Position, column: usize, width: f32) -> impl IntoElement {
    let cell = text(move || {
        revision.get();
        with_wb(String::new(), |wb| {
            wb.row_at(at.index()).map_or(String::new(), |r| match column {
                0 => r.id.to_string(),
                1 => r.name.clone(),
                2 => r.category.clone(),
                3 => r.region.clone(),
                4 => money(r.amount_cents),
                5 => r.quantity.to_string(),
                _ => score(r.score_milli),
            })
        })
    })
    .w(px(width))
    .px(px(6.0))
    .flex_shrink_0()
    .number_of_lines(1);
    if column >= 4 { cell.text_right() } else { cell }
}

fn data(revision: Signal<u64>) -> impl IntoElement {
    let filter = signal(String::new());
    let mut header = view().flex_row().flex_shrink_0().border_b_1().border_color(tone(revision, |p| p.line));
    for (key, width) in SortKey::ALL.into_iter().zip(COLUMN_WIDTHS) {
        let on = move || {
            revision.get();
            with_wb(SortKey::Id, |wb| wb.sort().0) == key
        };
        header = header.child(
            list_row(revision, on)
                .w(px(width))
                .flex_shrink_0()
                .on_press(move || act(revision, |wb| wb.sort_rows(key)))
                .child(text(move || {
                    revision.get();
                    let (current, descending) = with_wb((SortKey::Id, false), |wb| wb.sort());
                    let arrow = match (key == current, descending) {
                        (true, false) => " ▲",
                        (true, true) => " ▼",
                        (false, _) => "",
                    };
                    format!("{}{arrow}", key.label())
                })
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)),
        );
    }
    let rows = list(
        move || {
            revision.get();
            with_wb(0, |wb| wb.row_order.len())
        },
        move |at| {
            let mut line = view().flex_row().py(px(4.0)).pl(px(11.0));
            for (column, width) in COLUMN_WIDTHS.into_iter().enumerate() {
                line = line.child(data_cell(revision, at, column, width));
            }
            line
        },
    )
    .estimated_item_size(px(28.0))
    .flex_1()
    .min_h(px(0.0));

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(8.0))
        .child(
            field()
                .w(px(300.0))
                .flex_shrink_0()
                .placeholder("Filter rows")
                .value(move || filter.get())
                .on_change(move |t: &str| {
                    filter.set(t.to_owned());
                    act(revision, |wb| wb.filter_rows(t));
                }),
        )
        .child(
            text(move || {
                revision.get();
                with_wb(String::new(), |wb| {
                    wb.category_totals()
                        .into_iter()
                        .map(|(name, sum)| format!("{name}: {}", money(sum)))
                        .collect::<Vec<_>>()
                        .join("    ")
                })
            })
            .text_color(tone(revision, |p| p.muted))
            .flex_shrink_0(),
        )
        .child(header)
        .child(rows)
}

/// A button whose label re-reads the Workbench on every revision.
fn live_button(
    revision: Signal<u64>,
    label: impl Fn(&mut Workbench) -> String + 'static,
    press: impl Fn(&mut Workbench) + Copy + 'static,
) -> impl IntoElement {
    styled(revision, || false).on_press(move || act(revision, press)).child(text(move || {
        revision.get();
        with_wb(String::new(), &label)
    }))
}

/// A two-state setting drawn as nsh/base's Switch with its label.
fn toggle(
    revision: Signal<u64>,
    name: &'static str,
    read: fn(&Workbench) -> bool,
    write: fn(&mut Workbench, bool),
) -> impl IntoElement {
    switch()
        .checked(move || {
            revision.get();
            with_wb(false, |wb| read(wb))
        })
        .on_change(move |checked: &bool| {
            let on = *checked;
            act(revision, |wb| write(wb, on));
        })
        .accessibility_label(Some(name.into()))
        .track_class(Some("h-5 w-10 rounded-full bg-zinc-500 checked:bg-sky-500 transition-colors".into()))
        .thumb_class(Some("m-0.5 h-4 w-4 rounded-full bg-white checked:translate-x-5 transition-transform".into()))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(text(name))
}

fn heading(revision: Signal<u64>, label: &'static str) -> impl IntoElement {
    text(label).text_size(scaled(revision, 18.0)).font_weight(FontWeight::SEMIBOLD)
}

fn settings(revision: Signal<u64>) -> impl IntoElement {
    let mut scales = view().flex_row().items_center().gap(px(6.0)).child(text("Font scale").w(px(120.0)));
    for scale in FONT_SCALES {
        let on = move || {
            revision.get();
            with_wb(100, |wb| wb.font_scale) == scale
        };
        scales = scales.child(
            styled(revision, on)
                .on_press(move || act(revision, |wb| wb.set_font_scale(scale)))
                .child(text(format!("{scale}%"))),
        );
    }
    let mut kinds = view().flex_row().items_center().gap(px(6.0)).pl(px(50.0));
    for (index, (name, ..)) in BACKDROPS.into_iter().enumerate() {
        let on = move || {
            revision.get();
            with_wb(false, |wb| wb.mica) && KIND.with(Cell::get) == index
        };
        kinds = kinds.child(styled(revision, on).on_press(move || choose_backdrop(revision, index)).child(text(name)));
    }
    scroll().flex_1().min_h(px(0.0)).child(
        view()
            .gap(spaced(revision, 12.0))
            .p(spaced(revision, 16.0))
            .child(heading(revision, "Appearance"))
            .child(toggle(revision, "Dark theme", |wb| wb.dark, Workbench::set_dark))
            .child(toggle(revision, "Compact density", |wb| wb.compact, Workbench::set_compact))
            .child(scales)
            .child(toggle(revision, "Animations", |wb| wb.animations, Workbench::set_animations))
            .child(toggle(revision, "Window backdrop", |wb| wb.mica, Workbench::set_mica))
            .child(kinds)
            .child(toggle(revision, "Minimise to tray", |wb| wb.minimise_to_tray, Workbench::set_minimise_to_tray))
            .child(toggle(revision, "Show preview beside the editor", |wb| wb.show_preview, Workbench::set_show_preview))
            .child(heading(revision, "Keyboard shortcuts"))
            .child(text(help_line()).text_color(tone(revision, |p| p.muted))),
    )
}


/// A gallery change followed by its clamp and one revision bump.
fn gallery_act(revision: Signal<u64>, f: impl FnOnce(&mut Gallery)) {
    act(revision, |wb| {
        f(&mut wb.gallery);
        wb.gallery.clamp();
    });
}

/// A button bound to one gallery field.
fn gallery_button(
    revision: Signal<u64>,
    label: impl Fn(&Gallery) -> String + 'static,
    press: impl Fn(&mut Gallery) + Copy + 'static,
) -> impl IntoElement {
    live_button(revision, move |wb| label(&wb.gallery), move |wb| {
        press(&mut wb.gallery);
        wb.gallery.clamp();
    })
}

fn mark(on: bool) -> &'static str {
    if on {
        "◉"
    } else {
        "○"
    }
}

fn gallery_inputs(revision: Signal<u64>) -> impl IntoElement {
    let mut radios = view().flex_row().gap(px(6.0));
    for (i, name) in gallery::RADIOS.iter().enumerate() {
        radios = radios.child(gallery_button(
            revision,
            move |g| format!("{} {name}", mark(g.radio == i)),
            move |g| g.radio = i,
        ));
    }
    let mut choices = view().flex_row().gap(px(6.0)).child(text("Choice"));
    for (i, name) in gallery::CHOICES.iter().enumerate() {
        choices = choices.child(gallery_button(
            revision,
            move |g| format!("{} {name}", mark(g.choice == i)),
            move |g| g.choice = i,
        ));
    }
    view()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .gap(px(6.0))
                .child(gallery_button(revision, |g| format!("Pressed {} times", g.clicks), |g| {
                    g.clicks = g.clicks.saturating_add(1);
                }))
                .child(gallery_button(revision, |_| "⭐".to_string(), |g| {
                    g.clicks = g.clicks.saturating_add(1);
                })),
        )
        .child(gallery_button(
            revision,
            |g| format!("Switch: {}", if g.switch_on { "on" } else { "off" }),
            |g| g.switch_on = !g.switch_on,
        ))
        .child(gallery_button(
            revision,
            |g| format!("{} Remember me", if g.checked { "☑" } else { "☐" }),
            |g| g.checked = !g.checked,
        ))
        .child(radios)
        .child(choices)
        .child(gallery_fields(revision))
}

/// A labelled − value + row over one gallery field.
fn stepper(
    revision: Signal<u64>,
    name: &'static str,
    read: fn(&Gallery) -> String,
    down: fn(&mut Gallery),
    up: fn(&mut Gallery),
) -> impl IntoElement {
    view()
        .flex_row()
        .gap(px(6.0))
        .child(text(name))
        .child(gallery_button(revision, |_| "−".to_string(), down))
        .child(text(move || {
            revision.get();
            with_wb(String::new(), |wb| read(&wb.gallery))
        }))
        .child(gallery_button(revision, |_| "+".to_string(), up))
}

/// Slider, text, number, date and progress.
fn gallery_fields(revision: Signal<u64>) -> impl IntoElement {
    view()
        .gap(px(8.0))
        .child(stepper(revision, "Slider", |g| g.slider.to_string(), |g| g.slider -= 5, |g| g.slider += 5))
        .child(
            field()
                .w(px(260.0))
                .placeholder("Type here")
                .value(move || {
                    revision.get();
                    with_wb(String::new(), |wb| wb.gallery.text.clone())
                })
                .on_change(move |t: &str| gallery_act(revision, |g| g.text = t.to_owned())),
        )
        .child(stepper(revision, "Number", |g| g.number.to_string(), |g| g.number -= 1, |g| g.number += 1))
        .child(stepper(revision, "Date", Gallery::date_label, |g| g.date_day -= 1, |g| g.date_day += 1))
        .child(text(move || {
            revision.get();
            let progress = with_wb(0, |wb| wb.gallery.progress);
            let filled = usize::try_from(progress / 5).unwrap_or(0).min(20);
            format!("Progress {progress}%  {}{}", "█".repeat(filled), "░".repeat(20 - filled))
        }))
}

/// Toolbar, tabs and the outline.
fn gallery_structure(revision: Signal<u64>) -> impl IntoElement {
    let mut toolbar = view().flex_row().gap(px(4.0));
    for (i, tool) in gallery::TOOLBAR.iter().enumerate() {
        toolbar = toolbar.child(gallery_button(
            revision,
            move |g| format!("{}{tool}", if g.tool == Some(i) { "● " } else { "" }),
            move |g| g.tool = Some(i),
        ));
    }
    let mut tabs = view().flex_row().gap(px(4.0));
    for (i, tab) in gallery::TABS.iter().enumerate() {
        tabs = tabs.child(gallery_button(
            revision,
            move |g| format!("{} {tab}", mark(g.tab == i)),
            move |g| g.tab = i,
        ));
    }
    let mut outline = view().gap(px(2.0));
    for (b, (name, leaves)) in gallery::TREE.iter().enumerate() {
        outline = outline
            .child(gallery_button(
                revision,
                move |g| format!("{} {name}", if g.tree_open.get(b) == Some(&true) { "▾" } else { "▸" }),
                move |g| {
                    if let Some(slot) = g.tree_open.get_mut(b) {
                        *slot = !*slot;
                    }
                },
            ))
            .child(when(gallery_flag(revision, move |g| g.tree_open.get(b) == Some(&true)), move || {
                text(leaves.join("\n")).pl(px(28.0))
            }));
    }
    view()
        .gap(px(8.0))
        .child(toolbar)
        .child(tabs)
        .child(text(move || {
            revision.get();
            let tab = with_wb(0, |wb| wb.gallery.tab);
            format!("{} tab content", gallery::TABS.get(tab).copied().unwrap_or_default())
        }))
        .child(outline)
}

fn gallery_flag(revision: Signal<u64>, read: impl Fn(&Gallery) -> bool + 'static) -> impl Fn() -> bool + 'static {
    move || {
        revision.get();
        with_wb(false, |wb| read(&wb.gallery))
    }
}

fn overlay_openers(revision: Signal<u64>) -> impl IntoElement {
    view()
        .flex_row()
        .gap(px(6.0))
        .child(gallery_button(revision, |_| "Popover".into(), |g| g.popover_open = !g.popover_open))
        .child(gallery_button(revision, |_| "Menu".into(), |g| g.menu_open = !g.menu_open))
        .child(gallery_button(revision, |_| "Open dialog".into(), |g| g.modal_open = true))
        .child(gallery_button(revision, |_| "Show toast".into(), |g| g.notify("Saved to Inbox")))
        .child(text(move || {
            revision.get();
            with_wb(None, |wb| wb.gallery.menu_choice)
                .and_then(|i| gallery::MENU.get(i))
                .map(|entry| format!("Menu: {entry}"))
                .unwrap_or_default()
        }))
}

/// Popover, menu, dialog and toast, drawn as panels in the page.
fn gallery_overlays(revision: Signal<u64>) -> impl IntoElement {
    view()
        .gap(px(8.0))
        .child(overlay_openers(revision))
        .child(when(gallery_flag(revision, |g| g.popover_open), move || {
            view()
                .gap(px(4.0))
                .child(text("A popover anchored to its button"))
                .child(gallery_button(revision, |_| "Close popover".into(), |g| g.popover_open = false))
        }))
        .child(when(gallery_flag(revision, |g| g.menu_open), move || {
            let mut menu = view().gap(px(2.0));
            for (i, entry) in gallery::MENU.iter().enumerate() {
                menu = menu.child(gallery_button(revision, move |_| (*entry).to_string(), move |g| {
                    g.menu_choice = Some(i);
                    g.menu_open = false;
                }));
            }
            menu
        }))
        .child(when(gallery_flag(revision, |g| g.modal_open), move || {
            view()
                .gap(px(4.0))
                .child(heading(revision, "Dialog"))
                .child(text("A modal dialog: Escape or Close dismisses it."))
                .child(gallery_button(revision, |_| "Close".into(), |g| g.modal_open = false))
        }))
        .child(when(gallery_flag(revision, |g| g.toast.is_some()), move || {
            view()
                .flex_row()
                .gap(px(6.0))
                .child(text(move || {
                    revision.get();
                    with_wb(String::new(), |wb| wb.gallery.toast.clone().unwrap_or_default())
                }))
                .child(gallery_button(revision, |_| "Dismiss".into(), |g| g.toast = None))
        }))
}

fn controls(revision: Signal<u64>) -> impl IntoElement {
    scroll().flex_1().child(
        view()
            .gap(px(12.0))
            .p(px(16.0))
            .child(heading(revision, "Controls & accessibility"))
            .child(gallery_structure(revision))
            .child(gallery_inputs(revision))
            .child(gallery_overlays(revision)),
    )
}

/// The root component named in `nsh.json`.
#[component]
pub fn App() -> impl IntoElement {
    if WB.with(|slot| slot.borrow().is_none()) {
        match Workbench::open(CANDIDATE) {
            Ok(wb) => {
                pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
                let kind = wb.toolkit_setting(BACKDROP_KEY).unwrap_or_default();
                KIND.with(|k| k.set(BACKDROPS.iter().position(|b| b.1 == kind).unwrap_or(0)));
                WB.with(|slot| *slot.borrow_mut() = Some(wb));
            }
            Err(error) => log::error!("cannot open the workbench: {error}"),
        }
    }
    // Window model v2: the app root is an invisible host; a desktop app's UI lives in a `window()` of
    // its own. Stage 5: NSH's own window backdrop (Mica, Mica Alt or Acrylic by the chosen kind) while
    // the setting is on; the attributes re-read it whenever the shell changes a setting. `transparent`
    // stays off: it makes the window frameless, while a backdrop alone keeps the system frame and
    // still clears the client background of a composed window.
    let backdrop = signal(wanted_backdrop());
    BACKDROP.with(|slot| slot.set(Some(backdrop)));
    window()
        .id("main")
        .title(TITLE)
        .default_size(size(px(1180.0), px(760.0)))
        .attributes(move || {
            // Non-exhaustive: start from the defaults and set the two fields.
            let mut attributes = WindowAttributes::default();
            attributes.transparent = Some(false);
            attributes.backdrop = Some(backdrop.get());
            attributes
        })
        .content(shell)
}

/// Stage 5: once the window is up, reads back what DWM holds and reports it.
fn report_material() {
    report_material_after(MATERIAL_TRIES);
}

/// Reads DWM back; while a backdrop is wanted but not yet held, tries again after
/// `MATERIAL_SETTLE`, `tries` times in all, before reporting it unavailable.
fn report_material_after(tries: u32) {
    // NSH re-applies its own dark mode with a backdrop change, so the theme's value is written again.
    sync_window_dark(true);
    let held = material::own_window(TITLE).and_then(|hwnd| material::backdrop_type(hwnd).ok());
    let on = with_wb(false, |wb| wb.mica);
    let expected = BACKDROPS[KIND.with(Cell::get)].3;
    if on && held != Some(expected) && tries > 1 {
        set_timeout(MATERIAL_SETTLE, move || report_material_after(tries - 1));
        return;
    }
    with_wb((), |wb| {
        let detail = match (wb.mica, held) {
            (false, _) => markers::MATERIAL_NEUTRAL,
            (true, Some(kind)) if kind == expected => markers::MATERIAL_MICA,
            (true, _) => markers::MATERIAL_UNAVAILABLE,
        };
        wb.material_applied(detail);
    });
}

/// `points` scaled by the font-scale setting, re-read on each revision.
fn scaled(revision: Signal<u64>, points: f32) -> impl Fn() -> Length + 'static {
    move || {
        revision.get();
        px(points * with_wb(1.0, |wb| f32::from(wb.font_scale) / 100.0)).into()
    }
}

/// `points` of spacing under the density setting (half when compact).
fn spaced(revision: Signal<u64>, points: f32) -> impl Fn() -> Length + 'static {
    move || {
        revision.get();
        px(points * with_wb(1.0, |wb| wb.spacing() / 8.0)).into()
    }
}

/// The shared keyboard contract: one window shortcut per action. Always
/// fires them while a text input has the focus too.
fn bind_shortcuts(revision: Signal<u64>, note: NoteState) {
    // Escape closes the gallery's top layer (dialog, menu, popover, toast).
    let escape = KeyOptions {
        when: nsh_core::keymap::When::Always,
        ..KeyOptions::default()
    };
    on_key_with("escape", escape, move |_| {
        if with_wb(false, |wb| wb.dismiss_top()) {
            revision.update(|r| *r = r.wrapping_add(1));
        }
    });
    for action in Action::ALL {
        let (key, _, shift) = action.chord();
        let name = if key == '\n' { "enter".to_string() } else { key.to_string() };
        let stroke = if shift {
            format!("ctrl+shift+{name}")
        } else {
            format!("ctrl+{name}")
        };
        let options = KeyOptions {
            when: nsh_core::keymap::When::Always,
            ..KeyOptions::default()
        };
        on_key_with(&stroke, options, move |_| {
            let effect = with_wb(Effect::Redraw, |wb| wb.apply(action));
            revision.update(|r| *r = r.wrapping_add(1));
            sync_mica();
            if let Effect::OpenEditor(body) = effect {
                note.body.set(body);
                note.title.set(with_wb(String::new(), |wb| {
                    wb.current.as_ref().map(|h| h.title.clone()).unwrap_or_default()
                }));
                // The Notes page mounts in this turn's commit; focus after it.
                set_timeout(std::time::Duration::ZERO, move || note.editor.focus());
            }
        });
    }
}

/// The pages, stacked in one clipped viewport under the fixed header: each page sizes to it and
/// scrolls inside its own lists, so nothing draws over the search field.
fn pages(revision: Signal<u64>, note: NoteState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .child(when(on_page(revision, Page::Notes), move || notes(revision, note)))
        .child(when(on_page(revision, Page::Tasks), move || tasks(revision)))
        .child(when(on_page(revision, Page::Data), move || data(revision)))
        .child(when(on_page(revision, Page::Settings), move || settings(revision)))
        .child(when(on_page(revision, Page::Controls), move || controls(revision)))
}

/// The window's content: navigation, the fixed search header and the pages.
fn shell() -> impl IntoElement {
    let revision = signal(0_u64);
    let query = signal(String::new());
    let search = element_ref();
    let note = NoteState {
        body: signal(String::new()),
        title: signal(String::new()),
        editor: element_ref(),
    };
    bind_shortcuts(revision, note);

    // Runs after this turn's views are mounted: the hub validates real
    // readiness with a typed search, this only marks the point.
    set_timeout(std::time::Duration::ZERO, move || {
        search.focus();
        with_wb((), |wb| wb.frame_presented("after-mount"));
        set_timeout(MATERIAL_SETTLE, report_material);
    });

    // NSH apps own their look: the theme setting drives the root colours. Over a backdrop the root is
    // clear, so the system material is the window's surface.
    view()
        .flex_row()
        .flex_1()
        .bg(tone(revision, |p| p.root))
        .text_color(tone(revision, |p| p.text))
        .font_family("Segoe UI Variable Text")
        // Inherited by every text that does not set its own size.
        .text_size(scaled(revision, 14.0))
        .child(nav(revision))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .p(spaced(revision, 12.0))
                .gap(spaced(revision, 8.0))
                .child(
                    field()
                        .element_ref(&search)
                        .flex_shrink_0()
                        .placeholder("Search notes")
                        .value(move || query.get())
                        .on_change(move |t: &str| {
                            query.set(t.to_owned());
                            act(revision, |wb| wb.search(t));
                        }),
                )
                .child(pages(revision, note)),
        )
}

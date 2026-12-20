//! The five Workbench pages as BUI element trees. Plain HTML controls inside BUI are drawn by Blender's
//! widget code; the colours below restyle them in the Windows 11 neutral ramp, not Blender's theme.

use pulsebench_material::{choose_material, chosen_material, WindowMaterial};
use blenderui::prelude::*;
use pulsebench_core::app::FONT_SCALES;
use pulsebench_core::gallery::{Gallery, CHOICES, MENU, RADIOS, SLIDER_MAX, TABS, TOOLBAR, TREE};
use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::{TaskFilter, Workbench};

use crate::Bench;

const COLUMNS: [(&str, f32); 7] =
    [("Id", 60.0), ("Name", 220.0), ("Category", 110.0), ("Region", 90.0), ("Amount", 110.0), ("Qty", 60.0), ("Score", 80.0)];

/// Colours for the current theme.
#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Rgba,
    pub card: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    /// Text on an accent fill: black on the light dark-theme accent, white on the deep light-theme one (WinUI).
    pub on_accent: Rgba,
    pub hover: Rgba,
}

impl Theme {
    /// The palette for the Workbench's dark setting.
    pub fn of(wb: &Workbench) -> Self {
        if wb.dark {
            Self { bg: rgb(0x20_20_20), card: rgb(0x2B_2B_2B), text: rgb(0xFF_FF_FF), muted: rgb(0xC5_C5_C5),
                line: rgb(0x3A_3A_3A), accent: rgb(0x60_CD_FF), on_accent: rgb(0x00_00_00), hover: rgb(0x32_32_32) }
        } else {
            Self { bg: rgb(0xF3_F3_F3), card: rgb(0xFF_FF_FF), text: rgb(0x1B_1B_1B), muted: rgb(0x5F_5F_5F),
                line: rgb(0xE5_E5_E5), accent: rgb(0x00_5F_B8), on_accent: rgb(0xFF_FF_FF), hover: rgb(0xF0_F0_F0) }
        }
    }
}

/// A push button; `accent` draws the filled primary style.
pub fn button(text: &str, accent: bool, t: &Theme) -> Div {
    let (bg, fg) = if accent { (t.accent, t.on_accent) } else { (t.card, t.text) };
    div().px_3().py_1().rounded(px(4.0)).bg(bg).text_color(fg).cursor_pointer()
        .css("border", "1px solid").border_color(t.line).attr("role", "button").attr("aria-label", text.to_owned())
        .hover(|s| s.opacity(0.9)).child(text.to_owned())
}

/// A navigation button: [`button`] with the page's Fluent icon (Segoe Fluent Icons glyph) before the label.
pub fn nav_button(icon: char, text: &str, accent: bool, t: &Theme) -> Div {
    let (bg, fg) = if accent { (t.accent, t.on_accent) } else { (t.card, t.text) };
    div().flex().flex_row().items_center().gap_2().px_3().py_1().rounded(px(4.0)).bg(bg).text_color(fg).cursor_pointer()
        .css("border", "1px solid").border_color(t.line).attr("role", "button").attr("aria-label", text.to_owned())
        .hover(|s| s.opacity(0.9))
        .child(span().css("font-family", pulsebench_fluent::ICON_FONT).child(icon.to_string()))
        .child(text.to_owned())
}
/// A text label in `color`.
pub fn label(text: &str, color: Rgba) -> Div {
    span().text_color(color).truncate().child(text.to_owned())
}

fn field(t: &Theme) -> Div {
    input().px_2().py_1().rounded(px(4.0)).bg(t.card).text_color(t.text).css("border", "1px solid").border_color(t.line)
}

fn row() -> Div {
    div().flex().flex_row().items_center().gap_2()
}

/// Notes: search, virtual note list, title, editor and optional preview.
pub fn notes(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let view = cx.entity().downgrade();
    let theme = *t;
    let list = uniform_list("notes", b.wb.heads.len(), move |range, _, cx| {
        let Some(this) = view.upgrade_in(cx).map(|e| e.read(cx)) else { return Vec::new() };
        let open = this.wb.current.as_ref().map(|h| h.id.as_str());
        range.filter_map(|i| this.wb.heads.get(i)).map(|h| {
            let id = h.id.clone();
            row().h(px(36.0)).px_2().rounded(px(4.0)).cursor_pointer()
                .bg(if open == Some(h.id.as_str()) { theme.hover } else { theme.bg })
                .attr("role", "button").attr("aria-label", h.title.clone())
                .on_click(view.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| {
                    let body = this.wb.open_note(&id);
                    this.load(body);
                    cx.notify();
                }))
                .child(label(&h.title, theme.text).flex_1()).child(label(&h.folder, theme.muted))
        }).collect()
    }).item_height(px(36.0)).flex_1().min_h_0();
    let side = div().flex().flex_col().gap_2().w(px(300.0)).min_h_0()
        .child(row()
            .child(field(t).flex_1().placeholder("Search notes").attr("aria-label", "Search notes").value(b.search.clone())
                .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                    this.search.clone_from(&e.value);
                    this.wb.search(&e.value);
                    cx.notify();
                })))
            .child(button("New", false, t).on_click(cx.listener(|this: &mut Bench, _: &ClickEvent, _, cx| {
                let body = this.wb.new_note();
                this.load(body);
                cx.notify();
            }))))
        .child(list);
    div().flex().flex_row().gap_3().flex_1().min_h_0().child(side).child(editor(b, t, cx))
}

fn editor(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    if b.wb.current.is_none() {
        return div().child(label("Select or create a note", t.muted));
    }
    let bar = row()
        .child(field(t).flex_1().attr("aria-label", "Title").value(b.title.clone())
            .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, _| this.title.clone_from(&e.value))))
        .child(button("Save title", false, t).on_click(cx.listener(|this: &mut Bench, _: &ClickEvent, _, cx| {
            let title = this.title.clone();
            this.wb.rename_current(&title);
            cx.notify();
        })))
        .child(button("Archive", false, t).on_click(cx.listener(|this: &mut Bench, _: &ClickEvent, _, cx| {
            this.wb.archive_current();
            this.body.clear();
            this.title.clear();
            cx.notify();
        })));
    let text = textarea().flex_1().min_h_0().p_2().rounded(px(4.0)).bg(t.card).text_color(t.text)
        .css("border", "1px solid").border_color(t.line).attr("aria-label", "Note body").value(b.body.clone())
        .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
            this.edited(e.value.clone());
            if this.wb.show_preview {
                cx.notify();
            }
        }));
    let mut pane = div().flex().flex_row().gap_2().flex_1().min_h_0().child(text);
    if b.wb.show_preview {
        let plain = pulsebench_core::markdown::plain_document(&b.body);
        pane = pane.child(div().flex_1().min_h_0().p_2().overflow_y_scroll().css("white-space", "pre-wrap").child(plain));
    }
    div().flex().flex_col().gap_2().flex_1().min_h_0().child(bar).child(pane)
}

/// Tasks: filters, complete visible, and a virtual task list.
pub fn tasks(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let filters = TaskFilter::ALL.iter().fold(row(), |r, &f| {
        r.child(button(f.label(), f == b.wb.task_filter, t)
            .on_click(cx.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| { this.wb.set_task_filter(f); cx.notify(); })))
    }).child(button("Complete visible", true, t).on_click(cx.listener(|this: &mut Bench, _: &ClickEvent, _, cx| {
        this.wb.complete_visible();
        cx.notify();
    })));
    let view = cx.entity().downgrade();
    let theme = *t;
    let list = uniform_list("tasks", b.wb.visible_task_count(), move |range, _, cx| {
        let Some(this) = view.upgrade_in(cx).map(|e| e.read(cx)) else { return Vec::new() };
        let visible = this.wb.visible_tasks();
        range.filter_map(|p| visible.get(p).copied()).filter_map(|i| this.wb.tasks.get(i).map(|task| (i, task))).map(|(i, task)| {
            let act = |f: fn(&mut Workbench, usize)| view.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| {
                f(&mut this.wb, i);
                cx.notify();
            });
            row().h(px(40.0)).px_2()
                .child(input().input_type("checkbox").checked(task.status == pulsebench_core::Status::Done)
                    .attr("aria-label", task.title.clone()).on_click(act(Workbench::toggle_task)))
                .child(label(&task.title, theme.text).flex_1())
                .child(label(&format!("{} · {}", Workbench::due_label(task), task.priority.label()), theme.muted))
                .child(button("Priority", false, &theme).on_click(act(Workbench::cycle_priority)))
                .child(button("− day", false, &theme).on_click(act(|wb, i| wb.shift_due(i, -1))))
                .child(button("+ day", false, &theme).on_click(act(|wb, i| wb.shift_due(i, 1))))
        }).collect()
    }).item_height(px(40.0)).flex_1().min_h_0();
    div().flex().flex_col().gap_2().flex_1().min_h_0().child(filters).child(list)
}

/// Data Lab: filter, sortable header and the 10k-row virtual table.
pub fn data(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let header = COLUMNS.iter().zip(SortKey::ALL).fold(div().flex().flex_row().px_2(), |r, (&(name, w), key)| {
        r.child(div().w(px(w)).cursor_pointer().attr("role", "button").attr("aria-label", format!("Sort by {name}"))
            .on_click(cx.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| { this.wb.sort_rows(key); cx.notify(); }))
            .child(span().font_weight(FontWeight::SEMIBOLD).child(name)))
    });
    let view = cx.entity().downgrade();
    let theme = *t;
    let list = uniform_list("rows", b.wb.row_order.len(), move |range, _, cx| {
        let Some(this) = view.upgrade_in(cx).map(|e| e.read(cx)) else { return Vec::new() };
        range.filter_map(|p| this.wb.row_at(p).map(|r| (p, r))).map(|(p, r)| {
            let cells = [r.id.to_string(), r.name.clone(), r.category.clone(), r.region.clone(), money(r.amount_cents),
                r.quantity.to_string(), score(r.score_milli)];
            cells.into_iter().zip(COLUMNS).fold(
                div().flex().flex_row().items_center().h(px(30.0)).px_2().bg(if p % 2 == 1 { theme.hover } else { theme.bg }),
                |row, (cell, (_, w))| row.child(span().w(px(w)).truncate().child(cell)),
            )
        }).collect()
    }).item_height(px(30.0)).flex_1().min_h_0();
    div().flex().flex_col().gap_2().flex_1().min_h_0()
        .child(field(t).w(px(360.0)).placeholder("Filter rows").attr("aria-label", "Filter rows").value(b.filter.clone())
            .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                this.filter.clone_from(&e.value);
                this.wb.filter_rows(&e.value);
                cx.notify();
            })))
        .child(label(&format!("{} rows", b.wb.row_order.len()), t.muted))
        .child(header)
        .child(list)
}

fn toggle(text: &str, on: bool, set: fn(&mut Workbench, bool), cx: &mut Context<Bench>) -> Div {
    row().child(input().input_type("checkbox").attr("role", "switch").attr("aria-label", text.to_owned()).checked(on)
        .on_change(cx.listener(move |this: &mut Bench, e: &ChangeEvent, _, cx| {
            set(&mut this.wb, e.checked);
            this.sync_material();
            cx.notify();
        })))
        .child(span().child(text.to_owned()))
}

/// Settings: theme, density, animations, Mica, preview and font scale.
pub fn settings(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let wb = &b.wb;
    let scales = FONT_SCALES.iter().fold(row(), |r, &scale| {
        r.child(button(&format!("{scale}%"), wb.font_scale == scale, t)
            .on_click(cx.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| { this.wb.set_font_scale(scale); cx.notify(); })))
    });
    div().flex().flex_col().gap_3()
        .child(toggle("Dark theme", wb.dark, Workbench::set_dark, cx))
        .child(toggle("Compact density", wb.compact, Workbench::set_compact, cx))
        .child(toggle("Animations", wb.animations, Workbench::set_animations, cx))
        .child(toggle("Mica", chosen_material(wb) == WindowMaterial::Mica, |w, on| choose_material(w, pick(on, WindowMaterial::Mica)), cx))
        .child(toggle("Mica Alt", chosen_material(wb) == WindowMaterial::MicaAlt, |w, on| {
            choose_material(w, pick(on, WindowMaterial::MicaAlt));
        }, cx))
        .child(toggle("Acrylic", chosen_material(wb) == WindowMaterial::Acrylic, |w, on| {
            choose_material(w, pick(on, WindowMaterial::Acrylic));
        }, cx))        .child(toggle("Minimise to tray", wb.minimise_to_tray, Workbench::set_minimise_to_tray, cx))
        .child(toggle("Preview beside editor", wb.show_preview, Workbench::set_show_preview, cx))
        .child(label("Font scale", t.text))
        .child(scales)
}

/// A button that applies `f` to the gallery and redraws.
fn act(text: &str, on: bool, t: &Theme, cx: &mut Context<Bench>, f: impl Fn(&mut Gallery) + 'static) -> Div {
    button(text, on, t).on_click(cx.listener(move |this: &mut Bench, _: &ClickEvent, _, cx| {
        f(&mut this.wb.gallery);
        this.wb.gallery.clamp();
        cx.notify();
    }))
}

/// A titled group of controls on a card.
fn group(title: &str, t: &Theme, body: Div) -> Div {
    div().flex().flex_col().gap_2().p_3().rounded(px(6.0)).bg(t.card).css("border", "1px solid").border_color(t.line)
        .child(label(title, t.muted)).child(body)
}

/// Controls gallery: every control in pulsebench_core::gallery, on the shared Gallery state.
pub fn controls(b: &Bench, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let g = &b.wb.gallery;
    let grid = div().flex().flex_row().flex_wrap().gap_3()
        .child(group("Buttons and toggles", t, toggles(g, t, cx)))
        .child(group("Values", t, values(g, t, cx)))
        .child(group("Navigation", t, navigation(g, t, cx)))
        .child(group("Layers", t, layers(g, t, cx)));
    let mut page = div().flex().flex_col().gap_3().overflow_y_scroll().min_h_0().flex_1()
        .child(label(&g.summary(), t.muted)).child(grid);
    if g.modal_open {
        page = page.child(modal(t, cx));
    }
    page
}

fn toggles(g: &Gallery, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let radios = RADIOS.iter().enumerate().fold(row(), |r, (i, name)| {
        r.child(label_with(input().input_type("radio").checked(g.radio == i).attr("aria-label", *name)
            .on_change(cx.listener(move |this: &mut Bench, _: &ChangeEvent, _, cx| {
                this.wb.gallery.radio = i;
                cx.notify();
            })), name))
    });
    let tools = TOOLBAR.iter().enumerate().fold(row(), |r, (i, name)| {
        r.child(act(name, g.tool == Some(i), t, cx, move |g| g.tool = if g.tool == Some(i) { None } else { Some(i) }))
    });
    div().flex().flex_col().gap_2()
        .child(row().child(act("Click me", true, t, cx, |g| g.clicks += 1)).child(label(&format!("{} clicks", g.clicks), t.text)))
        .child(label_with(input().input_type("checkbox").attr("role", "switch").checked(g.switch_on)
            .on_change(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                this.wb.gallery.switch_on = e.checked;
                cx.notify();
            })), "Switch"))
        .child(label_with(input().input_type("checkbox").checked(g.checked)
            .on_change(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                this.wb.gallery.checked = e.checked;
                cx.notify();
            })), "Check box"))
        .child(radios)
        .child(tools)
}

fn values(g: &Gallery, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let choices = CHOICES.iter().enumerate().fold(row(), |r, (i, name)| {
        r.child(act(name, g.choice == i, t, cx, move |g| g.choice = i))
    });
    div().flex().flex_col().gap_2()
        .child(row().child(input().input_type("range").min(0.0).max(f64::from(SLIDER_MAX)).value(g.slider.to_string())
            .w(px(200.0)).attr("aria-label", "Slider")
            .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                this.wb.gallery.slider = (e.number.round() as i32).clamp(0, SLIDER_MAX);
                cx.notify();
            })))
            .child(label(&g.slider.to_string(), t.text)))
        .child(choices)
        .child(field(t).value(g.text.clone()).attr("placeholder", "Text").attr("aria-label", "Text")
            .on_input(cx.listener(|this: &mut Bench, e: &ChangeEvent, _, cx| {
                this.wb.gallery.text.clone_from(&e.value);
                this.wb.gallery.clamp();
                cx.notify();
            })))
        .child(row().child(act("−", false, t, cx, |g| g.number -= 1)).child(label(&g.number.to_string(), t.text))
            .child(act("+", false, t, cx, |g| g.number += 1)))
        .child(row().child(act("◀", false, t, cx, |g| g.date_day -= 1)).child(label(&g.date_label(), t.text))
            .child(act("▶", false, t, cx, |g| g.date_day += 1)))
        .child(row().child(progress().w(px(200.0)).attr("value", format!("{}", f64::from(g.progress) / 100.0))
            .attr("aria-label", "Progress"))
            .child(act("+25%", false, t, cx, |g| g.progress = if g.progress >= 100 { 0 } else { g.progress + 25 })))
}

fn navigation(g: &Gallery, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let tabs = TABS.iter().enumerate().fold(row(), |r, (i, name)| r.child(act(name, g.tab == i, t, cx, move |g| g.tab = i)));
    let tree = TREE.iter().enumerate().fold(div().flex().flex_col().gap_1(), |col, (i, (branch, leaves))| {
        let open = g.tree_open[i];
        let head = act(&format!("{} {branch}", if open { "▾" } else { "▸" }), false, t, cx, move |g| g.tree_open[i] = !g.tree_open[i]);
        let col = col.child(head);
        if !open {
            return col;
        }
        leaves.iter().fold(col, |col, leaf| col.child(div().pl_6().child(label(leaf, t.text))))
    });
    div().flex().flex_col().gap_2()
        .child(tabs)
        .child(label(&format!("{} settings", TABS[g.tab]), t.text))
        .child(tree)
}

fn layers(g: &Gallery, t: &Theme, cx: &mut Context<Bench>) -> Div {
    let mut col = div().flex().flex_col().gap_2()
        .child(act(if g.popover_open { "Close popover" } else { "Open popover" }, g.popover_open, t, cx, |g| {
            g.popover_open = !g.popover_open;
        }));
    if g.popover_open {
        col = col.child(div().p_2().rounded(px(4.0)).bg(t.hover).child(label("A popover anchored to its button.", t.text)));
    }
    let picked = g.menu_choice.map_or("none", |i| MENU[i]);
    col = col.child(row().child(act("Menu ▾", g.menu_open, t, cx, |g| g.menu_open = !g.menu_open))
        .child(label(&format!("Picked: {picked}"), t.muted)));
    if g.menu_open {
        col = col.child(MENU.iter().enumerate().fold(div().flex().flex_col().gap_1(), |m, (i, name)| {
            m.child(act(name, g.menu_choice == Some(i), t, cx, move |g| {
                g.menu_choice = Some(i);
                g.menu_open = false;
            }))
        }));
    }
    col = col.child(act("Open dialog", false, t, cx, |g| g.modal_open = true))
        .child(act("Show toast", false, t, cx, |g| g.notify("Saved to Inbox")));
    if let Some(toast) = &g.toast {
        col = col.child(row().p_2().rounded(px(4.0)).bg(t.accent).text_color(t.on_accent).child(toast.clone())
            .child(act("Dismiss", false, t, cx, |g| g.toast = None)));
    }
    col
}

fn modal(t: &Theme, cx: &mut Context<Bench>) -> Div {
    let card = div().flex().flex_col().gap_3().p_4().rounded(px(8.0)).bg(t.card).css("border", "1px solid").border_color(t.line)
        .child(label("A modal dialog. Escape or Close dismisses it.", t.text))
        .child(act("Close", true, t, cx, |g| g.modal_open = false));
    div().flex().items_center().justify_center().bg(rgba(0x00_00_00_80)).child(card)
        .css("position", "fixed").css("top", "0").css("left", "0").css("right", "0").css("bottom", "0")
}
fn label_with(control: Div, text: &str) -> Div {
    label_el().child(control).child(format!(" {text}"))
}

fn label_el() -> Div {
    blenderui::html::label().flex().flex_row().items_center().gap_1()
}

/// The material a backdrop toggle row asks for: its own kind when switched on, Solid when switched off.
fn pick(on: bool, kind: WindowMaterial) -> WindowMaterial {
    if on { kind } else { WindowMaterial::Solid }
}

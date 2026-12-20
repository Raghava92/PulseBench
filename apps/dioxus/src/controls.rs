use dioxus::prelude::*;
use super::{Area, Ui};
use pulsebench_core::gallery::{CHOICES, MENU, RADIOS, TABS, TEXT_MAX, TOOLBAR, TREE};

#[component]
pub(super) fn Controls(ui: Ui) -> Element {
    ui.track(Area::Gallery);
    let state = ui.wb.peek();
    let g = &state.gallery;
    let date = g.date_label();
    rsx! {
        div { class: "gallery",
            h2 { "Controls and accessibility" }
            div { class: "line",
                button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.clicks += 1), "Press me ({g.clicks})" }
                label { input { r#type: "checkbox", role: "switch", checked: g.switch_on,
                    onchange: move |e| ui.update(Area::Gallery, |wb| wb.gallery.switch_on = e.checked() )} " Switch" }
                label { input { r#type: "checkbox", checked: g.checked,
                    onchange: move |e| ui.update(Area::Gallery, |wb| wb.gallery.checked = e.checked() )} " Checkbox" }
            }
            fieldset {
                legend { "View" }
                for (i, option) in RADIOS.into_iter().enumerate() {
                    label { input { r#type: "radio", name: "view", checked: g.radio == i,
                        onchange: move |_| ui.update(Area::Gallery, |wb| wb.gallery.radio = i )} " {option} " }
                }
            }
            label { "Slider {g.slider} "
                input { r#type: "range", min: "0", max: "100", value: "{g.slider}",
                    oninput: move |e| if let Ok(value) = e.value().parse() { ui.update(Area::Gallery, |wb| wb.gallery.slider = value); } }
            }
            label { "Priority "
                select { value: "{CHOICES[g.choice]}",
                    onchange: move |e| {
                        let value = e.value();
                        if let Some(i) = CHOICES.iter().position(|v| *v == value) {
                            ui.update(Area::Gallery, |wb| wb.gallery.choice = i);
                        }
                    },
                    for option in CHOICES { option { value: "{option}", "{option}" } }
                }
            }
            label { "Text "
                input { value: "{g.text}", maxlength: "{TEXT_MAX}",
                    oninput: move |e| ui.update(Area::Gallery, |wb| wb.gallery.text = e.value().chars().take(TEXT_MAX).collect() )}
            }
            label { "Number "
                input { r#type: "number", min: "0", max: "99", value: "{g.number}",
                    onchange: move |e| if let Ok(value) = e.value().parse::<i32>() {
                        ui.update(Area::Gallery, |wb| wb.gallery.number = value.clamp(0, 99));
                    } }
            }
            div { class: "line",
                span { "Date {date}" }
                button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.date_day -= 1), "Previous day" }
                button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.date_day += 1), "Next day" }
            }
            div { class: "line", role: "tablist",
                for (i, tab) in TABS.into_iter().enumerate() {
                    button { role: "tab", "aria-selected": g.tab == i,
                        onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.tab = i), "{tab}" }
                }
            }
            div { role: "tabpanel", "{TABS[g.tab]} settings" }
            div { role: "tree", "aria-label": "Folders",
                for (i, (branch, leaves)) in TREE.into_iter().enumerate() {
                    div { role: "treeitem", "aria-expanded": g.tree_open[i],
                        button { onclick: move |_| {
                            ui.update(Area::Gallery, |state| {
                            state.gallery.tree_open[i] = !state.gallery.tree_open[i];
                            });
                        }, "{branch}" }
                        if g.tree_open[i] {
                            ul { role: "group", for leaf in leaves { li { role: "treeitem", "{leaf}" } } }
                        }
                    }
                }
            }
            label { "Progress " progress { value: "{g.progress}", max: "100" } }
            div { class: "line",
                button { "aria-expanded": g.popover_open, onclick: move |_| {
                    ui.update(Area::Gallery, |state| {
                    state.gallery.popover_open = !state.gallery.popover_open;
                            });
                }, "Popover" }
                button { "aria-haspopup": "menu", "aria-expanded": g.menu_open,
                    onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.menu_open = true),
                    oncontextmenu: move |e| {
                        e.prevent_default();
                        ui.update(Area::Gallery, |wb| wb.gallery.menu_open = true);
                    }, "Context menu" }
                button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.modal_open = true), "Dialog" }
                button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.notify("Workbench notification")), "Toast" }
            }
            if g.popover_open { div { class: "overlay", "This is a popover." } }
            if g.menu_open {
                div { class: "line overlay", role: "menu",
                    for (i, item) in MENU.into_iter().enumerate() {
                        button { role: "menuitem", onclick: move |_| {
                            ui.update(Area::Gallery, |state| {
                            state.gallery.menu_choice = Some(i);
                            state.gallery.menu_open = false;
                            });
                        }, "{item}" }
                    }
                }
            }
            if g.modal_open {
                div { class: "modal-backdrop",
                    div { class: "overlay", role: "dialog", "aria-modal": "true", "aria-label": "Confirm action",
                        p { "Confirm action" }
                        button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.modal_open = false), "Close" }
                    }
                }
            }
            if let Some(message) = &g.toast {
                div { class: "line overlay", role: "status", "{message}"
                    button { onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.toast = None), "Dismiss" }
                }
            }
            div { class: "line", role: "toolbar", "aria-label": "Formatting",
                for (i, item) in TOOLBAR.into_iter().enumerate() {
                    button { "aria-pressed": g.tool == Some(i),
                        onclick: move |_| ui.update(Area::Gallery, |wb| wb.gallery.tool = Some(i)), "{item}" }
                }
            }
        }
    }
}

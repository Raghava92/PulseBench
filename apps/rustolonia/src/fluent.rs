//! Fluent (WinUI 3) controls for the Settings and Controls pages, as FerroUI
//! has them: Avalonia's own ToggleSwitch, RadioButton, CheckBox, Slider,
//! ProgressBar, ComboBox, TabControl and TreeView, styled by the Fluent theme
//! the host ships.
//!
//! Every control is bound to one signal. `pull` copies the Workbench into the
//! signals after each render, and one effect per signal writes a user change
//! back. A value that already matches is left alone, so neither direction
//! loops and a keyboard shortcut (Ctrl+D) moves the switch too.

use pulsebench_core::app::FONT_SCALES;
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::Workbench;
use crate::winui::{self, Backdrop};
use rustolonia::{AppScope, Result, SelectionMode, Signal, TreeView, TreeViewItem};
use std::cell::RefCell;
use std::rc::Rc;

type Shared = Rc<RefCell<Workbench>>;

/// Reads one boolean from the Workbench.
type ReadBool = fn(&Workbench) -> bool;
/// Writes one boolean into the Workbench.
type WriteBool = fn(&mut Workbench, bool);

/// The signals behind the Settings and Controls pages.
#[derive(Clone, Copy)]
pub(crate) struct Fluent {
    pub dark: Signal<bool>,
    pub compact: Signal<bool>,
    pub animations: Signal<bool>,
    /// One radio per entry of `Backdrop::ALL`.
    pub backdrop: [Signal<bool>; 4],
    pub tray: Signal<bool>,
    pub preview: Signal<bool>,
    /// One radio per entry of `FONT_SCALES`.
    pub font: [Signal<bool>; 4],
    pub switch_on: Signal<bool>,
    pub remember: Signal<bool>,
    /// One radio per entry of `gallery::RADIOS`.
    pub view: [Signal<bool>; 3],
    pub choice: Signal<i32>,
    pub tab: Signal<i32>,
    pub slider: Signal<f64>,
    pub progress: Signal<f64>,
    /// One tree item per branch of `gallery::TREE`.
    pub branch: [Signal<bool>; 3],
    pub pressed: Signal<String>,
    pub number: Signal<String>,
    pub date: Signal<String>,
    /// Popover, menu, dialog, toast and tour state, one line each.
    pub layers: Signal<String>,
}

/// The Workbench values these pages show, copied out in one short borrow.
/// Signals run their effects synchronously and those effects borrow the
/// Workbench mutably, so no borrow may be held while a signal is set.
struct Snapshot {
    dark: bool,
    compact: bool,
    animations: bool,
    mica: bool,
    tray: bool,
    preview: bool,
    font_scale: u16,
    gallery: Gallery,
}

impl Snapshot {
    fn of(wb: &Shared) -> Self {
        let wb = wb.borrow();
        Snapshot {
            dark: wb.dark,
            compact: wb.compact,
            animations: wb.animations,
            mica: wb.mica,
            tray: wb.minimise_to_tray,
            preview: wb.show_preview,
            font_scale: wb.font_scale,
            gallery: wb.gallery.clone(),
        }
    }
}

/// Sets `signal` only when the value differs, so its effect does not fire.
fn set_if<T: PartialEq + Clone + 'static>(signal: Signal<T>, value: T) {
    if signal.get_untracked() != value {
        signal.set(value);
    }
}

/// `gallery::*` index as the i32 an Avalonia selector uses.
fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(0)
}

/// Popover, menu, dialog, toast and tour, as the gallery text showed them.
fn layers_text(g: &Gallery) -> String {
    let state = |open: bool| if open { "open" } else { "closed" };
    let menu = g
        .menu_choice
        .and_then(|i| gallery::MENU.get(i).copied())
        .unwrap_or("none");
    format!(
        "Popover: {}   Menu: {} (last: {menu})   Dialog: {}\nToast: {}\nTour step {} of {}",
        state(g.popover_open),
        state(g.menu_open),
        state(g.modal_open),
        g.toast.as_deref().unwrap_or("none"),
        g.tour_index,
        gallery::TOUR.len()
    )
}

impl Fluent {
    /// Creates the signals with the Workbench's current values.
    pub fn new(scope: &AppScope, wb: &Shared) -> Self {
        let s = Snapshot::of(wb);
        let g = &s.gallery;
        let fluent = Fluent {
            dark: scope.signal(s.dark),
            compact: scope.signal(s.compact),
            animations: scope.signal(s.animations),
            backdrop: [scope.signal(false), scope.signal(false), scope.signal(false), scope.signal(false)],
            tray: scope.signal(s.tray),
            preview: scope.signal(s.preview),
            font: [scope.signal(false), scope.signal(false), scope.signal(false), scope.signal(false)],
            switch_on: scope.signal(g.switch_on),
            remember: scope.signal(g.checked),
            view: [scope.signal(false), scope.signal(false), scope.signal(false)],
            choice: scope.signal(index(g.choice)),
            tab: scope.signal(index(g.tab)),
            slider: scope.signal(f64::from(g.slider)),
            progress: scope.signal(f64::from(g.progress)),
            branch: [scope.signal(false), scope.signal(false), scope.signal(false)],
            pressed: scope.signal(String::new()),
            number: scope.signal(String::new()),
            date: scope.signal(String::new()),
            layers: scope.signal(String::new()),
        };
        fluent.apply(&s);
        fluent
    }

    /// Copies the Workbench into the signals; unchanged values are skipped.
    pub fn pull(&self, wb: &Shared) {
        self.apply(&Snapshot::of(wb));
    }

    fn apply(&self, s: &Snapshot) {
        set_if(self.dark, s.dark);
        set_if(self.compact, s.compact);
        set_if(self.animations, s.animations);
        let backdrop = winui::effective(s.mica);
        for (signal, kind) in self.backdrop.iter().zip(Backdrop::ALL) {
            set_if(*signal, backdrop == kind);
        }
        set_if(self.tray, s.tray);
        set_if(self.preview, s.preview);
        for (signal, scale) in self.font.iter().zip(FONT_SCALES) {
            set_if(*signal, s.font_scale == scale);
        }
        let g = &s.gallery;
        set_if(self.switch_on, g.switch_on);
        set_if(self.remember, g.checked);
        for (at, signal) in self.view.iter().enumerate() {
            set_if(*signal, g.radio == at);
        }
        set_if(self.choice, index(g.choice));
        set_if(self.tab, index(g.tab));
        set_if(self.slider, f64::from(g.slider));
        set_if(self.progress, f64::from(g.progress));
        for (at, signal) in self.branch.iter().enumerate() {
            set_if(*signal, g.tree_open.get(at).copied().unwrap_or(false));
        }
        set_if(self.pressed, format!("Pressed {} times", g.clicks));
        set_if(self.number, g.number.to_string());
        set_if(self.date, g.date_label());
        set_if(self.layers, layers_text(g));
    }

    /// Writes user changes back into the Workbench, then re-renders.
    pub fn bind(&self, scope: &AppScope, wb: &Shared, render: impl Fn() + Clone + 'static) -> Result<()> {
        bind_bool(scope, wb, render.clone(), self.dark, (|w| w.dark, Workbench::set_dark))?;
        bind_bool(scope, wb, render.clone(), self.compact, (|w| w.compact, Workbench::set_compact))?;
        bind_bool(scope, wb, render.clone(), self.animations, (|w| w.animations, Workbench::set_animations))?;
        bind_bool(scope, wb, render.clone(), self.tray, (|w| w.minimise_to_tray, Workbench::set_minimise_to_tray))?;
        bind_bool(scope, wb, render.clone(), self.preview, (|w| w.show_preview, Workbench::set_show_preview))?;
        bind_bool(scope, wb, render.clone(), self.switch_on, (|w| w.gallery.switch_on, |w, v| w.gallery.switch_on = v))?;
        bind_bool(scope, wb, render.clone(), self.remember, (|w| w.gallery.checked, |w, v| w.gallery.checked = v))?;
        for (at, signal) in self.branch.iter().enumerate() {
            bind_branch(scope, wb, render.clone(), *signal, at)?;
        }
        bind_gallery(scope, wb, render.clone(), self.choice, (|g| g.choice, |g, v| g.choice = v))?;
        bind_gallery(scope, wb, render.clone(), self.tab, (|g| g.tab, |g, v| g.tab = v))?;
        let (wb, slider) = (wb.clone(), self.slider);
        scope.effect(move || {
            // The slider moves in whole steps, as the gallery's value does.
            let value = slider.get().round() as i32;
            if wb.borrow().gallery.slider == value {
                return Ok(());
            }
            {
                let mut wb = wb.borrow_mut();
                wb.gallery.slider = value;
                wb.gallery.clamp();
            }
            render();
            Ok(())
        })?;
        Ok(())
    }
}

/// The gallery's outline as a Fluent TreeView: one item per `gallery::TREE`
/// branch with its leaves inside, each opened or closed through its `branch`
/// signal.
pub(crate) fn outline_view(fluent: &Fluent) -> rustolonia::view::El<TreeView> {
    let mut outline = TreeView::el().selection_mode(SelectionMode::SINGLE);
    for ((name, leaves), open) in gallery::TREE.iter().zip(fluent.branch) {
        let mut branch = TreeViewItem::el().header(*name).expanded(open.two_way());
        for leaf in *leaves {
            branch = branch.item(TreeViewItem::el().header(*leaf));
        }
        outline = outline.item(branch);
    }
    outline
}

/// One switch or check box: writes the value when it differs from the
/// Workbench, then re-renders.
fn bind_bool(
    scope: &AppScope,
    wb: &Shared,
    render: impl Fn() + 'static,
    signal: Signal<bool>,
    (read, write): (ReadBool, WriteBool),
) -> Result<()> {
    let wb = wb.clone();
    scope.effect(move || {
        let value = signal.get();
        if read(&wb.borrow()) == value {
            return Ok(());
        }
        write(&mut wb.borrow_mut(), value);
        render();
        Ok(())
    })?;
    Ok(())
}

/// One outline branch, opened or closed by its expander.
fn bind_branch(scope: &AppScope, wb: &Shared, render: impl Fn() + 'static, signal: Signal<bool>, at: usize) -> Result<()> {
    let wb = wb.clone();
    scope.effect(move || {
        let open = signal.get();
        if wb.borrow().gallery.tree_open.get(at).is_none_or(|now| *now == open) {
            return Ok(());
        }
        if let Some(slot) = wb.borrow_mut().gallery.tree_open.get_mut(at) {
            *slot = open;
        }
        render();
        Ok(())
    })?;
    Ok(())
}

/// Reads one gallery index.
type ReadIndex = fn(&Gallery) -> usize;
/// Writes one gallery index.
type WriteIndex = fn(&mut Gallery, usize);

/// One selector (combo box or tab strip) that writes an index into the gallery.
/// Avalonia reports −1 while a selector has no selection (before its items
/// load); that is not a user choice, so it is ignored and the next `pull`
/// restores the index.
fn bind_gallery(
    scope: &AppScope,
    wb: &Shared,
    render: impl Fn() + 'static,
    signal: Signal<i32>,
    (read, write): (ReadIndex, WriteIndex),
) -> Result<()> {
    let wb = wb.clone();
    scope.effect(move || {
        let Ok(value) = usize::try_from(signal.get()) else {
            return Ok(());
        };
        if read(&wb.borrow().gallery) == value {
            return Ok(());
        }
        {
            let mut wb = wb.borrow_mut();
            write(&mut wb.gallery, value);
            wb.gallery.clamp();
        }
        render();
        Ok(())
    })?;
    Ok(())
}

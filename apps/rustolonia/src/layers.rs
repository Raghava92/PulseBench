//! The gallery's layers as real Fluent surfaces, as FerroUI shows them: the
//! popover is an Avalonia `Flyout`, the menu a `MenuFlyout`, the dialog a
//! centred flyout with Save and Cancel, and the toast a
//! `WindowNotificationManager` card. Each surface's opened and closed events
//! write the gallery state, so the state line and Escape stay truthful.

use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::Workbench;
use rustolonia::{
    AppScope, Button, Flyout, FlyoutBase, FlyoutShowMode, MenuFlyout, MenuItem, Notification, Orientation,
    Grid, PlacementMode, Result, StackPanel, TextBlock, TextWrapping, Upcast, WindowNotificationManager,
};
use std::cell::RefCell;
use std::rc::Rc;

type Shared = Rc<RefCell<Workbench>>;
/// The window's render function.
pub(crate) type Render = Rc<dyn Fn()>;

/// What the layers attach to, captured once the view is mounted.
pub(crate) struct Targets {
    pub popover: Button,
    pub menu: Button,
    pub dialog: Button,
    pub toast: Button,
    /// The page area the dialog is centred on.
    pub page: Grid,
    pub toasts: WindowNotificationManager,
}

/// Edits the gallery, then re-renders.
fn with_gallery(wb: &Shared, render: &Render, edit: impl FnOnce(&mut Gallery)) {
    {
        let mut wb = wb.borrow_mut();
        edit(&mut wb.gallery);
        wb.gallery.clamp();
    }
    render();
}

/// Records a surface's open state in the gallery from its events.
fn track(scope: &AppScope, flyout: &impl TrackOpen, wb: &Shared, render: &Render, set: fn(&mut Gallery, bool)) -> Result<()> {
    let (w, r) = (wb.clone(), render.clone());
    flyout.opened(scope, Box::new(move || with_gallery(&w, &r, |g| set(g, true))))?;
    let (w, r) = (wb.clone(), render.clone());
    flyout.closed(scope, Box::new(move || with_gallery(&w, &r, |g| set(g, false))))
}

/// The open and closed events every flyout kind has.
trait TrackOpen {
    fn opened(&self, scope: &AppScope, callback: Box<dyn FnMut()>) -> Result<()>;
    fn closed(&self, scope: &AppScope, callback: Box<dyn FnMut()>) -> Result<()>;
}

impl TrackOpen for Flyout {
    fn opened(&self, scope: &AppScope, mut callback: Box<dyn FnMut()>) -> Result<()> {
        self.on_opened(scope, move |()| callback())
    }
    fn closed(&self, scope: &AppScope, mut callback: Box<dyn FnMut()>) -> Result<()> {
        self.on_closed(scope, move |()| callback())
    }
}

impl TrackOpen for MenuFlyout {
    fn opened(&self, scope: &AppScope, mut callback: Box<dyn FnMut()>) -> Result<()> {
        self.on_opened(scope, move |()| callback())
    }
    fn closed(&self, scope: &AppScope, mut callback: Box<dyn FnMut()>) -> Result<()> {
        self.on_closed(scope, move |()| callback())
    }
}

/// Wires every layer to its button.
pub(crate) fn attach(scope: &AppScope, wb: &Shared, render: &Render, targets: Targets) -> Result<()> {
    popover(scope, wb, render, &targets.popover)?;
    menu(scope, wb, render, &targets.menu)?;
    dialog(scope, wb, render, &targets.dialog, targets.page)?;
    toast(scope, wb, render, &targets.toast, targets.toasts)
}

fn popover(scope: &AppScope, wb: &Shared, render: &Render, button: &Button) -> Result<()> {
    let flyout = Flyout::new()?;
    let body = TextBlock::el()
        .max_width(280.0)
        .text_wrapping(TextWrapping::Wrap)
        .text("A Fluent flyout. Click outside it or press Esc to close it.")
        .build(scope)?;
    flyout.set_content(&body)?;
    flyout.set_placement(PlacementMode::BottomEdgeAlignedLeft)?;
    track(scope, &flyout, wb, render, |g, open| g.popover_open = open)?;
    let base: FlyoutBase = flyout.upcast();
    button.set_flyout(Some(&base))
}

fn menu(scope: &AppScope, wb: &Shared, render: &Render, button: &Button) -> Result<()> {
    let flyout = MenuFlyout::new()?;
    let items = flyout.items()?;
    for (at, name) in gallery::MENU.iter().enumerate() {
        let (w, r) = (wb.clone(), render.clone());
        let item = MenuItem::el()
            .header(*name)
            .on_click(move |()| {
                with_gallery(&w, &r, |g| {
                    g.menu_choice = Some(at);
                    g.menu_open = false;
                });
            })
            .build(scope)?;
        items.add(&item)?;
    }
    flyout.set_placement(PlacementMode::BottomEdgeAlignedLeft)?;
    track(scope, &flyout, wb, render, |g, open| g.menu_open = open)?;
    let base: FlyoutBase = flyout.upcast();
    button.set_flyout(Some(&base))
}

fn dialog(scope: &AppScope, wb: &Shared, render: &Render, button: &Button, page: Grid) -> Result<()> {
    let flyout = Flyout::new()?;
    let (save, cancel) = (flyout.clone(), flyout.clone());
    let body = StackPanel::el()
        .orientation(Orientation::Vertical)
        .spacing(12.0)
        .width(360.0)
        .child(TextBlock::el().font_size(20.0).text("Save changes?"))
        .child(TextBlock::el().text_wrapping(TextWrapping::Wrap).text("The note has edits that are not in the Inbox yet."))
        .child(
            StackPanel::el()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .child(Button::el().content("Save").on_click(move |_| save.hide()))
                .child(Button::el().content("Cancel").on_click(move |_| cancel.hide())),
        )
        .build(scope)?;
    flyout.set_content(&body)?;
    flyout.set_placement(PlacementMode::Center)?;
    flyout.set_show_mode(FlyoutShowMode::Standard)?;
    track(scope, &flyout, wb, render, |g, open| g.modal_open = open)?;
    button.on_click(scope, move |()| flyout.show_at_with_control(&page))
}

fn toast(scope: &AppScope, wb: &Shared, render: &Render, button: &Button, toasts: WindowNotificationManager) -> Result<()> {
    let (wb, render) = (wb.clone(), render.clone());
    button.on_click(scope, move |()| {
        with_gallery(&wb, &render, |g| g.notify("Saved to Inbox"));
        let text = wb.borrow().gallery.toast.clone().unwrap_or_default();
        let (w, r) = (wb.clone(), render.clone());
        let card = Notification::new("PulseBench", text).on_close(move || with_gallery(&w, &r, |g| g.toast = None));
        toasts.show_with_i_notification(&card)
    })
}

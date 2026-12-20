//! PulseBench Workbench on BUI (Blender's UI engine as a standalone C kit, gpui-style Rust builders).
//!
//! One view entity owns the shared [`Workbench`]; listeners mutate it and call `cx.notify()`, so BUI
//! redraws only on input or a finished autosave. Lists use BUI's `uniform_list`, which builds only the
//! rows in view (Blender's spreadsheet math). Renderer: the GPU (Direct3D 11) by default here;
//! `BUI_GPU=0` selects the CPU software raster and `BUI_GPU_API=d3d12` Direct3D 12, for comparison.
#![windows_subsystem = "windows"]

mod pages;

use std::cell::Cell;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};

use blenderui::prelude::*;
use pulsebench_fluent::Icon;
use pulsebench_core::app::AUTOSAVE_CHECK_DELAY;
use pulsebench_core::{action_for, Effect, Page, Workbench};

/// Window title; the benchmark and the material helper find the window by it.
pub const TITLE: &str = "PulseBench Workbench (BUI)";

thread_local! {
    /// The view the autosave wake-up updates; set once the window opens.
    static VIEW: Cell<Option<WeakEntity<Bench>>> = const { Cell::new(None) };
}

/// The Workbench view.
pub struct Bench {
    /// Shared state and storage.
    pub wb: Workbench,
    /// Editor body of the open note.
    pub body: String,
    /// Title field of the open note.
    pub title: String,
    /// Note search text.
    pub search: String,
    /// Data Lab filter text.
    pub filter: String,
    /// Wakes the autosave thread after an edit.
    saver: Sender<()>,
    presented: bool,
}

impl Bench {
    fn new(wb: Workbench, saver: Sender<()>) -> Self {
        let mut bench = Self { wb, body: String::new(), title: String::new(), search: String::new(),
            filter: String::new(), saver, presented: false };
        if let Some(id) = bench.wb.current.as_ref().map(|h| h.id.clone()) {
            let body = bench.wb.open_note(&id);
            bench.load(body);
        }
        bench
    }

    /// Shows `body` (when a note opened) and the open note's title.
    pub fn load(&mut self, body: Option<String>) {
        if let Some(body) = body {
            self.body = body;
        }
        self.title = self.wb.current.as_ref().map(|h| h.title.clone()).unwrap_or_default();
    }

    /// Records an editor change and arms the autosave wake-up.
    pub fn edited(&mut self, body: String) {
        self.body.clone_from(&body);
        self.wb.edited(body);
        // A closed channel only means the app is ending; the close hook flushes.
        let _ = self.saver.send(());
    }

    fn shortcut(&mut self, e: &KeyDownEvent) -> bool {
        let m = e.keystroke.modifiers;
        if e.keystroke.key == "Escape" {
            return self.wb.gallery.dismiss_top();
        }
        if m.alt || !m.control {
            return false;
        }
        let key = match e.keystroke.key.as_str() {
            "Return" | "KP_Enter" => '\n',
            k if k.chars().count() == 1 => k.chars().next().unwrap_or(' '),
            _ => return false,
        };
        let Some(action) = action_for(key, true, m.shift) else { return false };
        let dark = self.wb.dark;
        if let Effect::OpenEditor(body) = self.wb.apply(action) {
            self.load(Some(body));
        }
        if dark != self.wb.dark {
            self.sync_material();
        }
        true
    }

    /// Applies the saved Mica and theme to this window.
    pub fn sync_material(&mut self) {
        let detail = pulsebench_material::apply_material(TITLE, pulsebench_material::chosen_material(&self.wb), self.wb.dark, false);
        self.wb.material_applied(detail);
    }
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.presented {
            if window.presented_frames() > 0 {
                self.presented = true;
                self.sync_material();
                self.wb.frame_presented("frame-presented");
            } else {
                window.request_animation_frame();
            }
        }
        let t = pages::Theme::of(&self.wb);
        let nav = Page::ALL.iter().fold(div().flex().flex_row().gap_1p5(), |row, &page| {
            row.child(pages::nav_button(Icon::page_glyph(page as usize), page.label(), page == self.wb.page, &t)
                .on_click(cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                    this.wb.show(page);
                    cx.notify();
                })))
        });
        let body = match self.wb.page {
            Page::Notes => pages::notes(self, &t, cx),
            Page::Tasks => pages::tasks(self, &t, cx),
            Page::Data => pages::data(self, &t, cx),
            Page::Settings => pages::settings(self, &t, cx),
            Page::Controls => pages::controls(self, &t, cx),
        };
        let pad = if self.wb.compact { 8.0 } else { 16.0 };
        // Pinned to the window's edges: a percentage size would follow the page body, which keeps its default
        // margin and only grows to its content. color-scheme themes the native checkboxes, inputs and scrollbars.
        let scheme = if self.wb.dark { "dark" } else { "light" };
        div().flex().flex_col().gap_3().p(px(pad)).bg(t.bg).text_color(t.text)
            .css("position", "fixed").css("top", "0").css("left", "0").css("right", "0").css("bottom", "0")
            .css("box-sizing", "border-box").css("overflow", "hidden").css("color-scheme", scheme)
            .font_family("Segoe UI Variable Text").text_size(px(self.wb.text_size(14.0)))
            .on_key_down(cx.listener(|this: &mut Self, e: &KeyDownEvent, _, cx| {
                if this.shortcut(e) {
                    cx.notify();
                }
            }))
            .child(nav)
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
            .child(pages::label(&self.wb.status, t.muted))
    }
}

/// Waits for edits and wakes the UI thread [`AUTOSAVE_CHECK_DELAY`] after the last one; blocked, not
/// polling, while nothing is typed.
fn autosave_thread(edits: mpsc::Receiver<()>, ui: UiSender) {
    while edits.recv().is_ok() {
        loop {
            match edits.recv_timeout(AUTOSAVE_CHECK_DELAY) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let posted = ui.send(|cx| {
            let Some(view) = VIEW.with(Cell::get) else { return };
            view.update(cx, |this, cx| {
                if this.wb.tick() {
                    cx.notify();
                }
                if this.wb.has_unsaved() {
                    let _ = this.saver.send(());
                }
            });
        });
        if !posted {
            return;
        }
    }
}

fn main() {
    let wb = match Workbench::open("bui") {
        Ok(wb) => wb,
        Err(err) => {
            eprintln!("pulsebench-bui: cannot open the workbench: {err}");
            std::process::exit(1);
        }
    };
    pulsebench_tray::start(TITLE, TITLE, wb.tray_switch());
    Application::new().gpu(true).run(move |cx| {
        let (saver, edits) = mpsc::channel();
        let ui = cx.ui_sender();
        std::thread::Builder::new().name("autosave".into()).spawn(move || autosave_thread(edits, ui)).ok();
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(1120.0), px(780.0)),
            })),
            titlebar: Some(TitlebarOptions { title: Some(TITLE.into()) }),
            window_min_size: Some(size(px(720.0), px(520.0))),
            ..Default::default()
        };
        let Ok(handle) = cx.open_window(opts, move |_, cx| cx.new(|_| Bench::new(wb, saver))) else {
            eprintln!("pulsebench-bui: cannot open the window");
            std::process::exit(1);
        };
        let view = handle.root().downgrade();
        VIEW.with(|v| v.set(Some(view)));
        cx.on_window_closed(move |_, cx| {
            view.update(cx, |this, _| this.wb.flush());
        });
    });
}

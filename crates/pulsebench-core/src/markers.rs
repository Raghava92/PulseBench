//! Minimal marker events a contender emits for the hub.
//!
//! One JSON line per event is appended to the file named by
//! `PULSEBENCH_MARKERS`. `t_us` is monotonic time since this process created
//! the emitter. The hub retains its own event receipt timing. On Windows,
//! `qpc_ticks` and `pid` also allow the resource monitor to align events
//! with the system performance counter. With the variable unset, emitting is a no-op.

use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::time::Instant;

pub const MARKERS_ENV: &str = "PULSEBENCH_MARKERS";

pub const EV_PROCESS_START: &str = "process_start";
pub const EV_FIRST_FRAME: &str = "first_frame";
pub const EV_INTERACTIVE: &str = "interactive";
pub const EV_SEARCH: &str = "search";
pub const EV_SAVED: &str = "saved";
/// A keyboard action was applied; `detail` is its name, `n` counts actions.
pub const EV_ACTION: &str = "action";
/// A note was opened; `detail` is its id, `n` its Markdown block count.
pub const EV_PREVIEW: &str = "preview";
/// The Data Lab order changed; `detail` is `key:asc|desc:first id`, `n` the row count.
pub const EV_TABLE: &str = "table";
/// A controls-tour step ran; `detail` is `step|summary`, `n` the step count.
pub const EV_TOUR: &str = "tour";
/// Escape was pressed with no modifier: detail is the gallery summary after
/// it, `n` is 1 while the dialog is still open.
pub const EV_ESCAPE: &str = "escape";
/// The window material was applied (stage 5); `detail` is one of the
/// `MATERIAL_*` values, `n` is 1 when the Mica setting is on.
pub const EV_MATERIAL: &str = "material";
/// The notification-area icon; the detail is one of the `TRAY_*` values.
pub const EV_TRAY: &str = "tray";
/// Tray marker detail: the icon is in the notification area.
pub const TRAY_ICON: &str = "icon";
/// Tray marker detail: the minimised window is hidden to the tray.
pub const TRAY_HIDDEN: &str = "hidden";
/// Tray marker detail: the window is shown again from the icon.
pub const TRAY_RESTORED: &str = "restored";

/// Mica requested from DWM and the client area lets it show through.
pub const MATERIAL_MICA: &str = "mica";
/// Mica requested from DWM, but the toolkit's surface is opaque, so only the
/// title bar shows it.
pub const MATERIAL_TITLE_BAR: &str = "mica-title-bar";
/// The Mica setting is off: the toolkit's own opaque background.
pub const MATERIAL_NEUTRAL: &str = "neutral";
/// The Mica setting is on but nothing could be applied (no window handle,
/// DWM refused, or Windows before 11 22H2).
pub const MATERIAL_UNAVAILABLE: &str = "unavailable";

#[derive(Serialize)]
struct Line<'a> {
    ev: &'a str,
    pid: u32,
    qpc_ticks: Option<i64>,
    t_us: u64,
    detail: &'a str,
    n: i64,
}

pub struct Markers {
    file: Option<File>,
    start: Instant,
}

impl Markers {
    pub fn from_env() -> Self {
        let file = std::env::var_os(MARKERS_ENV)
            .filter(|path| !path.is_empty())
            .and_then(|path| OpenOptions::new().create(true).append(true).open(path).ok());
        Self {
            file,
            start: Instant::now(),
        }
    }

    /// An emitter that never writes, whatever the environment says.
    pub fn disabled() -> Self {
        Self {
            file: None,
            start: Instant::now(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.file.is_some()
    }

    /// `detail` is free text (for example the query); `n` is a count.
    pub fn emit(&mut self, ev: &str, detail: &str, n: i64) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        let line = Line {
            ev,
            pid: std::process::id(),
            qpc_ticks: crate::benchmark_clock::ticks(),
            t_us: u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX),
            detail,
            n,
        };
        if let Ok(mut text) = serde_json::to_string(&line) {
            text.push('\n');
            // A lost marker fails the hub's gate visibly; it must never
            // disturb the application itself.
            let _ = file.write_all(text.as_bytes());
        }
    }
}

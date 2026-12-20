//! Stage 9: a notification-area (tray) icon for a contender's own window.
//!
//! [`start`] spawns one thread that owns a hidden window, the icon and a
//! WinEvent hook. It touches only the contender's top-level window, found by
//! title prefix, so it behaves the same under every toolkit:
//! - minimising while the switch is on hides the window and its taskbar
//!   button;
//! - a click on the icon, or "Open" in its menu, shows and restores it;
//! - "Exit" in its menu sends the window `WM_CLOSE`.
//!
//! It emits `EV_TRAY` markers (`TRAY_ICON`, `TRAY_HIDDEN`, `TRAY_RESTORED`).
//! Every call into the window is asynchronous, so a busy UI thread never
//! blocks the tray thread.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Class name of the tray's hidden window; the hub finds it by this name.
pub const TRAY_CLASS: &str = "PulseBenchTray";
/// The message the icon sends to the tray window (`WM_APP + 0x50`); its
/// `lParam` is the mouse message, as with notify-icon version 0.
pub const TRAY_CALLBACK: u32 = 0x8000 + 0x50;

/// Starts the tray for this process's window whose title starts with
/// `title_prefix`. `switch` is the minimise-to-tray setting
/// (`Workbench::tray_switch`), read at every minimise. Returns at once; the
/// icon appears once that window is shown. On other systems, or if the
/// thread cannot start, it does nothing.
pub fn start(title_prefix: &str, tooltip: &str, switch: Arc<AtomicBool>) {
    #[cfg(windows)]
    imp::spawn(title_prefix.to_owned(), tooltip.to_owned(), switch);
    #[cfg(not(windows))]
    let _ = (title_prefix, tooltip, switch);
}

#[cfg(windows)]
mod imp;

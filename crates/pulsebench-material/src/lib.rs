//! Stage 5 window material: the Windows 11 DWM Mica backdrop and the dark
//! title bar, applied to a contender's own top-level window.
//!
//! For toolkits without their own Mica switch. DWM draws Mica behind the
//! window; it shows through only where the toolkit's surface is transparent.
//! With an opaque surface only the title bar shows it, and the contender must
//! report `MATERIAL_TITLE_BAR`, not `MATERIAL_MICA`.
//!
//! Every function is safe to call from the UI thread at any time; on other
//! systems they return `MaterialError::Unsupported`.

use std::fmt;

/// `DWM_SYSTEMBACKDROP_TYPE` values, as read back by [`backdrop_type`].
pub const BACKDROP_AUTO: i32 = 0;
/// No system backdrop.
pub const BACKDROP_NONE: i32 = 1;
/// Mica (`DWMSBT_MAINWINDOW`).
pub const BACKDROP_MICA: i32 = 2;
/// Acrylic (`DWMSBT_TRANSIENTWINDOW`).
pub const BACKDROP_ACRYLIC: i32 = 3;
/// Mica Alt (`DWMSBT_TABBEDWINDOW`).
pub const BACKDROP_MICA_ALT: i32 = 4;

/// Why the material could not be applied or read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterialError {
    /// No visible, titled, unowned window of this process was found.
    NoWindow,
    /// A DWM call failed; `attribute` is the `DWMWINDOWATTRIBUTE` (0 for
    /// `DwmExtendFrameIntoClientArea`), `hresult` the returned code.
    Dwm { attribute: u32, hresult: i32 },
    /// Not Windows.
    Unsupported,
}

impl fmt::Display for MaterialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWindow => write!(f, "no top-level window of this process"),
            Self::Dwm { attribute, hresult } => {
                write!(f, "DWM call for attribute {attribute} failed: HRESULT {hresult:#010x}")
            }
            Self::Unsupported => write!(f, "window materials need Windows 11"),
        }
    }
}

impl std::error::Error for MaterialError {}

/// What to ask DWM for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    /// Mica backdrop on (`BACKDROP_MICA`) or off (`BACKDROP_NONE`).
    pub mica: bool,
    /// Dark title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`).
    pub dark: bool,
    /// Extend the frame over the whole client area so a transparent toolkit
    /// surface shows the backdrop. Only for toolkits whose surface has alpha.
    pub extend_frame: bool,
}

/// The visible, titled, unowned top-level window of process `pid` whose
/// title starts with `title_prefix`, as a raw `HWND`.
pub fn window_of_process(pid: u32, title_prefix: &str) -> Option<isize> {
    imp::window_of_process(pid, title_prefix)
}

/// [`window_of_process`] for the calling process.
pub fn own_window(title_prefix: &str) -> Option<isize> {
    window_of_process(std::process::id(), title_prefix)
}

/// Applies `request` to `hwnd`. The dark title bar is set first and its
/// failure is not fatal (it is cosmetic); a failed backdrop call is.
pub fn apply(hwnd: isize, request: Request) -> Result<(), MaterialError> {
    imp::apply(hwnd, request, BACKDROP_MICA)
}

/// [`apply_setting`] for any system backdrop: `backdrop` is `BACKDROP_MICA`,
/// `BACKDROP_MICA_ALT` or `BACKDROP_ACRYLIC` while on, or `BACKDROP_NONE`.
/// The detail is `MATERIAL_MICA`/`MATERIAL_TITLE_BAR` when DWM holds the
/// requested backdrop, as for Mica.
pub fn apply_backdrop(title_prefix: &str, backdrop: i32, dark: bool, client_alpha: bool) -> &'static str {
    use pulsebench_core::markers::{MATERIAL_MICA, MATERIAL_NEUTRAL, MATERIAL_TITLE_BAR, MATERIAL_UNAVAILABLE};
    let on = backdrop != BACKDROP_NONE && backdrop != BACKDROP_AUTO;
    let request = Request { mica: on, dark, extend_frame: client_alpha };
    let applied = own_window(title_prefix)
        .ok_or(MaterialError::NoWindow)
        .and_then(|hwnd| imp::apply(hwnd, request, backdrop).map(|()| hwnd))
        .and_then(backdrop_type)
        .is_ok_and(|held| held == backdrop);
    match (on, applied, client_alpha) {
        (false, _, _) => MATERIAL_NEUTRAL,
        (true, false, _) => MATERIAL_UNAVAILABLE,
        (true, true, true) => MATERIAL_MICA,
        (true, true, false) => MATERIAL_TITLE_BAR,
    }
}

/// Finds this process's window by title prefix and applies `request` to it;
/// returns the handle used. `NoWindow` while the window is not yet shown, so
/// a contender calls it after its first frame.
pub fn apply_to_own_window(title_prefix: &str, request: Request) -> Result<isize, MaterialError> {
    let hwnd = own_window(title_prefix).ok_or(MaterialError::NoWindow)?;
    apply(hwnd, request)?;
    Ok(hwnd)
}

/// Applies the Mica and theme settings to this process's window and returns
/// the `pulsebench_core::markers::MATERIAL_*` detail to report.
///
/// `client_alpha` says whether the toolkit's surface is transparent where
/// the app paints a translucent background, as proven by a screenshot; it
/// selects `MATERIAL_MICA` over `MATERIAL_TITLE_BAR`. With `mica` off the
/// backdrop is reset and the result is `MATERIAL_NEUTRAL` whatever DWM says.
/// Any failure with `mica` on gives `MATERIAL_UNAVAILABLE`.
pub fn apply_setting(title_prefix: &str, mica: bool, dark: bool, client_alpha: bool) -> &'static str {
    use pulsebench_core::markers::{MATERIAL_MICA, MATERIAL_NEUTRAL, MATERIAL_TITLE_BAR, MATERIAL_UNAVAILABLE};
    let request = Request { mica, dark, extend_frame: client_alpha };
    let applied = apply_to_own_window(title_prefix, request)
        .and_then(backdrop_type)
        .is_ok_and(|held| held == BACKDROP_MICA);
    match (mica, applied, client_alpha) {
        (false, _, _) => MATERIAL_NEUTRAL,
        (true, false, _) => MATERIAL_UNAVAILABLE,
        (true, true, true) => MATERIAL_MICA,
        (true, true, false) => MATERIAL_TITLE_BAR,
    }
}

/// Sets only the dark-mode attribute of this process's window, leaving its backdrop alone. Mica and
/// Acrylic take their light or dark tint from it, so a toolkit that owns the backdrop (NSH) but follows
/// the system appearance calls this when the app theme changes.
pub fn set_own_window_dark(title_prefix: &str, dark: bool) -> Result<(), MaterialError> {
    let hwnd = own_window(title_prefix).ok_or(MaterialError::NoWindow)?;
    imp::set_dark(hwnd, dark)
}

/// The `DWMWA_SYSTEMBACKDROP_TYPE` DWM holds for `hwnd` (any process).
pub fn backdrop_type(hwnd: isize) -> Result<i32, MaterialError> {
    imp::backdrop_type(hwnd)
}

/// The window material a contender offers in Settings, shared by every toolkit so all of them name and
/// store the same four choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowMaterial {
    /// The toolkit's opaque theme background; DWM draws no backdrop.
    #[default]
    Solid,
    /// Mica (`DWMSBT_MAINWINDOW`), for long-lived windows.
    Mica,
    /// Mica Alt (`DWMSBT_TABBEDWINDOW`), stronger tint for tabbed or layered hierarchy.
    MicaAlt,
    /// Desktop Acrylic (`DWMSBT_TRANSIENTWINDOW`), meant for transient surfaces.
    Acrylic,
}

impl WindowMaterial {
    /// Every choice, in Settings order.
    pub const ALL: [Self; 4] = [Self::Solid, Self::Mica, Self::MicaAlt, Self::Acrylic];

    /// The label shown in Settings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Mica => "Mica",
            Self::MicaAlt => "Mica Alt",
            Self::Acrylic => "Acrylic",
        }
    }

    /// The value stored in a toolkit setting.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Mica => "mica",
            Self::MicaAlt => "micaalt",
            Self::Acrylic => "acrylic",
        }
    }

    /// The choice stored as `key`; an unknown or missing value is `None`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }

    /// The material for the shared backdrop setting (`on`) and the toolkit's stored kind: Solid while
    /// off, else the stored kind, Mica when none is stored.
    #[must_use]
    pub fn resolve(on: bool, stored: Option<&str>) -> Self {
        match (on, stored.and_then(Self::from_key)) {
            (false, _) | (true, Some(Self::Solid)) => Self::Solid,
            (true, Some(kind)) => kind,
            (true, None) => Self::Mica,
        }
    }

    /// The `DWM_SYSTEMBACKDROP_TYPE` value DWM must hold for this material.
    #[must_use]
    pub const fn dwm(self) -> i32 {
        match self {
            Self::Solid => BACKDROP_NONE,
            Self::Mica => BACKDROP_MICA,
            Self::MicaAlt => BACKDROP_MICA_ALT,
            Self::Acrylic => BACKDROP_ACRYLIC,
        }
    }
}

/// Toolkit setting under which a contender stores its material kind while the backdrop setting is on.
pub const MATERIAL_SETTING: &str = "material";

/// The material `wb`'s settings ask for: Solid while the backdrop setting is off, else the kind stored
/// under [`MATERIAL_SETTING`], Mica when none is stored.
#[must_use]
pub fn chosen_material(wb: &pulsebench_core::Workbench) -> WindowMaterial {
    WindowMaterial::resolve(wb.mica, wb.toolkit_setting(MATERIAL_SETTING).as_deref())
}

/// Saves `material` as `wb`'s choice: Solid turns the backdrop setting off; any other kind turns it on
/// and stores the kind. Applying it to the window is the caller's next step.
pub fn choose_material(wb: &mut pulsebench_core::Workbench, material: WindowMaterial) {
    wb.set_mica(material != WindowMaterial::Solid);
    if material != WindowMaterial::Solid {
        wb.set_toolkit_setting(MATERIAL_SETTING, material.key());
    }
}
/// [`apply_backdrop`] for a [`WindowMaterial`]: sets it on this process's window and reports the
/// `MATERIAL_*` detail from DWM's read-back, never from the call's return alone.
pub fn apply_material(title_prefix: &str, material: WindowMaterial, dark: bool, client_alpha: bool) -> &'static str {
    apply_backdrop(title_prefix, material.dwm(), dark, client_alpha)
}
#[cfg(windows)]
mod imp {
    use super::{MaterialError, Request, BACKDROP_NONE};
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{BOOL, FALSE, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::Graphics::Gdi::{FillRect, GetStockObject, GetWindowDC, ReleaseDC, BLACK_BRUSH, HBRUSH};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    use windows_sys::Win32::UI::Controls::MARGINS;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        SetClassLongPtrW, GCLP_HBRBACKGROUND, GW_OWNER, SIZE_MINIMIZED, WM_SIZE,
    };

    /// Longest title compared, in UTF-16 units.
    const TITLE_MAX: usize = 256;

    /// State shared with the enumeration callback for one `EnumWindows` call.
    struct Search {
        pid: u32,
        prefix: Vec<u16>,
        found: HWND,
    }

    /// `EnumWindows` callback.
    ///
    /// # Safety
    /// `lparam` must be the address of a `Search` that stays alive and
    /// exclusively borrowed for the call; `window_of_process` guarantees it.
    // SAFETY: the caller upholds the `# Safety` section above.
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: per the `# Safety` section, `lparam` is a live `&mut Search`.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: `hwnd` comes from the enumeration; `pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != search.pid {
            return TRUE;
        }
        // SAFETY: a plain query on a handle given by the enumeration.
        let shown = unsafe { IsWindowVisible(hwnd) } != FALSE;
        // SAFETY: a plain query on a handle given by the enumeration.
        let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
        if !shown || !owner.is_null() {
            return TRUE;
        }
        let mut title = [0u16; TITLE_MAX];
        // SAFETY: the buffer is TITLE_MAX units long and that length is passed.
        let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), TITLE_MAX as i32) };
        let len = usize::try_from(len).unwrap_or(0).min(TITLE_MAX);
        let title = &title[..len];
        if len > 0 && title.starts_with(&search.prefix) {
            search.found = hwnd;
            return FALSE;
        }
        TRUE
    }

    pub(super) fn window_of_process(pid: u32, title_prefix: &str) -> Option<isize> {
        let mut search = Search {
            pid,
            prefix: title_prefix.encode_utf16().collect(),
            found: std::ptr::null_mut(),
        };
        // SAFETY: `visit` only dereferences `lparam` as `&mut Search`, and
        // `search` outlives this synchronous call. The return value only says
        // whether the enumeration was stopped early, which `found` records.
        unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
        (!search.found.is_null()).then_some(search.found as isize)
    }

    fn set_i32(hwnd: isize, attribute: u32, value: i32) -> Result<(), MaterialError> {
        // SAFETY: `value` is a live i32 and its exact size is passed; DWM
        // validates the handle and returns an error code for a bad one.
        let hresult = unsafe {
            DwmSetWindowAttribute(
                hwnd as HWND,
                attribute,
                (&value as *const i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            )
        };
        if hresult < 0 {
            return Err(MaterialError::Dwm { attribute, hresult });
        }
        Ok(())
    }

    pub(super) fn set_dark(hwnd: isize, dark: bool) -> Result<(), MaterialError> {
        set_i32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, i32::from(dark))
    }

    /// `backdrop` is the `DWM_SYSTEMBACKDROP_TYPE` used while `request.mica` is on.
    pub(super) fn apply(hwnd: isize, request: Request, backdrop: i32) -> Result<(), MaterialError> {
        // Cosmetic: older builds reject the attribute; Mica still decides.
        let _ = set_i32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, i32::from(request.dark));
        let inset = if request.mica && request.extend_frame { -1 } else { 0 };
        let margins = MARGINS {
            cxLeftWidth: inset,
            cxRightWidth: inset,
            cyTopHeight: inset,
            cyBottomHeight: inset,
        };
        // SAFETY: `margins` is a live MARGINS for the call; DWM validates the handle.
        let hresult = unsafe { DwmExtendFrameIntoClientArea(hwnd as HWND, &margins) };
        if hresult < 0 {
            return Err(MaterialError::Dwm { attribute: 0, hresult });
        }
        if request.mica && request.extend_frame {
            clear_redirection_surface(hwnd as HWND);
            // Again after every resize: maximising kept the previous size's frame on that surface, seen as a
            // ghost or a stale strip behind the content (Slint and CUI screenshots, 17 Dec). Adding the
            // same subclass twice only updates it.
            // SAFETY: `hwnd` is a window of this thread's process; `on_resize` matches SUBCLASSPROC.
            unsafe { SetWindowSubclass(hwnd as HWND, Some(on_resize), RESIZE_SUBCLASS, 0) };
        }
        let kind = if request.mica { backdrop } else { BACKDROP_NONE };
        set_i32(hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32, kind)
    }

    /// Subclass id for [`on_resize`].
    const RESIZE_SUBCLASS: usize = 0x5042_4D41;

    /// Lets the window handle `WM_SIZE` first, then clears its GDI surface for the new size.
    ///
    /// # Safety
    /// Called by the system with the arguments of a message for a subclassed window.
    // SAFETY: the caller upholds the `# Safety` section above.
    unsafe extern "system" fn on_resize(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
        // SAFETY: forwards this message, unchanged, to the next handler in the chain.
        let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if msg == WM_SIZE && wparam != SIZE_MINIMIZED as WPARAM {
            clear_redirection_surface(hwnd);
        }
        result
    }

    /// Paints the window's GDI surface black, which DWM shows as clear once the frame is extended.
    ///
    /// A composition-rendered app draws above that surface, and the surface still held the first erase
    /// (the class brush, white or grey) at the window's starting size: over a backdrop it showed as a
    /// rectangle behind the content (egui and AwAUI screenshots, 17 Dec). The class brush becomes black
    /// too, so later erases stay clear.
    fn clear_redirection_surface(hwnd: HWND) {
        // SAFETY: a stock object is owned by the system and never freed by the caller.
        let brush = unsafe { GetStockObject(BLACK_BRUSH) } as HBRUSH;
        if brush.is_null() {
            return;
        }
        // SAFETY: `hwnd` names a window of this process; the stock brush outlives the class.
        unsafe { SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush as isize) };
        // The whole window, frame included: an app that draws its own frame left the first erase showing
        // as an outline at the starting size (AwAUI screenshot, 17 Dec).
        let mut bounds = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: `bounds` is a live out pointer for the call.
        if unsafe { GetWindowRect(hwnd, &mut bounds) } == FALSE {
            return;
        }
        let rect = RECT { left: 0, top: 0, right: bounds.right - bounds.left, bottom: bounds.bottom - bounds.top };
        // SAFETY: the DC is released below on the same thread; a null DC is checked first.
        let dc = unsafe { GetWindowDC(hwnd) };
        if dc.is_null() {
            return;
        }
        // SAFETY: `dc` is live until released and `rect` lies in its window coordinates.
        unsafe { FillRect(dc, &rect, brush) };
        // SAFETY: `dc` came from `GetWindowDC` for this same window.
        unsafe { ReleaseDC(hwnd, dc) };
    }

    pub(super) fn backdrop_type(hwnd: isize) -> Result<i32, MaterialError> {
        let mut value = 0i32;
        // SAFETY: `value` is a live i32 out buffer and its exact size is
        // passed; DWM validates the handle.
        let hresult = unsafe {
            DwmGetWindowAttribute(
                hwnd as HWND,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&mut value as *mut i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            )
        };
        if hresult < 0 {
            return Err(MaterialError::Dwm { attribute: DWMWA_SYSTEMBACKDROP_TYPE as u32, hresult });
        }
        Ok(value)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{MaterialError, Request};

    pub(super) fn window_of_process(_pid: u32, _title_prefix: &str) -> Option<isize> {
        None
    }

    pub(super) fn apply(_hwnd: isize, _request: Request, _backdrop: i32) -> Result<(), MaterialError> {
        Err(MaterialError::Unsupported)
    }

    pub(super) fn set_dark(_hwnd: isize, _dark: bool) -> Result<(), MaterialError> {
        Err(MaterialError::Unsupported)
    }

    pub(super) fn backdrop_type(_hwnd: isize) -> Result<i32, MaterialError> {
        Err(MaterialError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn material_resolves_from_setting_and_key() {
        assert_eq!(WindowMaterial::resolve(false, Some("acrylic")), WindowMaterial::Solid);
        assert_eq!(WindowMaterial::resolve(true, None), WindowMaterial::Mica);
        assert_eq!(WindowMaterial::resolve(true, Some("micaalt")), WindowMaterial::MicaAlt);
        assert_eq!(WindowMaterial::resolve(true, Some("bogus")), WindowMaterial::Mica);
        assert_eq!(WindowMaterial::Acrylic.dwm(), BACKDROP_ACRYLIC);
        for m in WindowMaterial::ALL {
            assert_eq!(WindowMaterial::from_key(m.key()), Some(m));
        }
    }
    use super::*;

    #[test]
    fn a_process_without_windows_has_none() {
        // The test runner has no top-level window with this title.
        assert_eq!(own_window("PulseBench Workbench ("), None);
        let request = Request { mica: true, dark: true, extend_frame: false };
        assert_eq!(
            apply_to_own_window("PulseBench Workbench (", request),
            Err(MaterialError::NoWindow)
        );
    }

    #[test]
    fn errors_read_plainly() {
        let e = MaterialError::Dwm { attribute: 38, hresult: -2147024809 };
        assert_eq!(e.to_string(), "DWM call for attribute 38 failed: HRESULT 0x80070057");
    }
}

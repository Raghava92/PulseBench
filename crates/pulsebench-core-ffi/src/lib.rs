//! C ABI over `pulsebench_core::Workbench`.
//!
//! Contract, for every function (the C header repeats it):
//! - Calling convention: `extern "C"`. All calls for one handle come from
//!   one thread, the UI thread; a handle is never shared across threads.
//! - Strings in: NUL-terminated UTF-8, borrowed for the call only. Invalid
//!   UTF-8 or a null pointer is treated as the empty string.
//! - Strings out: copied into a caller-owned buffer of the stated capacity,
//!   always NUL-terminated when the capacity is non-zero, truncated on a
//!   character boundary. The return value is the full length in bytes
//!   (without the NUL), so `returned >= capacity` means truncation.
//! - Ownership: `pb_open` allocates the handle with Rust's allocator and
//!   only `pb_close` may free it. No other pointer changes owner.
//! - Errors: no function panics across the boundary on valid pointers;
//!   failures are reported by return code and by `pb_status`.
//!
//! The safe Rust behind this boundary does not make the C caller safe: a
//! wrong capacity or a dangling handle is undefined behaviour.

use pulsebench_core::table::{money, score, SortKey};
use pulsebench_core::app::FONT_SCALES;
use pulsebench_core::gallery::{self, Gallery};
use pulsebench_core::shortcut::action_for;
use pulsebench_core::{Effect, Page, Status, TaskFilter, Workbench};
use std::ffi::{c_char, c_int, CStr};

/// Success.
pub const PB_OK: c_int = 0;
/// A required pointer was null, or an index or code was out of range.
pub const PB_INVALID: c_int = 1;
/// The operation failed; `pb_status` holds the reason.
pub const PB_FAILED: c_int = 2;
/// The caller's buffer cannot hold the whole text; nothing was opened.
pub const PB_TOO_SMALL: c_int = 3;
/// `pb_shortcut`: the key is not one of the contract's chords.
pub const PB_NOT_SHORTCUT: c_int = 4;
/// `pb_shortcut`: a note was opened; its body is in the buffer.
pub const PB_OPENED: c_int = 5;

/// The opaque handle C holds. Created by `pb_open`, freed by `pb_close`.
pub struct PbWorkbench {
    wb: Workbench,
    visible: Vec<usize>,
    /// The (mica, dark) pair last applied to the window (stage 5).
    material: Option<(bool, bool)>,
}

/// One notes-list entry as fixed-size, NUL-terminated UTF-8 fields.
#[repr(C)]
pub struct PbNoteHead {
    /// Note id, for `pb_open_note`.
    pub id: [c_char; 16],
    /// Title, truncated to fit.
    pub title: [c_char; 160],
    /// Folder name.
    pub folder: [c_char; 32],
}

/// One task as fixed-size, NUL-terminated UTF-8 fields.
#[repr(C)]
pub struct PbTask {
    /// The task's row in the full task list; pass it to the task setters.
    pub index: usize,
    /// Title, truncated to fit.
    pub title: [c_char; 160],
    /// Due date, `YYYY-MM-DD`.
    pub due: [c_char; 16],
    /// Priority label.
    pub priority: [c_char; 16],
    /// 1 when done.
    pub done: c_int,
    /// 1 when a reminder is set.
    pub has_reminder: c_int,
}

/// One data row as fixed-size, NUL-terminated UTF-8 fields.
#[repr(C)]
pub struct PbRow {
    /// Row id.
    pub id: u32,
    /// Quantity.
    pub quantity: c_int,
    /// Name, truncated to fit.
    pub name: [c_char; 96],
    /// Category.
    pub category: [c_char; 32],
    /// Region.
    pub region: [c_char; 24],
    /// Amount, formatted `12,345.67`.
    pub amount: [c_char; 32],
    /// Score, formatted `12.345`.
    pub score: [c_char; 16],
}

/// Borrows a C string for the duration of the caller's use.
///
/// # Safety
/// `ptr` must be null or point to a NUL-terminated string that stays valid
/// and unmodified for `'a`.
// SAFETY: the caller upholds the `# Safety` section above.
unsafe fn text<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    // SAFETY: non-null and NUL-terminated per this function's contract.
    let c_text = unsafe { CStr::from_ptr(ptr) };
    c_text.to_str().unwrap_or("")
}

/// Copies `src` into `dst[..cap]`, NUL-terminated, cut on a character
/// boundary. Returns `src.len()`.
///
/// # Safety
/// `dst` must be null or valid for writes of `cap` bytes.
// SAFETY: the caller upholds the `# Safety` section above.
unsafe fn put(dst: *mut c_char, cap: usize, src: &str) -> usize {
    if dst.is_null() || cap == 0 {
        return src.len();
    }
    let mut take = src.len().min(cap - 1);
    while take > 0 && !src.is_char_boundary(take) {
        take -= 1;
    }
    // SAFETY: `take < cap`, `dst` is valid for `cap` bytes per the contract,
    // and a Rust `&str` never overlaps a caller-owned C buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(src.as_ptr(), dst.cast::<u8>(), take);
        *dst.add(take) = 0;
    }
    src.len()
}

fn put_array<const N: usize>(dst: &mut [c_char; N], src: &str) {
    // SAFETY: `dst` is a live array of exactly `N` bytes.
    unsafe {
        put(dst.as_mut_ptr(), N, src);
    }
}

/// The state behind a handle, or `None` for null.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `pb_open`.
// SAFETY: the caller upholds the `# Safety` section above.
unsafe fn state<'a>(handle: *mut PbWorkbench) -> Option<&'a mut PbWorkbench> {
    // SAFETY: null or live and exclusively used by the UI thread, per the
    // contract of this function.
    unsafe { handle.as_mut() }
}

impl PbWorkbench {
    fn refresh_visible(&mut self) {
        self.visible = self.wb.visible_tasks();
    }
}

/// Opens the workbench of `candidate` and stores the handle in `*out`.
/// Returns `PB_OK`, `PB_INVALID` (null `out`) or `PB_FAILED` (the database
/// could not be opened; `*out` is set to null).
///
/// # Safety
/// `candidate` must be null or a NUL-terminated string; `out` must be null
/// or valid for one pointer write.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_open(candidate: *const c_char, out: *mut *mut PbWorkbench) -> c_int {
    if out.is_null() {
        return PB_INVALID;
    }
    // SAFETY: `candidate` is null or NUL-terminated per the contract.
    let name = unsafe { text(candidate) };
    let (handle, code) = match Workbench::open(name) {
        Ok(wb) => {
            let mut boxed = Box::new(PbWorkbench {
                wb,
                visible: Vec::new(),
                material: None,
            });
            boxed.refresh_visible();
            (Box::into_raw(boxed), PB_OK)
        }
        Err(_) => (std::ptr::null_mut(), PB_FAILED),
    };
    // SAFETY: `out` is non-null and valid for one pointer write.
    unsafe { *out = handle };
    code
}

/// Writes any pending edit and frees the handle. Null is ignored. The
/// handle must not be used afterwards.
///
/// # Safety
/// `handle` must be null or a live pointer returned by `pb_open`, and must
/// not be passed to any function again.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_close(handle: *mut PbWorkbench) {
    if handle.is_null() {
        return;
    }
    // SAFETY: the pointer came from `Box::into_raw` in `pb_open` and the
    // caller gives up ownership here.
    let mut boxed = unsafe { Box::from_raw(handle) };
    boxed.wb.flush();
}

/// Reports the first frame to the benchmark hub; later calls do nothing.
///
/// # Safety
/// `handle` per `pb_open`; `how` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_frame_presented(handle: *mut PbWorkbench, how: *const c_char) {
    // SAFETY: `how` is null or NUL-terminated per the contract.
    let how = unsafe { text(how) };
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.frame_presented(how);
    }
}

/// Stage 5: applies the saved Mica and theme settings to the visible window
/// whose title starts with `title_prefix` (title-bar Mica only: CUI's OpenGL
/// surface is opaque) and records the result. Call each frame; it acts only
/// when the settings changed since the last call that found the window.
///
/// # Safety
/// `handle` per `pb_open`; `title_prefix` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_sync_material(handle: *mut PbWorkbench, title_prefix: *const c_char) {
    // SAFETY: `title_prefix` is null or NUL-terminated per the contract.
    let prefix = unsafe { text(title_prefix) };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else { return };
    let want = (s.wb.mica, s.wb.dark);
    if s.material == Some(want) || pulsebench_material::own_window(prefix).is_none() {
        return;
    }
    let detail = pulsebench_material::apply_setting(prefix, want.0, want.1, false);
    s.wb.material_applied(detail);
    s.material = Some(want);
}

/// Applies a chosen system backdrop (`backdrop`: 1 none, 2 Mica, 3 Acrylic, 4 Mica Alt, the
/// `DWM_SYSTEMBACKDROP_TYPE` values) and the saved theme to the window whose title starts with
/// `title_prefix`, and records the result. `client_alpha` is 1 when the toolkit's surface lets the
/// backdrop show through the client area. Call after the first frame and whenever the choice changes.
///
/// # Safety
/// `handle` per `pb_open`; `title_prefix` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_sync_backdrop(
    handle: *mut PbWorkbench,
    title_prefix: *const c_char,
    backdrop: c_int,
    client_alpha: c_int,
) {
    // SAFETY: `title_prefix` is null or NUL-terminated per the contract.
    let prefix = unsafe { text(title_prefix) };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else { return };
    let kind = match backdrop {
        pulsebench_material::BACKDROP_MICA | pulsebench_material::BACKDROP_ACRYLIC | pulsebench_material::BACKDROP_MICA_ALT => backdrop,
        _ => pulsebench_material::BACKDROP_NONE,
    };
    let detail = pulsebench_material::apply_backdrop(prefix, kind, s.wb.dark, client_alpha != 0);
    s.wb.material_applied(detail);
    s.material = Some((s.wb.mica, s.wb.dark));
}

/// Copies the toolkit-only setting `key` into `buf` (empty when unset). Returns its full length.
///
/// # Safety
/// `handle` per `pb_open`; `key` null or NUL-terminated; `buf` null or valid for `cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_toolkit_setting(
    handle: *mut PbWorkbench,
    key: *const c_char,
    buf: *mut c_char,
    cap: usize,
) -> usize {
    // SAFETY: `key` is null or NUL-terminated per the contract.
    let key = unsafe { text(key) };
    // SAFETY: `handle` is null or live per the contract.
    let value = unsafe { state(handle) }.and_then(|s| s.wb.toolkit_setting(key)).unwrap_or_default();
    // SAFETY: `buf` is null or valid for `cap` bytes per the contract.
    unsafe { put(buf, cap, &value) }
}

/// Persists the toolkit-only setting `key` = `value`. Returns `PB_OK`, or `PB_FAILED` when it could not be saved.
///
/// # Safety
/// `handle` per `pb_open`; `key` and `value` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_set_toolkit_setting(handle: *mut PbWorkbench, key: *const c_char, value: *const c_char) -> c_int {
    // SAFETY: `key` and `value` are null or NUL-terminated per the contract.
    let (key, value) = unsafe { (text(key), text(value)) };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    if s.wb.set_toolkit_setting(key, value) { PB_OK } else { PB_FAILED }
}/// Runs the autosave check; call once per frame. Returns 1 when a note was
/// written.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_tick(handle: *mut PbWorkbench) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| c_int::from(s.wb.tick()))
}

/// Returns 1 while an edit is waiting to be written.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_has_unsaved(handle: *mut PbWorkbench) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| c_int::from(s.wb.has_unsaved()))
}

/// Copies the status line into `buf`. Returns its full length.
///
/// # Safety
/// `handle` per `pb_open`; `buf` null or valid for `cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_status(handle: *mut PbWorkbench, buf: *mut c_char, cap: usize) -> usize {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    let status = s.map_or("", |s| s.wb.status.as_str());
    // SAFETY: `buf` is null or valid for `cap` bytes per the contract.
    unsafe { put(buf, cap, status) }
}

/// Renders `source` markdown as the shared plain-text preview into `buf`. Returns its full length.
///
/// # Safety
/// `source` null or NUL-terminated; `buf` null or valid for `cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_preview(source: *const c_char, buf: *mut c_char, cap: usize) -> usize {
    // SAFETY: `source` is null or NUL-terminated per the contract.
    let doc = pulsebench_core::markdown::plain_document(unsafe { text(source) });
    // SAFETY: `buf` is null or valid for `cap` bytes per the contract.
    unsafe { put(buf, cap, &doc) }
}

/// Shows a page: 0 notes, 1 tasks, 2 data, 3 settings, 4 controls. Returns `PB_INVALID`
/// for any other code.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_show(handle: *mut PbWorkbench, page: c_int) -> c_int {
    let page = match page {
        0 => Page::Notes,
        1 => Page::Tasks,
        2 => Page::Data,
        3 => Page::Settings,
        4 => Page::Controls,
        _ => return PB_INVALID,
    };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    s.wb.show(page);
    PB_OK
}

/// The page being shown, coded as for `pb_show`; 0 for a null handle.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_page(handle: *mut PbWorkbench) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| match s.wb.page {
        Page::Notes => 0,
        Page::Tasks => 1,
        Page::Data => 2,
        Page::Settings => 3,
        Page::Controls => 4,
    })
}

/// Filters the notes list by `query` and shows the notes page.
///
/// # Safety
/// `handle` per `pb_open`; `query` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_search(handle: *mut PbWorkbench, query: *const c_char) {
    // SAFETY: `query` is null or NUL-terminated per the contract.
    let query = unsafe { text(query) };
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.search(query);
    }
}

/// Number of notes in the list.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_note_count(handle: *mut PbWorkbench) -> usize {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| s.wb.heads.len())
}

/// Fills `*out` with list entry `index`. Returns `PB_INVALID` when the
/// index is out of range or `out` is null.
///
/// # Safety
/// `handle` per `pb_open`; `out` null or valid for one `PbNoteHead` write.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_note_head_at(
    handle: *mut PbWorkbench,
    index: usize,
    out: *mut PbNoteHead,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    // SAFETY: `out` is null or valid for one `PbNoteHead` per the contract.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return PB_INVALID;
    };
    let Some(head) = s.and_then(|s| s.wb.heads.get(index)) else {
        return PB_INVALID;
    };
    put_array(&mut out.id, &head.id);
    put_array(&mut out.title, &head.title);
    put_array(&mut out.folder, &head.folder);
    PB_OK
}

/// Copies the open note's id and title. Returns 1 when a note is open, 0
/// otherwise (the buffers then hold empty strings).
///
/// # Safety
/// `handle` per `pb_open`; each buffer null or valid for its capacity.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_current(
    handle: *mut PbWorkbench,
    id: *mut c_char,
    id_cap: usize,
    title: *mut c_char,
    title_cap: usize,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    let head = s.and_then(|s| s.wb.current.as_ref());
    let (head_id, head_title) = head.map_or(("", ""), |h| (h.id.as_str(), h.title.as_str()));
    // SAFETY: each buffer is null or valid for its capacity per the contract.
    unsafe {
        put(id, id_cap, head_id);
        put(title, title_cap, head_title);
    }
    c_int::from(head.is_some())
}

/// Copies `body` out for `pb_open_note` and `pb_new_note`: the whole text
/// or, when it does not fit, an empty string and `PB_TOO_SMALL`, so a
/// truncated note can never be saved back.
///
/// # Safety
/// `body` null or valid for `body_cap` bytes; `needed` null or valid for
/// one write.
// SAFETY: the caller upholds the `# Safety` section above.
unsafe fn deliver(text_body: &str, body: *mut c_char, body_cap: usize, needed: *mut usize) -> c_int {
    let required = text_body.len().saturating_add(1);
    if !needed.is_null() {
        // SAFETY: non-null and valid for one write per the contract.
        unsafe { *needed = required };
    }
    let (copied, code) = if required > body_cap {
        ("", PB_TOO_SMALL)
    } else {
        (text_body, PB_OK)
    };
    // SAFETY: `body` is null or valid for `body_cap` bytes per the contract.
    unsafe { put(body, body_cap, copied) };
    code
}

/// Opens note `id` and copies its whole body into `body`. `*needed` (when
/// non-null) receives the body length plus one. Returns `PB_OK`;
/// `PB_TOO_SMALL` when `body_cap` cannot hold it (the buffer is left as an
/// empty string); `PB_FAILED` when the note cannot be opened.
///
/// # Safety
/// `handle` per `pb_open`; `id` null or NUL-terminated; `body` null or
/// valid for `body_cap` bytes; `needed` null or valid for one write.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_open_note(
    handle: *mut PbWorkbench,
    id: *const c_char,
    body: *mut c_char,
    body_cap: usize,
    needed: *mut usize,
) -> c_int {
    // SAFETY: `id` is null or NUL-terminated per the contract.
    let id = unsafe { text(id) };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    let Some(text_body) = s.wb.open_note(id) else {
        return PB_FAILED;
    };
    // SAFETY: `body` and `needed` per the contract.
    unsafe { deliver(&text_body, body, body_cap, needed) }
}

/// Creates a note, opens it and copies its body, as `pb_open_note` does.
///
/// # Safety
/// `handle` per `pb_open`; `body` null or valid for `body_cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_new_note(
    handle: *mut PbWorkbench,
    body: *mut c_char,
    body_cap: usize,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    let Some(text_body) = s.wb.new_note() else {
        return PB_FAILED;
    };
    // SAFETY: `body` per the contract; no `needed` out-parameter.
    unsafe { deliver(&text_body, body, body_cap, std::ptr::null_mut()) }
}

/// Runs the shared keyboard contract for one key press. `key` is the ASCII
/// code of a lowercase letter or digit, or 10 for Enter; `ctrl`/`shift` are
/// 0 or 1. Returns `PB_NOT_SHORTCUT` when the press is no chord, `PB_OK`
/// when it was applied, or `PB_OPENED` when a note was opened and its body
/// copied to `body` (the editor must load it and take focus).
///
/// # Safety
/// `handle` per `pb_open`; `body` null or valid for `body_cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_shortcut(
    handle: *mut PbWorkbench,
    key: c_int,
    ctrl: c_int,
    shift: c_int,
    body: *mut c_char,
    body_cap: usize,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    let Some(key) = u8::try_from(key).ok().map(char::from) else {
        return PB_NOT_SHORTCUT;
    };
    let Some(action) = action_for(key, ctrl != 0, shift != 0) else {
        return PB_NOT_SHORTCUT;
    };
    let effect = s.wb.apply(action);
    s.refresh_visible();
    match effect {
        Effect::Redraw => PB_OK,
        Effect::OpenEditor(text_body) => {
            // SAFETY: `body` per the contract; no `needed` out-parameter.
            match unsafe { deliver(&text_body, body, body_cap, std::ptr::null_mut()) } {
                PB_OK => PB_OPENED,
                other => other,
            }
        }
    }
}

/// The keyboard selection: a position in the current task list.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_selected_task(handle: *mut PbWorkbench) -> usize {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| s.wb.selected_task)
}

/// Records the editor's new text; it is written by a later pb_tick.
///
/// # Safety
/// `handle` per `pb_open`; `body` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_edited(handle: *mut PbWorkbench, body: *const c_char) {
    // SAFETY: `body` is null or NUL-terminated per the contract.
    let body = unsafe { text(body) };
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.edited(body.to_string());
    }
}

/// Renames the open note; a blank title is refused (see `pb_status`).
///
/// # Safety
/// `handle` per `pb_open`; `title` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_rename_current(handle: *mut PbWorkbench, title: *const c_char) {
    // SAFETY: `title` is null or NUL-terminated per the contract.
    let title = unsafe { text(title) };
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.rename_current(title);
    }
}

/// Saves and archives the open note and closes the editor.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_archive_current(handle: *mut PbWorkbench) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.archive_current();
    }
}

/// Sets the task filter: 0 all, 1 open, 2 done. Returns `PB_INVALID` for
/// any other code.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_set_task_filter(handle: *mut PbWorkbench, filter: c_int) -> c_int {
    let filter = match filter {
        0 => TaskFilter::All,
        1 => TaskFilter::Open,
        2 => TaskFilter::Done,
        _ => return PB_INVALID,
    };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    s.wb.set_task_filter(filter);
    s.refresh_visible();
    PB_OK
}

/// Number of tasks the current filter shows.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_task_count(handle: *mut PbWorkbench) -> usize {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| s.visible.len())
}

/// Fills `*out` with the task at `position` of the filtered list. Returns
/// `PB_INVALID` when the position is out of range or `out` is null.
///
/// # Safety
/// `handle` per `pb_open`; `out` null or valid for one `PbTask` write.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_task(
    handle: *mut PbWorkbench,
    position: usize,
    out: *mut PbTask,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `out` is null or valid for one `PbTask` per the contract.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return PB_INVALID;
    };
    let Some(&index) = s.visible.get(position) else {
        return PB_INVALID;
    };
    let Some(task) = s.wb.tasks.get(index) else {
        return PB_INVALID;
    };
    out.index = index;
    put_array(&mut out.title, &task.title);
    put_array(&mut out.due, &Workbench::due_label(task));
    put_array(&mut out.priority, task.priority.label());
    out.done = c_int::from(task.status == Status::Done);
    out.has_reminder = c_int::from(task.reminder_day.is_some());
    PB_OK
}

/// Flips task `index` (a `PbTask::index`) between done and to-do.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_toggle_task(handle: *mut PbWorkbench, index: usize) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.toggle_task(index);
        s.refresh_visible();
    }
}

/// Moves task `index` to the next priority.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_cycle_priority(handle: *mut PbWorkbench, index: usize) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.cycle_priority(index);
    }
}

/// Moves the due date of task `index` by `days`.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_shift_due(handle: *mut PbWorkbench, index: usize, days: c_int) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.shift_due(index, days);
    }
}

/// Marks every shown, not-done task done in one transaction.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_complete_visible(handle: *mut PbWorkbench) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.complete_visible();
        s.refresh_visible();
    }
}

/// Filters the data rows by `filter`.
///
/// # Safety
/// `handle` per `pb_open`; `filter` null or NUL-terminated.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_filter_rows(handle: *mut PbWorkbench, filter: *const c_char) {
    // SAFETY: `filter` is null or NUL-terminated per the contract.
    let filter = unsafe { text(filter) };
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.filter_rows(filter);
    }
}

/// Sorts the data rows by column 0..=6 (id, name, category, region, amount,
/// quantity, score); the same column again flips the direction. Returns
/// `PB_INVALID` for any other column.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_sort_rows(handle: *mut PbWorkbench, column: c_int) -> c_int {
    let Some(&key) = usize::try_from(column)
        .ok()
        .and_then(|c| SortKey::ALL.get(c))
    else {
        return PB_INVALID;
    };
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    s.wb.sort_rows(key);
    PB_OK
}

/// Number of data rows after the filter.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_row_count(handle: *mut PbWorkbench) -> usize {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| s.wb.row_order.len())
}

/// Fills `*out` with the row at `position` of the sorted, filtered order.
/// Returns `PB_INVALID` when the position is out of range or `out` is null.
///
/// # Safety
/// `handle` per `pb_open`; `out` null or valid for one `PbRow` write.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_row(handle: *mut PbWorkbench, position: usize, out: *mut PbRow) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `out` is null or valid for one `PbRow` per the contract.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return PB_INVALID;
    };
    let Some(row) = s.wb.row_at(position) else {
        return PB_INVALID;
    };
    out.id = row.id;
    out.quantity = row.quantity;
    put_array(&mut out.name, &row.name);
    put_array(&mut out.category, &row.category);
    put_array(&mut out.region, &row.region);
    put_array(&mut out.amount, &money(row.amount_cents));
    put_array(&mut out.score, &score(row.score_milli));
    PB_OK
}

/// Returns 1 when the dark theme is selected.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_dark(handle: *mut PbWorkbench) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let s = unsafe { state(handle) };
    s.map_or(0, |s| c_int::from(s.wb.dark))
}

/// Selects and persists the theme: non-zero is dark.
///
/// # Safety
/// `handle` per `pb_open`.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_set_dark(handle: *mut PbWorkbench, dark: c_int) {
    // SAFETY: `handle` is null or live per the contract.
    if let Some(s) = unsafe { state(handle) } {
        s.wb.set_dark(dark != 0);
    }
}

/// The persisted appearance settings; every flag is 0 or 1.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PbSettings {
    /// Dark theme.
    pub dark: c_int,
    /// Compact density.
    pub compact: c_int,
    /// Font scale in percent: 90, 100, 110 or 125.
    pub font_scale: c_int,
    /// Animations allowed.
    pub animations: c_int,
    /// Windows Mica wanted.
    pub mica: c_int,
    /// Notes shows the preview beside the editor.
    pub show_preview: c_int,
}

/// Copies the settings into `*out`.
///
/// # Safety
/// `handle` per `pb_open`; `out` null or valid for writes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_get_settings(handle: *mut PbWorkbench, out: *mut PbSettings) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `out` is null or valid for writes per the contract.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return PB_INVALID;
    };
    let wb = &s.wb;
    *out = PbSettings {
        dark: c_int::from(wb.dark),
        compact: c_int::from(wb.compact),
        font_scale: c_int::from(wb.font_scale),
        animations: c_int::from(wb.animations),
        mica: c_int::from(wb.mica),
        show_preview: c_int::from(wb.show_preview),
    };
    PB_OK
}

/// Persists every field of `*settings` that differs from the current value.
/// An unsupported font scale is refused with `PB_INVALID`; the other fields
/// are still applied.
///
/// # Safety
/// `handle` per `pb_open`; `settings` null or valid for reads.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_set_settings(
    handle: *mut PbWorkbench,
    settings: *const PbSettings,
) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `settings` is null or valid for reads per the contract.
    let Some(new) = (unsafe { settings.as_ref() }).copied() else {
        return PB_INVALID;
    };
    let wb = &mut s.wb;
    if (new.dark != 0) != wb.dark {
        wb.set_dark(new.dark != 0);
    }
    if (new.compact != 0) != wb.compact {
        wb.set_compact(new.compact != 0);
    }
    if (new.animations != 0) != wb.animations {
        wb.set_animations(new.animations != 0);
    }
    if (new.mica != 0) != wb.mica {
        wb.set_mica(new.mica != 0);
    }
    if (new.show_preview != 0) != wb.show_preview {
        wb.set_show_preview(new.show_preview != 0);
    }
    match u16::try_from(new.font_scale) {
        Ok(scale) if scale == wb.font_scale => PB_OK,
        Ok(scale) if FONT_SCALES.contains(&scale) => {
            wb.set_font_scale(scale);
            PB_OK
        }
        _ => PB_INVALID,
    }
}

/// The gallery state as plain C fields. Indices are into the lists
/// `pb_gallery_label` names; -1 means none.
#[repr(C)]
pub struct PbGallery {
    /// Button presses.
    pub clicks: u32,
    /// Toggle switch, 0 or 1.
    pub switch_on: c_int,
    /// Checkbox, 0 or 1.
    pub checked: c_int,
    /// Radio index.
    pub radio: c_int,
    /// Slider, 0 to 100.
    pub slider: c_int,
    /// Dropdown index.
    pub choice: c_int,
    /// Text input, NUL-terminated UTF-8.
    pub text: [c_char; 260],
    /// Number input, 0 to 99.
    pub number: c_int,
    /// Date input, days since 2026-01-01.
    pub date_day: c_int,
    /// Date input as `YYYY-MM-DD` (read only).
    pub date: [c_char; 16],
    /// Tab index.
    pub tab: c_int,
    /// Each branch of the outline expanded, 0 or 1.
    pub branch_open: [c_int; 3],
    /// Progress, 0 to 100.
    pub progress: c_int,
    /// Popover showing.
    pub popover_open: c_int,
    /// Context menu showing.
    pub menu_open: c_int,
    /// Last menu entry chosen, or -1.
    pub menu_choice: c_int,
    /// Modal showing.
    pub modal_open: c_int,
    /// Toast text; empty when no toast shows.
    pub toast: [c_char; 64],
    /// Last toolbar button, or -1.
    pub tool: c_int,
}

fn index_of(value: Option<usize>) -> c_int {
    value.map_or(-1, |i| c_int::try_from(i).unwrap_or(-1))
}

fn index_from(value: c_int) -> Option<usize> {
    usize::try_from(value).ok()
}

/// Reads a NUL-terminated field that may be unterminated: stops at the end.
fn bounded(field: &[c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| c.to_ne_bytes()[0])
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn view_of(g: &Gallery) -> PbGallery {
    let mut out = PbGallery {
        clicks: g.clicks,
        switch_on: c_int::from(g.switch_on),
        checked: c_int::from(g.checked),
        radio: index_of(Some(g.radio)),
        slider: g.slider,
        choice: index_of(Some(g.choice)),
        text: [0; 260],
        number: g.number,
        date_day: g.date_day,
        date: [0; 16],
        tab: index_of(Some(g.tab)),
        branch_open: g.tree_open.map(c_int::from),
        progress: g.progress,
        popover_open: c_int::from(g.popover_open),
        menu_open: c_int::from(g.menu_open),
        menu_choice: index_of(g.menu_choice),
        modal_open: c_int::from(g.modal_open),
        toast: [0; 64],
        tool: index_of(g.tool),
    };
    put_array(&mut out.text, &g.text);
    put_array(&mut out.date, &g.date_label());
    put_array(&mut out.toast, g.toast.as_deref().unwrap_or(""));
    out
}

fn store_view(g: &mut Gallery, v: &PbGallery) {
    let toast = bounded(&v.toast);
    g.clicks = v.clicks;
    g.switch_on = v.switch_on != 0;
    g.checked = v.checked != 0;
    g.radio = index_from(v.radio).unwrap_or(0);
    g.slider = v.slider;
    g.choice = index_from(v.choice).unwrap_or(0);
    g.text = bounded(&v.text);
    g.number = v.number;
    g.date_day = v.date_day;
    g.tab = index_from(v.tab).unwrap_or(0);
    g.tree_open = v.branch_open.map(|b| b != 0);
    g.progress = v.progress;
    g.popover_open = v.popover_open != 0;
    g.menu_open = v.menu_open != 0;
    g.menu_choice = index_from(v.menu_choice).filter(|i| *i < gallery::MENU.len());
    g.modal_open = v.modal_open != 0;
    g.toast = (!toast.is_empty()).then_some(toast);
    g.tool = index_from(v.tool).filter(|i| *i < gallery::TOOLBAR.len());
    g.clamp();
}

/// Copies the gallery state into `*out`.
///
/// # Safety
/// `handle` per `pb_open`; `out` null or valid for writes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_get_gallery(handle: *mut PbWorkbench, out: *mut PbGallery) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `out` is null or valid for writes per the contract.
    let Some(out) = (unsafe { out.as_mut() }) else {
        return PB_INVALID;
    };
    *out = view_of(&s.wb.gallery);
    PB_OK
}

/// Stores `*gallery` after the widgets changed it; out-of-range values are
/// clamped and `date` is ignored.
///
/// # Safety
/// `handle` per `pb_open`; `gallery` null or valid for reads.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_set_gallery(handle: *mut PbWorkbench, gallery: *const PbGallery) -> c_int {
    // SAFETY: `handle` is null or live per the contract.
    let Some(s) = (unsafe { state(handle) }) else {
        return PB_INVALID;
    };
    // SAFETY: `gallery` is null or valid for reads per the contract.
    let Some(v) = (unsafe { gallery.as_ref() }) else {
        return PB_INVALID;
    };
    store_view(&mut s.wb.gallery, v);
    PB_OK
}

/// A gallery label: `list` 0 choices, 1 radios, 2 tabs, 3 outline branches,
/// 4 menu entries, 5 toolbar buttons, 6 + branch for that branch's leaves.
/// Returns `PB_INVALID` when `list` or `index` is out of range.
///
/// # Safety
/// `buf` null or valid for `cap` bytes.
#[no_mangle] // SAFETY: the caller upholds the `# Safety` section above.
pub unsafe extern "C" fn pb_gallery_label(
    list: c_int,
    index: c_int,
    buf: *mut c_char,
    cap: usize,
) -> c_int {
    let Some(i) = index_from(index) else {
        return PB_INVALID;
    };
    let label = match list {
        0 => gallery::CHOICES.get(i).copied(),
        1 => gallery::RADIOS.get(i).copied(),
        2 => gallery::TABS.get(i).copied(),
        3 => gallery::TREE.get(i).map(|(branch, _)| *branch),
        4 => gallery::MENU.get(i).copied(),
        5 => gallery::TOOLBAR.get(i).copied(),
        6..=8 => index_from(list - 6)
            .and_then(|b| gallery::TREE.get(b))
            .and_then(|(_, leaves)| leaves.get(i).copied()),
        _ => None,
    };
    let Some(label) = label else {
        return PB_INVALID;
    };
    // SAFETY: `buf` per the contract.
    unsafe { put(buf, cap, label) };
    PB_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_round_trips_through_c() {
        let mut g = Gallery::default();
        for _ in 0..gallery::TOUR.len() {
            g.next_step();
        }
        let view = view_of(&g);
        assert_eq!(read(&view.date), "2026-01-02");
        let mut back = Gallery::default();
        store_view(&mut back, &view);
        back.tour_index = g.tour_index;
        assert_eq!(back.summary(), g.summary());
        assert_eq!(back.text, g.text);
    }

    #[test]
    fn labels_cover_every_list() {
        let mut buf = buffer(32);
        // SAFETY: `buf` is a live 32-byte buffer.
        let ok = unsafe { pb_gallery_label(7, 1, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(ok, PB_OK);
        assert_eq!(read(&buf), "Home");
        // SAFETY: as above.
        let bad = unsafe { pb_gallery_label(9, 0, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(bad, PB_INVALID);
    }

    fn buffer(cap: usize) -> Vec<c_char> {
        vec![1; cap]
    }

    fn read(buf: &[c_char]) -> String {
        // SAFETY: every test buffer was NUL-terminated by `put`.
        let c_text = unsafe { CStr::from_ptr(buf.as_ptr()) };
        c_text.to_str().map(str::to_string).unwrap_or_default()
    }

    fn put_into(buf: &mut [c_char], cap: usize, src: &str) -> usize {
        // SAFETY: `cap` never exceeds the buffer's length in these tests.
        unsafe { put(buf.as_mut_ptr(), cap, src) }
    }

    #[test]
    fn put_truncates_on_a_character_boundary_and_terminates() {
        let mut buf = buffer(6);
        // "日本語" is 9 bytes; 5 bytes fit, which cuts to one whole character.
        assert_eq!(put_into(&mut buf, 6, "日本語"), 9);
        assert_eq!(read(&buf), "日");

        let mut exact = buffer(4);
        assert_eq!(put_into(&mut exact, 4, "abc"), 3);
        assert_eq!(read(&exact), "abc");

        let mut one = buffer(1);
        assert_eq!(put_into(&mut one, 1, "abc"), 3);
        assert_eq!(read(&one), "");

        assert_eq!(put_into(&mut buf, 0, "abc"), 3);
        // SAFETY: a null destination is allowed and never written.
        let to_null = unsafe { put(std::ptr::null_mut(), 10, "abc") };
        assert_eq!(to_null, 3);
    }

    #[test]
    fn deliver_never_hands_back_a_truncated_body() {
        let mut buf = buffer(4);
        let mut needed = 0usize;
        // SAFETY: the buffer is 4 bytes and `needed` is a live local.
        let code = unsafe { deliver("abcdef", buf.as_mut_ptr(), 4, &mut needed) };
        assert_eq!((code, needed), (PB_TOO_SMALL, 7));
        assert_eq!(read(&buf), "");
        // SAFETY: as above.
        let code = unsafe { deliver("abc", buf.as_mut_ptr(), 4, &mut needed) };
        assert_eq!((code, needed), (PB_OK, 4));
        assert_eq!(read(&buf), "abc");
    }

    #[test]
    fn null_handles_and_bad_codes_are_refused_not_dereferenced() {
        let null: *mut PbWorkbench = std::ptr::null_mut();
        let mut buf = buffer(8);
        // SAFETY: every pointer passed is null or a live local buffer, which
        // each function's contract allows.
        unsafe {
            assert_eq!(text(std::ptr::null()), "");
            assert_eq!(pb_open(std::ptr::null(), std::ptr::null_mut()), PB_INVALID);
            pb_close(null);
            assert_eq!(pb_tick(null), 0);
            assert_eq!(pb_note_count(null), 0);
            assert_eq!(pb_show(null, 0), PB_INVALID);
            assert_eq!(pb_show(null, 99), PB_INVALID);
            assert_eq!(pb_sort_rows(null, -1), PB_INVALID);
            assert_eq!(pb_set_task_filter(null, 7), PB_INVALID);
            assert_eq!(pb_task(null, 0, std::ptr::null_mut()), PB_INVALID);
            assert_eq!(pb_row(null, 0, std::ptr::null_mut()), PB_INVALID);
            assert_eq!(pb_status(null, buf.as_mut_ptr(), buf.len()), 0);
        }
        assert_eq!(read(&buf), "");
    }
}
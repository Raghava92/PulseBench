//! The Windows tray thread: hidden window, notify icon and WinEvent hook.
//!
//! State lives in a thread-local because the window procedure and the
//! WinEvent callback are plain functions on this thread. A borrow of it is
//! never held across a Win32 call, so a re-entrant message cannot find it
//! borrowed.

use super::{TRAY_CALLBACK, TRAY_CLASS};
use pulsebench_core::markers::{Markers, EV_TRAY, TRAY_HIDDEN, TRAY_ICON, TRAY_RESTORED};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetClassLongPtrW, GetCursorPos, GetMessageW, KillTimer, LoadIconW, PostMessageW, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetTimer, ShowWindowAsync, TrackPopupMenu,
    TranslateMessage, EVENT_OBJECT_DESTROY, EVENT_SYSTEM_MINIMIZESTART, GCLP_HICON, GCLP_HICONSM,
    IDI_APPLICATION, MF_STRING, MSG, OBJID_WINDOW, SW_HIDE, SW_RESTORE, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WINEVENT_OUTOFCONTEXT, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW,
};

/// Timer that looks for the contender's window until it is shown.
const FIND_TIMER: usize = 1;
/// How often the window is looked for at start, in milliseconds.
const FIND_EVERY_MS: u32 = 100;
/// The icon's id within the tray window.
const ICON_ID: u32 = 1;
/// Menu command ids.
const CMD_OPEN: usize = 1;
const CMD_EXIT: usize = 2;
/// Longest tooltip the shell shows, in UTF-16 units including the NUL.
const TIP_MAX: usize = 128;

/// Everything the tray thread knows.
struct State {
    prefix: String,
    tooltip: Vec<u16>,
    to_tray: Arc<AtomicBool>,
    tray: HWND,
    main: HWND,
    taskbar_created: u32,
    markers: Markers,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// NUL-terminated UTF-16.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copies one value out of the state; `None` while it is absent or borrowed.
fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|slot| slot.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

pub(super) fn spawn(prefix: String, tooltip: String, to_tray: Arc<AtomicBool>) {
    // A tray that cannot start leaves the app without an icon, nothing worse.
    let _ = std::thread::Builder::new()
        .name("pulsebench-tray".into())
        .spawn(move || run(prefix, tooltip, to_tray));
}

fn run(prefix: String, tooltip: String, to_tray: Arc<AtomicBool>) {
    let Some(tray) = create_window() else { return };
    let mut tip = wide(&tooltip);
    tip.truncate(TIP_MAX - 1);
    tip.push(0);
    let taskbar = wide("TaskbarCreated");
    // SAFETY: `taskbar` is a live NUL-terminated UTF-16 string.
    let taskbar_created = unsafe { RegisterWindowMessageW(taskbar.as_ptr()) };
    STATE.with(|slot| {
        *slot.borrow_mut() = Some(State {
            prefix,
            tooltip: tip,
            to_tray,
            tray,
            main: std::ptr::null_mut(),
            taskbar_created,
            markers: Markers::from_env(),
        });
    });
    // SAFETY: `tray` is this thread's window; no callback procedure is used.
    unsafe { SetTimer(tray, FIND_TIMER, FIND_EVERY_MS, None) };
    pump();
}

/// Registers the class and creates the never-shown tray window.
fn create_window() -> Option<HWND> {
    let class = wide(TRAY_CLASS);
    // SAFETY: a null name asks for this executable's own module handle.
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let spec = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        // SAFETY: every other WNDCLASSW field is valid when zeroed.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `spec` and the class name it points to outlive the call.
    unsafe { RegisterClassW(&spec) };
    let null = std::ptr::null_mut();
    // SAFETY: the class was registered above; all pointers are live or null.
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null, null, instance, null)
    };
    (!hwnd.is_null()).then_some(hwnd)
}

/// The thread's message loop; ends when `GetMessageW` reports quit or error.
fn pump() {
    // SAFETY: MSG is plain data and valid when zeroed.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: `msg` is a valid out pointer; a null window takes every message.
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: `msg` was filled by GetMessageW just above.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// SAFETY: called by Windows with this thread's tray window and its messages.
unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam == FIND_TIMER => find_main(hwnd),
        TRAY_CALLBACK => match lparam as u32 {
            WM_LBUTTONUP => restore(),
            WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
            _ => {}
        },
        WM_COMMAND => command(wparam & 0xFFFF),
        _ if with_state(|s| s.taskbar_created == msg && msg != 0).unwrap_or(false) => add_icon(),
        // SAFETY: unhandled messages go to the default procedure unchanged.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

/// Looks for the contender's window; once found, adds the icon and hooks it.
fn find_main(tray: HWND) {
    let Some(prefix) = with_state(|s| s.prefix.clone()) else { return };
    let Some(main) = pulsebench_material::own_window(&prefix) else { return };
    let main = main as HWND;
    with_state(|s| s.main = main);
    // SAFETY: `tray` is this thread's window and owns the timer.
    unsafe { KillTimer(tray, FIND_TIMER) };
    add_icon();
    hook(EVENT_SYSTEM_MINIMIZESTART);
    hook(EVENT_OBJECT_DESTROY);
}

/// Subscribes this thread to one WinEvent of this process.
fn hook(event: u32) {
    let pid = std::process::id();
    let module = std::ptr::null_mut();
    // SAFETY: out-of-context hooks need no module; `on_event` matches WINEVENTPROC.
    unsafe { SetWinEventHook(event, event, module, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT) };
}

/// The notify-icon description for this tray.
fn icon_data(tray: HWND, main: HWND, tooltip: &[u16]) -> NOTIFYICONDATAW {
    // SAFETY: NOTIFYICONDATAW is plain data and valid when zeroed.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = tray;
    data.uID = ICON_ID;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY_CALLBACK;
    data.hIcon = window_icon(main);
    let len = tooltip.len().min(TIP_MAX);
    data.szTip[..len].copy_from_slice(&tooltip[..len]);
    data
}

/// The window's own small icon, else its large one, else the system default.
fn window_icon(main: HWND) -> *mut core::ffi::c_void {
    for index in [GCLP_HICONSM, GCLP_HICON] {
        // SAFETY: a read of the class data of a live window; 0 means none.
        let icon = unsafe { GetClassLongPtrW(main, index) };
        if icon != 0 {
            return icon as *mut core::ffi::c_void;
        }
    }
    // SAFETY: a stock icon; a null module selects the system icons.
    unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
}

/// Adds the icon (again, after Explorer restarts) and reports it.
fn add_icon() {
    let Some((tray, main, tip)) = with_state(|s| (s.tray, s.main, s.tooltip.clone())) else { return };
    if main.is_null() {
        return;
    }
    let data = icon_data(tray, main, &tip);
    // SAFETY: `data` is a fully initialised NOTIFYICONDATAW for our window.
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
    if added {
        with_state(|s| s.markers.emit(EV_TRAY, TRAY_ICON, 0));
    }
}

/// Removes the icon so no ghost stays in the notification area.
fn remove_icon() {
    let Some((tray, main, tip)) = with_state(|s| (s.tray, s.main, s.tooltip.clone())) else { return };
    let data = icon_data(tray, main, &tip);
    // SAFETY: `data` names the icon this thread added.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

/// WinEvent callback. Its seven parameters are fixed by `WINEVENTPROC`.
// SAFETY: called by Windows on this thread for the events hooked in `find_main`.
unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    let Some((main, to_tray)) = with_state(|s| (s.main, s.to_tray.load(Ordering::Relaxed))) else { return };
    if hwnd != main || object != OBJID_WINDOW {
        return;
    }
    if event == EVENT_SYSTEM_MINIMIZESTART && to_tray {
        // SAFETY: asynchronous, so the UI thread is never waited on.
        unsafe { ShowWindowAsync(main, SW_HIDE) };
        with_state(|s| s.markers.emit(EV_TRAY, TRAY_HIDDEN, 0));
    } else if event == EVENT_OBJECT_DESTROY {
        remove_icon();
    }
}

/// Shows and restores the window and brings it to the front.
fn restore() {
    let Some(main) = with_state(|s| s.main) else { return };
    if main.is_null() {
        return;
    }
    // SAFETY: asynchronous calls on a window of this process.
    unsafe {
        ShowWindowAsync(main, SW_RESTORE);
        SetForegroundWindow(main);
    }
    with_state(|s| s.markers.emit(EV_TRAY, TRAY_RESTORED, 0));
}

/// The icon's right-click menu: Open and Exit.
fn menu(tray: HWND) {
    let open = wide("Open");
    let exit = wide("Exit");
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: `at` is a valid out pointer.
    unsafe { GetCursorPos(&mut at) };
    // SAFETY: the menu is created, shown and destroyed here; the strings
    // outlive it. The foreground call and WM_NULL post are the documented
    // way to make a tray menu close when the user clicks elsewhere.
    let chosen = unsafe {
        let popup = CreatePopupMenu();
        AppendMenuW(popup, MF_STRING, CMD_OPEN, open.as_ptr());
        AppendMenuW(popup, MF_STRING, CMD_EXIT, exit.as_ptr());
        SetForegroundWindow(tray);
        let chosen = TrackPopupMenu(popup, TPM_RIGHTBUTTON | TPM_RETURNCMD, at.x, at.y, 0, tray, std::ptr::null());
        PostMessageW(tray, WM_NULL, 0, 0);
        DestroyMenu(popup);
        chosen
    };
    command(usize::try_from(chosen).unwrap_or(0));
}

/// Runs a menu command.
fn command(id: usize) {
    match id {
        CMD_OPEN => restore(),
        CMD_EXIT => {
            let Some(main) = with_state(|s| s.main) else { return };
            // SAFETY: a posted close request to a window of this process.
            unsafe { PostMessageW(main, WM_CLOSE, 0, 0) };
        }
        _ => {}
    }
}

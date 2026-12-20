//! The hub's entire Win32 surface. All `unsafe` in the hub lives here.

use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{BOOL, FILETIME, HWND, LPARAM, RECT, WAIT_OBJECT_0};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, GetGuiResources, GetProcessHandleCount, GetProcessTimes, WaitForSingleObject, GR_GDIOBJECTS,
    GR_USEROBJECTS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MapVirtualKeyExW, SendInput, VkKeyScanExW, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, FindWindowExW, GetForegroundWindow, GetGUIThreadInfo, GetWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsChild, IsIconic, IsWindowVisible, PostMessageW, SetCursorPos,
    SetForegroundWindow, GUITHREADINFO, GW_OWNER, SC_MINIMIZE, SC_RESTORE, WHEEL_DELTA, WM_CLOSE, WM_LBUTTONUP, WM_SYSCOMMAND,
};

/// A top-level window handle. Only ever passed back to Win32.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Window(HWND);

struct Search {
    pid: u32,
    found: Option<HWND>,
}

// SAFETY: only called by `EnumWindows` from `visible_window`, with `lparam`
// pointing at a live `Search` for the whole synchronous call.
unsafe extern "system" fn on_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `&mut Search` passed by `visible_window`, which
    // outlives the synchronous `EnumWindows` call.
    let search = &mut *(lparam as *mut Search);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    // A toolkit may own invisible or untitled helper windows (IME, message
    // sinks); the application window is visible, titled and unowned.
    if pid == search.pid
        && IsWindowVisible(hwnd) != 0
        && GetWindowTextLengthW(hwnd) > 0
        && GetWindow(hwnd, GW_OWNER).is_null()
    {
        search.found = Some(hwnd);
        return 0;
    }
    1
}

/// The first visible, titled, unowned top-level window of `pid`, if any.
pub fn visible_window(pid: u32) -> Option<Window> {
    let mut search = Search { pid, found: None };
    // SAFETY: the callback only dereferences `search`, which lives for the
    // whole call; EnumWindows is synchronous.
    unsafe {
        EnumWindows(Some(on_window), &mut search as *mut Search as LPARAM);
    }
    search.found.map(Window)
}

impl Window {
    /// The raw handle value, for the stage 8 probes that run on their own
    /// thread (an `HWND` pointer is not `Send`).
    pub fn raw(self) -> isize {
        self.0 as isize
    }
}

pub fn is_foreground(window: Window) -> bool {
    // SAFETY: no arguments; returns a handle or null.
    unsafe { GetForegroundWindow() == window.0 }
}

/// Returns the foreground process, or no PID during a window activation transition.
pub(crate) fn foreground_pid() -> Option<u32> {
    // SAFETY: no arguments, and the optional PID below points to a live local.
    let window = unsafe { GetForegroundWindow() };
    if window.is_null() {
        return None;
    }
    let mut pid = 0;
    // SAFETY: a stale foreground handle simply makes the call fail.
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (thread != 0 && pid != 0).then_some(pid)
}

/// Returns the visible Workbench window if it is the foreground HWND of this process.
pub(crate) fn foreground_workbench(pid: u32) -> Option<Window> {
    // SAFETY: a null or stale foreground handle is rejected by these read-only queries.
    let handle = unsafe { GetForegroundWindow() };
    if handle.is_null() {
        return None;
    }
    let mut owner = 0;
    // SAFETY: the PID pointer is a live local and each HWND is used only for a query.
    let workbench = unsafe {
        GetWindowThreadProcessId(handle, &mut owner) != 0 && owner == pid
            && IsWindowVisible(handle) != 0 && GetWindow(handle, GW_OWNER).is_null()
            && GetWindowTextLengthW(handle) > 0
    };
    workbench.then_some(Window(handle))
}

/// Asks Windows to make `window` the foreground window. Windows may refuse
/// (foreground lock); the caller must still check `is_foreground`.
pub fn request_foreground(window: Window) {
    // SAFETY: the handle is only passed back to Win32; a stale handle makes
    // the call fail without side effects.
    let granted = unsafe { SetForegroundWindow(window.0) } != 0;
    if granted || is_foreground(window) {
        return;
    }
    // Foreground lock: Windows grants the switch to the process that sent
    // the last input. One synthetic Alt tap (no other key) makes the hub that
    // process; the current window may briefly see an Alt press.
    const VK_MENU: u16 = 0x12;
    if send_vks(std::iter::once(VK_MENU), 0) {
        let _ = send_vks(std::iter::once(VK_MENU), KEYEVENTF_KEYUP);
        // SAFETY: as above.
        unsafe {
            SetForegroundWindow(window.0);
        }
    }
    if !is_foreground(window) {
        foreground_via_attached_input(window);
    }
}

/// Second fallback, for a foreground held by the shell (the taskbar): joins
/// the hub's input queue to the foreground thread's for one call, so the
/// switch counts as coming from that thread, then detaches again.
fn foreground_via_attached_input(window: Window) {
    // SAFETY: no arguments; returns a handle or null.
    let current = unsafe { GetForegroundWindow() };
    if current.is_null() {
        return;
    }
    // SAFETY: a null process-id pointer is allowed; a stale handle yields 0.
    let holder = unsafe { GetWindowThreadProcessId(current, std::ptr::null_mut()) };
    // SAFETY: no arguments.
    let own = unsafe { GetCurrentThreadId() };
    if holder == 0 || holder == own {
        return;
    }
    // SAFETY: both ids name live threads; the attachment is undone below on
    // every path that made it.
    if unsafe { AttachThreadInput(own, holder, 1) } == 0 {
        return;
    }
    // SAFETY: as in `request_foreground`.
    unsafe {
        SetForegroundWindow(window.0);
    }
    // SAFETY: detaches what the call above attached.
    unsafe {
        AttachThreadInput(own, holder, 0);
    }
}

fn webview_host(window: Window) -> Option<Window> {
    let class = windows_sys::w!("WRY_WEBVIEW");
    // SAFETY: the class is nul-terminated and FindWindowExW only queries the parent.
    let handle = unsafe { FindWindowExW(window.0, std::ptr::null_mut(), class, std::ptr::null()) };
    (!handle.is_null()).then_some(Window(handle))
}

fn focused_child(host: Window) -> Option<Window> {
    // SAFETY: GUITHREADINFO consists of integers, handles and a rectangle.
    let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    // SAFETY: info is a correctly sized live out-parameter; zero selects the foreground thread.
    if unsafe { GetGUIThreadInfo(0, &mut info) } == 0 || info.hwndFocus.is_null() {
        return None;
    }
    // SAFETY: IsChild only compares the supplied handles.
    (unsafe { IsChild(host.0, info.hwndFocus) } != 0).then_some(Window(info.hwndFocus))
}

/// Fences startup input on the actual native keyboard target of an embedded WebView.
#[derive(Default)]
pub(crate) struct KeyboardReady(Option<(Window, Instant)>);

impl KeyboardReady {
    pub(crate) fn check(&mut self, window: Window) -> bool {
        let Some(host) = webview_host(window) else { return true };
        let target = is_foreground(window).then(|| focused_child(host)).flatten();
        match (self.0, target) {
            (Some((previous, since)), Some(current)) if current == previous => since.elapsed() >= Duration::from_millis(80),
            (_, current) => {
                self.0 = current.map(|handle| (handle, Instant::now()));
                false
            }
        }
    }
}

fn keyboard_layout(window: Window) -> HKL {
    // SAFETY: the queries do not write through the optional process-ID pointer.
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(window.0, std::ptr::null_mut())) }
}

fn webview_layout(window: Window) -> Option<HKL> {
    webview_host(window).map(|_| keyboard_layout(window))
}

fn accepts_keyboard(window: Window) -> bool {
    is_foreground(window) && webview_host(window).is_none_or(|host| focused_child(host).is_some())
}

fn virtual_key_input(vk: u16, flags: u32, scancode_layout: Option<HKL>) -> INPUT {
    if let Some(layout) = scancode_layout.filter(|layout| !layout.is_null()) {
        // SAFETY: layout came from GetKeyboardLayout and the call writes no memory.
        let scan = unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, layout) };
        if scan != 0 {
            return key_input(0, scan as u16, flags | KEYEVENTF_SCANCODE);
        }
    }
    key_input(vk, 0, flags)
}

/// Types `text` when the target window is in the foreground. Uses its keyboard
/// layout for ordinary keys and Unicode packets for characters requiring other input.
pub fn type_text(window: Window, text: &str) -> bool {
    if !is_foreground(window) {
        return false;
    }
    let layout = keyboard_layout(window);
    let scancode_layout = webview_host(window).map(|_| layout);
    let mut inputs = Vec::new();
    for unit in text.encode_utf16() {
        // SAFETY: a keyboard layout is an opaque identifier returned by the system.
        let mapping = unsafe { VkKeyScanExW(unit, layout) };
        let modifiers = mapping >> 8;
        if !layout.is_null() && mapping >= 0 && modifiers <= 1 {
            let vk = (mapping as u16) & 0xff;
            if modifiers == 1 {
                inputs.push(virtual_key_input(VK_SHIFT, 0, scancode_layout));
            }
            inputs.extend([virtual_key_input(vk, 0, scancode_layout), virtual_key_input(vk, KEYEVENTF_KEYUP, scancode_layout)]);
            if modifiers == 1 {
                inputs.push(virtual_key_input(VK_SHIFT, KEYEVENTF_KEYUP, scancode_layout));
            }
        } else {
            inputs.extend([key_input(0, unit, KEYEVENTF_UNICODE), key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
        }
    }
    accepts_keyboard(window) && send_keys(&inputs)
}

fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Presses one shortcut chord of the shared keyboard contract: `key` is a
/// lowercase ASCII letter or digit, or `'\n'` for Enter. Virtual-key codes
/// are layout independent for these keys. Returns true when every event was
/// accepted. The caller must have checked `is_foreground` first.
///
/// Only the key-downs are sent here; the returned `HeldChord` sends the
/// key-ups when dropped. A toolkit that samples modifiers once per frame
/// (CUI) would otherwise see Ctrl already released when its frame runs,
/// because a single batch is drained before the frame starts. A person
/// holds a chord across frames; so does the hub.
pub fn send_chord(window: Window, key: char, ctrl: bool, shift: bool) -> Option<HeldChord> {
    if !accepts_keyboard(window) {
        return None;
    }
    const VK_CONTROL: u16 = 0x11;
    const VK_RETURN: u16 = 0x0D;
    let vk = match key {
        '\n' => VK_RETURN,
        'a'..='z' => key.to_ascii_uppercase() as u16,
        '0'..='9' => key as u16,
        _ => return None,
    };
    let mut down = Vec::with_capacity(3);
    if ctrl {
        down.push(VK_CONTROL);
    }
    if shift {
        down.push(VK_SHIFT);
    }
    down.push(vk);
    let held = HeldChord { keys: down, layout: webview_layout(window) };
    if held.press() {
        Some(held)
    } else {
        // Release whatever was accepted; the drop sends the key-ups.
        None
    }
}

/// Presses Escape with no modifier (S19 item 4); released when the returned
/// `HeldChord` drops. The caller must have checked `is_foreground` first.
pub fn send_escape(window: Window) -> Option<HeldChord> {
    if !accepts_keyboard(window) {
        return None;
    }
    const VK_ESCAPE: u16 = 0x1B;
    let held = HeldChord { keys: vec![VK_ESCAPE], layout: webview_layout(window) };
    held.press().then_some(held)
}

/// Keys pressed by `send_chord`; dropping it releases them in reverse order.
pub struct HeldChord {
    keys: Vec<u16>,
    layout: Option<HKL>,
}

impl HeldChord {
    fn press(&self) -> bool {
        let inputs: Vec<_> = self.keys.iter().map(|&key| virtual_key_input(key, 0, self.layout)).collect();
        send_keys(&inputs)
    }
}

impl Drop for HeldChord {
    fn drop(&mut self) {
        // A failed release leaves nothing to recover here; the next chord's
        // key-downs and the run's own checks surface any stuck state.
        let inputs: Vec<_> = self.keys.iter().rev().map(|&key| virtual_key_input(key, KEYEVENTF_KEYUP, self.layout)).collect();
        let _ = send_keys(&inputs);
    }
}

fn send_vks(codes: impl Iterator<Item = u16>, flags: u32) -> bool {
    let inputs: Vec<_> = codes.map(|code| key_input(code, 0, flags)).collect();
    send_keys(&inputs)
}

fn send_keys(inputs: &[INPUT]) -> bool {
    let Ok(count) = u32::try_from(inputs.len()) else {
        return false;
    };
    // SAFETY: `inputs` is a valid array of `count` INPUT structures and the
    // size argument is the true structure size.
    let sent = unsafe { SendInput(count, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    sent == count
}

/// Waits up to `timeout` for the child to exit; returns true if it has.
/// The hub's poll loops wait here, so they wake at once on an exit.
pub fn wait_for_exit(child: &Child, timeout: std::time::Duration) -> bool {
    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: the handle is owned by `child` and valid while it is borrowed;
    // waiting on a process handle has no side effects.
    unsafe { WaitForSingleObject(child.as_raw_handle(), millis) == WAIT_OBJECT_0 }
}

/// Asks the window to close the way the title-bar button does.
pub fn request_close(window: Window) {
    // SAFETY: posting a message to a possibly stale handle is harmless; the
    // call fails without side effects if the window is gone.
    unsafe {
        PostMessageW(window.0, WM_CLOSE, 0, 0);
    }
}

/// Minimises the window the way its title-bar button does (a system command
/// the toolkit's own window procedure handles).
pub fn minimize(window: Window) {
    // SAFETY: posting to a possibly stale handle is harmless; it fails
    // without side effects.
    unsafe {
        PostMessageW(window.0, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
    }
}

/// Restores a minimised window the way clicking its taskbar button does.
pub fn restore(window: Window) {
    // SAFETY: as in `minimize`.
    unsafe {
        PostMessageW(window.0, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
    }
}

/// True while the window is minimised.
pub fn is_minimized(window: Window) -> bool {
    // SAFETY: reads window state only; a stale handle yields 0.
    unsafe { IsIconic(window.0) != 0 }
}

/// True while the window is shown (not hidden to the tray).
pub fn is_visible(window: Window) -> bool {
    // SAFETY: reads window state only; a stale handle yields 0.
    unsafe { IsWindowVisible(window.0) != 0 }
}

/// The hidden window that owns `pid`'s tray icon (`pulsebench-tray`).
pub fn tray_window(pid: u32) -> Option<Window> {
    let class: Vec<u16> = pulsebench_tray::TRAY_CLASS.encode_utf16().chain(Some(0)).collect();
    let mut after: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: `class` is NUL-terminated and outlives the call; a null
        // parent searches top-level windows after `after`.
        after = unsafe { FindWindowExW(std::ptr::null_mut(), after, class.as_ptr(), std::ptr::null()) };
        if after.is_null() {
            return None;
        }
        let mut owner = 0u32;
        // SAFETY: `after` came from FindWindowExW; `owner` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(after, &mut owner) };
        if owner == pid {
            return Some(Window(after));
        }
    }
}

/// Clicks the tray icon the way the shell reports a left click: the icon's
/// callback message with `WM_LBUTTONUP`. The click's foreground right is
/// passed to `pid`, as the shell does for a real click.
pub fn click_tray(tray: Window, pid: u32) {
    // SAFETY: plain calls; a refused grant or a stale handle fails harmlessly.
    unsafe {
        AllowSetForegroundWindow(pid);
        PostMessageW(tray.0, pulsebench_tray::TRAY_CALLBACK, 1, WM_LBUTTONUP as LPARAM);
    }
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct ProcessMetrics {
    /// Cumulative soft and hard page faults reported by the OS.
    pub page_fault_count: u32,
    pub working_set_bytes: u64,
    pub peak_working_set_bytes: u64,
    pub private_bytes: u64,
    pub peak_commit_bytes: u64,
    /// Private pages resident in RAM: Task Manager's "Memory" column.
    pub private_working_set_bytes: u64,
    pub cpu_user_ms: u64,
    pub cpu_kernel_ms: u64,
}

fn filetime_ms(t: FILETIME) -> u64 {
    // FILETIME counts 100 ns units.
    ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) / 10_000
}

/// PROCESS_MEMORY_COUNTERS_EX2 (Windows 10 1809 and later): the EX counters,
/// then the private working set and the shared commit.
#[repr(C)]
struct MemoryCountersEx2 {
    ex: PROCESS_MEMORY_COUNTERS_EX,
    private_working_set: usize,
    _shared_commit: u64,
}

/// Memory and CPU counters of the child process itself (not its tree).
pub fn process_metrics(child: &Child) -> Option<ProcessMetrics> {
    metrics_for_handle(child.as_raw_handle())
}

pub(crate) fn metrics_for_handle(handle: std::os::windows::io::RawHandle) -> Option<ProcessMetrics> {
    // SAFETY: zero is a valid bit pattern for these plain C structures.
    let mut counters: MemoryCountersEx2 = unsafe { std::mem::zeroed() };
    counters.ex.cb = std::mem::size_of::<MemoryCountersEx2>() as u32;
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: `handle` is valid while `child` is borrowed; every out-pointer is a live
    // local of the documented type; the repr(C) EX2 layout begins with
    // PROCESS_MEMORY_COUNTERS and `cb` tells Windows which version to fill.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            &mut counters as *mut MemoryCountersEx2 as *mut PROCESS_MEMORY_COUNTERS,
            counters.ex.cb,
        ) != 0
            && GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0
    };
    let mem = &counters.ex;
    ok.then(|| ProcessMetrics {
        page_fault_count: mem.PageFaultCount,
        private_working_set_bytes: counters.private_working_set as u64,
        working_set_bytes: mem.WorkingSetSize as u64,
        peak_working_set_bytes: mem.PeakWorkingSetSize as u64,
        private_bytes: mem.PrivateUsage as u64,
        peak_commit_bytes: mem.PeakPagefileUsage as u64,
        cpu_user_ms: filetime_ms(user),
        cpu_kernel_ms: filetime_ms(kernel),
    })
}

/// Kernel handles, GDI objects and USER objects the process holds now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct HandleCounts {
    pub handles: u32,
    pub gdi: u32,
    pub user: u32,
}

/// Handle and GUI-object counts of the child process, if readable.
pub fn handle_counts(child: &Child) -> Option<HandleCounts> {
    counts_for_handle(child.as_raw_handle())
}

pub(crate) fn counts_for_handle(handle: std::os::windows::io::RawHandle) -> Option<HandleCounts> {
    let mut handles = 0u32;
    // SAFETY: `handle` is owned by `child` and valid while it is borrowed;
    // `handles` is a live local.
    let ok = unsafe { GetProcessHandleCount(handle, &mut handles) != 0 };
    // SAFETY: as above; GetGuiResources only reads the process handle.
    let (gdi, user) = unsafe {
        (
            GetGuiResources(handle, GR_GDIOBJECTS),
            GetGuiResources(handle, GR_USEROBJECTS),
        )
    };
    ok.then_some(HandleCounts { handles, gdi, user })
}

/// Moves the cursor into the window's content (right of the navigation
/// sidebar, below the toolbar) and turns the mouse wheel `notches` times;
/// positive scrolls down. Returns false if the system refused the input.
pub fn wheel_over(window: Window, notches: i32) -> bool {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` is a live local; a stale handle makes the call fail.
    if unsafe { GetWindowRect(window.0, &mut rect) } == 0 {
        return false;
    }
    let x = rect.left + (rect.right - rect.left) * 3 / 5;
    let y = rect.top + (rect.bottom - rect.top) * 3 / 5;
    // SAFETY: plain coordinates; fails harmlessly off-screen.
    if unsafe { SetCursorPos(x, y) } == 0 {
        return false;
    }
    let step = if notches >= 0 { -(WHEEL_DELTA as i32) } else { WHEEL_DELTA as i32 };
    for _ in 0..notches.unsigned_abs() {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    // Two's complement: the API wants the signed delta in a u32.
                    mouseData: u32::from_ne_bytes(step.to_ne_bytes()),
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: one fully initialised INPUT with its exact size.
        let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
        if sent != 1 {
            return false;
        }
    }
    true
}

/// (total, available) physical memory in bytes.
pub fn physical_memory() -> Option<(u64, u64)> {
    // SAFETY: zero is a valid bit pattern; dwLength is set before the call.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `status` is a live, correctly sized structure.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) != 0 };
    ok.then_some((status.ullTotalPhys, status.ullAvailPhys))
}

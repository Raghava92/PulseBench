//! Stage 8: when the contender's window actually updated on screen.
//!
//! DXGI Desktop Duplication hands over every frame DWM composed, with the
//! rectangles that were redrawn and the QPC time of the present. Only redraws
//! inside the contender's window count. This is framework-neutral: it sees
//! the composed result whatever API the app draws with (D3D, GL, Vulkan,
//! GDI, software). The pointer is drawn separately and never counts.
//!
//! All `unsafe` of this module is a COM or Win32 call with its own SAFETY note.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_MOVE_RECT,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

/// How long one wait for a frame may block, so `stop` is seen promptly.
const ACQUIRE_TIMEOUT_MS: u32 = 20;

/// One composed frame that redrew part of the contender's window.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// QPC time DWM presented the frame.
    pub qpc: i64,
    /// Redrawn pixels inside the window (dirty plus moved rectangles).
    pub area: u64,
    /// Window area in pixels when the frame arrived.
    pub window_area: u64,
}

/// The QPC clock now.
pub fn qpc_now() -> i64 {
    let mut now = 0i64;
    // SAFETY: writes one i64 we own; cannot fail on Windows XP and later.
    let _ = unsafe { QueryPerformanceCounter(&mut now) };
    now
}

/// QPC ticks to milliseconds.
pub fn qpc_ms(ticks: i64) -> f64 {
    let mut freq = 0i64;
    // SAFETY: writes one i64 we own; cannot fail on Windows XP and later.
    let _ = unsafe { QueryPerformanceFrequency(&mut freq) };
    if freq <= 0 { 0.0 } else { ticks as f64 * 1000.0 / freq as f64 }
}

/// A running Desktop Duplication watch over one window.
pub struct Watch {
    stop: Arc<AtomicBool>,
    frames: Arc<Mutex<Vec<Frame>>>,
    thread: Option<JoinHandle<Result<(), String>>>,
    /// The display's refresh rate in Hz.
    pub refresh_hz: f64,
}

impl Watch {
    /// Starts watching the window `hwnd` (raw handle). Fails when the
    /// display cannot be duplicated (remote session, protected content).
    pub fn start(hwnd: isize) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(Mutex::new(Vec::new()));
        let (ready_tx, ready_rx) = mpsc::channel();
        let (s, f) = (stop.clone(), frames.clone());
        let thread = std::thread::spawn(move || watch_thread(hwnd, &s, &f, &ready_tx));
        match ready_rx.recv() {
            Ok(Ok(refresh_hz)) => Ok(Self { stop, frames, thread: Some(thread), refresh_hz }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(thread.join().map_or_else(|_| "watch thread panicked".into(), |r| format!("{r:?}"))),
        }
    }

    /// Frames presented at or after `since` (QPC) that redrew at least
    /// `min_share` of the window.
    pub fn frames_since(&self, since: i64, min_share: f64) -> Vec<Frame> {
        let frames = self.frames.lock().map(|f| f.clone()).unwrap_or_default();
        frames
            .into_iter()
            .filter(|f| f.qpc >= since && f.area as f64 >= f.window_area as f64 * min_share)
            .collect()
    }

    /// Stops the watch; returns the thread's error, if it failed.
    pub fn stop(mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Relaxed);
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            Some(Err(_)) => Err("watch thread panicked".into()),
            None => Ok(()),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The window's bounds in physical desktop pixels, as DWM draws it.
fn window_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live local of exactly the size passed.
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    ok.ok().map(|()| rect)
}

/// The adapter output showing the window's centre.
fn output_for(rect: &RECT) -> Result<(IDXGIAdapter1, IDXGIOutput, RECT), String> {
    let (cx, cy) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
    // SAFETY: plain factory creation; the result is an owned COM pointer.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| format!("DXGI factory: {e}"))?;
    for a in 0.. {
        // SAFETY: enumeration by index; an out-of-range index returns an error.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(a) }) else { break };
        for o in 0.. {
            // SAFETY: as above, per adapter.
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else { break };
            // SAFETY: GetDesc fills an owned struct.
            let Ok(desc) = (unsafe { output.GetDesc() }) else { continue };
            let d = desc.DesktopCoordinates;
            if (d.left..d.right).contains(&cx) && (d.top..d.bottom).contains(&cy) {
                return Ok((adapter, output, d));
            }
        }
    }
    Err("no display output shows the window".into())
}

fn duplicate(adapter: &IDXGIAdapter1, output: &IDXGIOutput) -> Result<(IDXGIOutputDuplication, f64), String> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: all out-pointers are live locals; the adapter is a valid COM pointer.
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .map_err(|e| format!("D3D11 device: {e}"))?;
    let device = device.ok_or("D3D11 device: none returned")?;
    let output1: IDXGIOutput1 = output.cast().map_err(|e| format!("IDXGIOutput1: {e}"))?;
    // SAFETY: valid device and output; returns an owned duplication.
    let dup = unsafe { output1.DuplicateOutput(&device) }.map_err(|e| format!("DuplicateOutput: {e}"))?;
    // SAFETY: GetDesc fills an owned struct.
    let mode = unsafe { dup.GetDesc() }.ModeDesc.RefreshRate;
    let hz = if mode.Denominator == 0 { 60.0 } else { f64::from(mode.Numerator) / f64::from(mode.Denominator) };
    Ok((dup, hz))
}

fn watch_thread(
    hwnd: isize,
    stop: &AtomicBool,
    frames: &Mutex<Vec<Frame>>,
    ready: &mpsc::Sender<Result<f64, String>>,
) -> Result<(), String> {
    // SAFETY: sets only this thread's DPI context, so every rectangle
    // below is in physical pixels like the duplicated desktop.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let hwnd = HWND(hwnd as *mut _);
    let setup = window_bounds(hwnd)
        .ok_or_else(|| "window bounds unavailable".to_string())
        .and_then(|rect| output_for(&rect))
        .and_then(|(adapter, output, desk)| duplicate(&adapter, &output).map(|(dup, hz)| (dup, hz, desk)));
    let (dup, hz, desk) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e.clone()));
            return Err(e);
        }
    };
    let _ = ready.send(Ok(hz));
    while !stop.load(Ordering::Relaxed) {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: both out-pointers are live locals; the duplication is valid.
        match unsafe { dup.AcquireNextFrame(ACQUIRE_TIMEOUT_MS, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
            Err(e) => return Err(format!("AcquireNextFrame: {e}")),
        }
        if info.LastPresentTime != 0 && info.TotalMetadataBufferSize > 0 {
            if let Some(win) = window_bounds(hwnd).map(|r| offset(r, &desk)) {
                let area = redrawn_area(&dup, info.TotalMetadataBufferSize, &win);
                let window_area = rect_area(&win);
                if let Ok(mut list) = frames.lock() {
                    list.push(Frame { qpc: info.LastPresentTime, area, window_area });
                }
            }
        }
        drop(resource);
        // SAFETY: a frame was acquired above and is released exactly once.
        let _ = unsafe { dup.ReleaseFrame() };
    }
    Ok(())
}

/// `r` in the output's own coordinates.
fn offset(r: RECT, desk: &RECT) -> RECT {
    RECT { left: r.left - desk.left, top: r.top - desk.top, right: r.right - desk.left, bottom: r.bottom - desk.top }
}

fn rect_area(r: &RECT) -> u64 {
    (r.right - r.left).max(0) as u64 * (r.bottom - r.top).max(0) as u64
}

fn overlap(a: &RECT, b: &RECT) -> u64 {
    let r = RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    rect_area(&r)
}

/// Pixels of the window covered by this frame's dirty and moved rectangles
/// (overlaps between rectangles may count twice; only the share matters).
fn redrawn_area(dup: &IDXGIOutputDuplication, bytes: u32, win: &RECT) -> u64 {
    let mut area = 0u64;
    let move_size = std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>();
    let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); bytes as usize / move_size + 1];
    let mut used = 0u32;
    // SAFETY: the buffer holds the byte count passed; `used` receives the bytes written.
    if unsafe { dup.GetFrameMoveRects((moves.len() * move_size) as u32, moves.as_mut_ptr(), &mut used) }.is_ok() {
        let n = used as usize / move_size;
        area += moves[..n].iter().map(|m| overlap(&m.DestinationRect, win)).sum::<u64>();
    }
    let rect_size = std::mem::size_of::<RECT>();
    let mut dirty = vec![RECT::default(); bytes as usize / rect_size + 1];
    // SAFETY: as above, for the dirty rectangles.
    if unsafe { dup.GetFrameDirtyRects((dirty.len() * rect_size) as u32, dirty.as_mut_ptr(), &mut used) }.is_ok() {
        let n = used as usize / rect_size;
        area += dirty[..n].iter().map(|d| overlap(d, win)).sum::<u64>();
    }
    area
}

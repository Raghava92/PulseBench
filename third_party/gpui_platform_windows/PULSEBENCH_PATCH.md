# gpui_platform_windows 0.3.0 with demand-driven frames

This folder is the crates.io package `gpui_platform_windows 0.3.0`, unchanged
except for `src/window.rs`, `src/platform.rs` and `src/events.rs`. The GPUI Kit
contender (`apps/gpui/Cargo.toml`) uses it through `[patch.crates-io]`.

## The defect

The `VSyncProvider` thread calls `RedrawWindow(RDW_INVALIDATE)` on every
window at every vsync, whether or not GPUI has anything to draw. The UI thread
therefore wakes 60 times a second, runs the frame-request callback, finds no
work and sleeps again. Stage 8 measured 1.4–1.7 % CPU while open and idle, and
while minimised; every other contender sleeps (0.0–0.2 %).

GPUI already has a demand-driven protocol for this. Invalidating a view calls
the platform's `frame_waker`. A frame that leaves work behind (animation,
next-frame callbacks, a throttled frame) calls `schedule_frame`. macOS
implements both; the Windows platform implemented neither.

## The fix

- Each window has a `frame_wanted` flag, set at creation.
- `frame_waker` and `schedule_frame` set it.
- The vsync thread invalidates a window only when it takes the flag. Every
  30th vsync (about 0.5 s) it invalidates every window anyway, as a safety net.
- A draw deferred because another draw is in progress sets the flag again.
- Paints that Windows itself requests (resize, uncover) are unchanged.

This fix belongs upstream in GPUI.

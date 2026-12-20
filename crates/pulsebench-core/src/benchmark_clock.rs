//! Process-independent timestamps for Windows benchmark logs.

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
}

/// Returns the current system performance counter in ticks.
pub fn ticks() -> Option<i64> {
    #[cfg(windows)]
    {
        let mut value = 0;
        // SAFETY: Windows writes one signed 64-bit value into the live local.
        (unsafe { QueryPerformanceCounter(&mut value) } != 0).then_some(value)
    }
    #[cfg(not(windows))]
    None
}

/// Returns the Windows performance counter frequency in ticks per second.
pub fn frequency() -> Option<i64> {
    #[cfg(windows)]
    {
        let mut value = 0;
        // SAFETY: Windows writes one signed 64-bit value into the live local.
        (unsafe { QueryPerformanceFrequency(&mut value) } != 0 && value > 0).then_some(value)
    }
    #[cfg(not(windows))]
    None
}

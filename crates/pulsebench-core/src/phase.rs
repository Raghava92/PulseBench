//! Stage 6 start-up profiling: when `PULSEBENCH_PHASES` is set, `mark`
//! prints the milliseconds since the first `mark` call of the process to
//! stderr, one line per phase. Unset (every benchmark run), it does nothing
//! beyond one environment lookup on the first call.

use std::sync::OnceLock;
use std::time::Instant;

/// Environment variable that switches the phase lines on.
pub const PHASES_ENV: &str = "PULSEBENCH_PHASES";

/// The first call's instant, or `None` when phases are off.
fn origin() -> Option<Instant> {
    static ORIGIN: OnceLock<Option<Instant>> = OnceLock::new();
    *ORIGIN.get_or_init(|| std::env::var_os(PHASES_ENV).map(|_| Instant::now()))
}

/// Prints `phase <ms> <name>` to stderr when phases are on. Call it first at
/// the top of `main`, so later phases count from there.
pub fn mark(name: &str) {
    if let Some(start) = origin() {
        eprintln!("phase {:>8.1} {name}", start.elapsed().as_secs_f64() * 1000.0);
    }
}

//! S22: what the app costs in each window state.
//!
//! Each run is two launches on a fresh profile.
//!
//! Launch 1, "Minimise to tray" saved off:
//! 1. Active: 150 keyboard actions over every page (the S21 lap), each
//!    confirmed by the app's own `action` marker.
//! 2. Open, not used: foreground and visible, no input.
//! 3. Minimised to the taskbar, by the title-bar button's system command;
//!    then restored by SC_RESTORE, as a taskbar click does.
//!
//! Launch 2, "Minimise to tray" saved on (the default):
//! the same 150 actions (not reported; they bring memory to the state of
//! launch 1), then
//! 4. Minimised to the tray: the same system command, after which the
//!    window must be hidden; then restored by a click on the tray icon.
//!
//! The resting states settle for 3 s, then are sampled once a second for
//! 10 s. Each state reports CPU (time over wall time, percent of one core),
//! private bytes (commit), working set, and the private working set, which
//! is Task Manager's "Memory" column. After each restore, 100 ms later, one
//! action must still be answered; a first shortcut that goes unanswered is
//! recorded as a lost key and sent again.

use crate::persist::Session;
use crate::soak::lap;
use crate::win::{self, Window};
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::{Page, SETTING_TRAY};
use pulsebench_core::identity::DB_FILE;
use pulsebench_core::markers::{EV_TRAY, TRAY_HIDDEN, TRAY_ICON};
use pulsebench_core::shortcut::Action;
use pulsebench_core::Store;
use serde::Serialize;
use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ACTIVE_ACTIONS: usize = 150;
const ACTIVE_SAMPLE_EVERY: usize = 15;
const SETTLE: Duration = Duration::from_secs(3);
const MEASURE: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_secs(1);
const STATE_CHANGE: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(50);
/// A person presses a key no sooner than this after the window reappears.
const REACTION: Duration = Duration::from_millis(100);
const MIB: f64 = 1024.0 * 1024.0;

/// Resource use while the app was in one state.
#[derive(Serialize, Default)]
struct StateUse {
    cpu_pct: Option<f64>,
    private_mib_median: Option<f64>,
    private_mib_peak: Option<f64>,
    working_set_mib_median: Option<f64>,
    /// Task Manager's "Memory" column.
    private_working_set_mib_median: Option<f64>,
    private_working_set_mib_last: Option<f64>,
    samples: usize,
}

/// How the window came back from a resting state.
#[derive(Serialize, Default)]
struct Restore {
    /// From the restore command until the window holds the foreground, ms.
    foreground_ms: Option<f64>,
    /// The first shortcut, sent `REACTION` later, until the app answered, ms.
    action_ms: Option<f64>,
    /// The first shortcut went unanswered and a second one was needed.
    first_key_lost: bool,
}

#[derive(Serialize, Default)]
struct Sample {
    run: usize,
    verdict: String,
    active: Option<StateUse>,
    open_idle: Option<StateUse>,
    minimized: Option<StateUse>,
    /// Restore from the taskbar (launch 1).
    restore: Restore,
    exit: String,
    /// Verdict of launch 2.
    tray_verdict: String,
    /// The app reported its tray icon (`tray` marker, detail `icon`).
    tray_icon: bool,
    tray: Option<StateUse>,
    /// From the minimise command until the window was hidden, ms.
    tray_hide_ms: Option<f64>,
    /// Restore by a click on the tray icon (launch 2).
    tray_restore: Restore,
    tray_exit: String,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    scenario: &'static str,
    candidate: String,
    profile: &'static str,
    started_unix_s: u64,
    method: &'static str,
    samples: Vec<Sample>,
}

fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(sorted[n / 2]),
        _ => Some((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0),
    }
}

/// CPU time and memory samples over one state.
struct Meter {
    cpu_start: Option<u64>,
    started: Instant,
    private: Vec<f64>,
    working_set: Vec<f64>,
    private_working_set: Vec<f64>,
}

fn cpu_ms(child: &Child) -> Option<u64> {
    win::process_metrics(child).map(|m| m.cpu_user_ms + m.cpu_kernel_ms)
}

impl Meter {
    fn start(child: &Child) -> Self {
        Self {
            cpu_start: cpu_ms(child),
            started: Instant::now(),
            private: Vec::new(),
            working_set: Vec::new(),
            private_working_set: Vec::new(),
        }
    }

    fn sample(&mut self, child: &Child) {
        if let Some(m) = win::process_metrics(child) {
            self.private.push(m.private_bytes as f64 / MIB);
            self.working_set.push(m.working_set_bytes as f64 / MIB);
            self.private_working_set.push(m.private_working_set_bytes as f64 / MIB);
        }
    }

    fn finish(self, child: &Child) -> StateUse {
        let wall_ms = self.started.elapsed().as_secs_f64() * 1000.0;
        let cpu_pct = match (self.cpu_start, cpu_ms(child)) {
            (Some(a), Some(b)) => Some(b.saturating_sub(a) as f64 * 100.0 / wall_ms.max(1.0)),
            _ => None,
        };
        StateUse {
            cpu_pct,
            private_mib_median: median(&self.private),
            private_mib_peak: self.private.iter().copied().reduce(f64::max),
            working_set_mib_median: median(&self.working_set),
            private_working_set_mib_median: median(&self.private_working_set),
            private_working_set_mib_last: self.private_working_set.last().copied(),
            samples: self.private.len(),
        }
    }
}

/// State 1: every page, task edits, table sorts, the tour, theme toggles.
fn active(session: &mut Session) -> Res<Result<StateUse, String>> {
    let mut meter = Meter::start(&session.child);
    for (i, action) in lap().into_iter().cycle().take(ACTIVE_ACTIONS).enumerate() {
        if let Err(reason) = session.drive(action)? {
            return Ok(Err(format!("{reason} (active action {})", i + 1)));
        }
        if (i + 1) % ACTIVE_SAMPLE_EVERY == 0 {
            meter.sample(&session.child);
        }
    }
    Ok(Ok(meter.finish(&session.child)))
}

/// A resting state: settle, then sample once a second.
fn rest(child: &Child) -> Result<StateUse, String> {
    let exited = || "FAILED: process exited while resting".to_string();
    if win::wait_for_exit(child, SETTLE) {
        return Err(exited());
    }
    let mut meter = Meter::start(child);
    let end = Instant::now() + MEASURE;
    while Instant::now() < end {
        if win::wait_for_exit(child, TICK) {
            return Err(exited());
        }
        meter.sample(child);
    }
    Ok(meter.finish(child))
}

/// Polls `done` until it holds or `limit` passes; false on timeout or exit.
fn wait_until(child: &Child, limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if done() {
            return true;
        }
        if win::wait_for_exit(child, POLL) {
            return false;
        }
    }
    done()
}

/// Sends `bring_back`, waits for the window in the foreground, then checks
/// that the first action 100 ms later is answered.
fn come_back(session: &mut Session, bring_back: impl Fn(), out: &mut Restore) -> Res<Result<(), String>> {
    let window = session.window;
    let started = Instant::now();
    bring_back();
    // The forced switch is a last resort: its Alt tap, if the window already
    // has the keyboard, opens a menu bar's keyboard mode (CUI), which then
    // takes the next chord.
    let shown = || win::is_visible(window) && !win::is_minimized(window) && win::is_foreground(window);
    let mut back = wait_until(&session.child, STATE_CHANGE, shown);
    if !back && win::is_visible(window) && !win::is_minimized(window) {
        win::request_foreground(window);
        back = wait_until(&session.child, STATE_CHANGE, shown);
    }
    if !back {
        return Ok(Err("NOT VERIFIED: the window did not come back to the foreground".to_string()));
    }
    out.foreground_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
    if win::wait_for_exit(&session.child, REACTION) {
        return Ok(Err("FAILED: process exited after restore".to_string()));
    }
    let mut answer = session.drive(Action::Show(Page::Notes))?;
    if matches!(&answer, Err(reason) if reason.starts_with("FAILED: no response")) {
        // A dropped key, not a hang: the app's count did not move, so the
        // same action is expected again.
        out.first_key_lost = true;
        answer = session.drive(Action::Show(Page::Notes))?;
    }
    match answer {
        Ok(ms) => out.action_ms = Some(ms),
        Err(reason) => return Ok(Err(format!("{reason} (after restore)"))),
    }
    Ok(Ok(()))
}

/// State 3 and its restore from the taskbar.
fn minimized(session: &mut Session, sample: &mut Sample) -> Res<Result<(), String>> {
    let window = session.window;
    win::minimize(window);
    if !wait_until(&session.child, STATE_CHANGE, || win::is_minimized(window)) {
        return Ok(Err("NOT VERIFIED: the window did not minimise".to_string()));
    }
    match rest(&session.child) {
        Ok(state) => sample.minimized = Some(state),
        Err(reason) => return Ok(Err(reason)),
    }
    come_back(session, || win::restore(window), &mut sample.restore)
}

fn walk(session: &mut Session, sample: &mut Sample) -> Res<Result<(), String>> {
    match active(session)? {
        Ok(state) => sample.active = Some(state),
        Err(reason) => return Ok(Err(reason)),
    }
    match rest(&session.child) {
        Ok(state) => sample.open_idle = Some(state),
        Err(reason) => return Ok(Err(reason)),
    }
    minimized(session, sample)
}

/// True once the app has reported a `tray` marker with `detail`.
fn saw_tray(session: &mut Session, detail: &str) -> bool {
    let fresh = session.fresh();
    session.other.extend(fresh.into_iter().filter(|m| m.ev == EV_TRAY));
    session.other.iter().any(|m| m.ev == EV_TRAY && m.detail == detail)
}

/// State 4: minimise with the tray setting on, rest hidden, click the icon.
fn to_tray(session: &mut Session, sample: &mut Sample) -> Res<Result<(), String>> {
    let window = session.window;
    let pid = session.child.id();
    if let Err(reason) = active(session)? {
        return Ok(Err(reason));
    }
    sample.tray_icon = saw_tray(session, TRAY_ICON);
    let Some(icon) = win::tray_window(pid).filter(|_| sample.tray_icon) else {
        return Ok(Err("FAILED: no tray icon".to_string()));
    };
    if win::wait_for_exit(&session.child, SETTLE) {
        return Ok(Err("FAILED: process exited before minimise".to_string()));
    }
    let started = Instant::now();
    win::minimize(window);
    let hidden = |w: Window| !win::is_visible(w);
    if !wait_until(&session.child, STATE_CHANGE, || hidden(window)) {
        return Ok(Err("FAILED: minimise did not hide the window to the tray".to_string()));
    }
    sample.tray_hide_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
    if !saw_tray(session, TRAY_HIDDEN) {
        return Ok(Err("FAILED: no `tray hidden` marker".to_string()));
    }
    match rest(&session.child) {
        Ok(state) => sample.tray = Some(state),
        Err(reason) => return Ok(Err(reason)),
    }
    come_back(session, || win::click_tray(icon, pid), &mut sample.tray_restore)
}

/// Saves the minimise-to-tray setting into the freshly seeded profile.
fn save_tray(data_dir: &Path, on: bool) -> Res<()> {
    let store = Store::open(&data_dir.join(DB_FILE))?;
    store.set_setting(SETTING_TRAY, if on { "on" } else { "off" })?;
    Ok(())
}

/// One launch: `walk` decides the verdict; returns (verdict, exit).
fn launch(
    exe: &Path,
    data_dir: &Path,
    markers: &Path,
    sample: &mut Sample,
    walk: fn(&mut Session, &mut Sample) -> Res<Result<(), String>>,
) -> Res<(String, String)> {
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => return Ok((reason, String::new())),
    };
    let verdict = match walk(&mut session, sample)? {
        Ok(()) => "VERIFIED".to_string(),
        Err(reason) => reason,
    };
    Ok((verdict, session.close()?))
}

fn run_one(opts: &Opts, candidate: &str, exe: &Path, markers: &Path, sample: &mut Sample) -> Res<()> {
    let data_dir = profile_dir(&opts.root, candidate);
    reseed(opts, candidate)?;
    save_tray(&data_dir, false)?;
    (sample.verdict, sample.exit) = launch(exe, &data_dir, markers, sample, walk)?;
    reseed(opts, candidate)?;
    save_tray(&data_dir, true)?;
    (sample.tray_verdict, sample.tray_exit) = launch(exe, &data_dir, markers, sample, to_tray)?;
    Ok(())
}

fn show(state: &Option<StateUse>) -> String {
    state.as_ref().map_or("-".into(), |s| {
        format!(
            "cpu {:.1}% tm {:.1} MiB",
            s.cpu_pct.unwrap_or(f64::NAN),
            s.private_working_set_mib_median.unwrap_or(f64::NAN)
        )
    })
}

const METHOD: &str = concat!(
    "Fresh profile per launch, two launches per run. Launch 1, minimise-to-tray saved off: 150 confirmed Ctrl ",
    "chords (active), then 3 s settle and 10 s at 1 Hz with no input in the foreground (open, not used), then ",
    "WM_SYSCOMMAND SC_MINIMIZE, 3 s settle and 10 s at 1 Hz (minimised); SC_RESTORE, 100 ms, then one confirmed ",
    "action. Launch 2, minimise-to-tray saved on: tray icon marker and window required, the same 150 chords ",
    "(not reported), 3 s pause, SC_MINIMIZE must hide the window, 3 s settle and 10 s at 1 Hz (tray); a left ",
    "click posted to the icon's callback (WM_LBUTTONUP, foreground right granted as the shell does), 100 ms, ",
    "then one confirmed action"
);

/// `run --scenario s22`.
pub fn states(opts: &Opts) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts.exe.clone().unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-s22-markers.jsonl"));
    let mut samples = Vec::with_capacity(opts.runs);
    for run in 1..=opts.runs {
        let mut sample = Sample { run, ..Sample::default() };
        run_one(opts, candidate, &exe, &markers, &mut sample)?;
        println!(
            "run {run:>2}: active {}; open {}; minimised {}; {} | tray {}; {}",
            show(&sample.active),
            show(&sample.open_idle),
            show(&sample.minimized),
            sample.verdict,
            show(&sample.tray),
            sample.tray_verdict
        );
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;
    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S22",
        candidate: candidate.to_string(),
        profile: opts.profile.name(),
        started_unix_s,
        method: METHOD,
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-s22.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let ok = |v: &str| v == "VERIFIED";
    let verified = report.samples.iter().filter(|s| ok(&s.verdict) && ok(&s.tray_verdict)).count();
    println!("verified {verified}/{} runs; raw results: {}", report.samples.len(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::median;

    #[test]
    fn median_of_odd_even_and_empty() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }
}

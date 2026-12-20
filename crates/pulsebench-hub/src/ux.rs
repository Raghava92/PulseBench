//! Stage 8, S20: what a person sees, on the bench profile (10k rows).
//!
//! 1. Navigation: every page in turn, six rounds. Per switch: when the app
//!    reported handling it (its `action` marker), when the window first
//!    visibly redrew, and when it went quiet (animations included).
//! 2. Smoothness: wheel-scroll the Data Lab with a 16 ms wait between notches and
//!    time every composed frame that redrew the window: frames per second,
//!    frame-interval percentiles, and the share of intervals longer than two
//!    refresh periods. Actual input timing helps interpret redraw gaps on
//!    apps that only redraw on change.
//! 3. Idle: CPU time and redraws over 3 s with no input, after a 2 s rest.
//! 4. Accessibility: the UI Automation tree on every page.
//!
//! Screen times come from DXGI Desktop Duplication (`screen.rs`), so every
//! framework is timed on what DWM composed, not on its own claims.

use crate::persist::Session;
use crate::screen::{qpc_ms, qpc_now, Watch};
use crate::stats::{summarize, Summary};
use crate::uia::{tree_stats, TreeStats};
use crate::win;
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::Page;
use pulsebench_core::fixture::Profile;
use pulsebench_core::shortcut::Action;
use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A frame counts as a visible redraw when it touches this share of the window
/// (a blinking caret does not; a page switch or a scrolled list does).
const MIN_SHARE: f64 = 0.005;
/// No redraw for this long means the window has settled.
const QUIET_MS: f64 = 250.0;
/// A switch that never settles is cut off here (continuous redraw).
const SETTLE_MAX: Duration = Duration::from_secs(2);
const NAV_ROUNDS: usize = 6;
const PAGES: [Page; 5] = [Page::Tasks, Page::Data, Page::Settings, Page::Controls, Page::Notes];
const SCROLL_NOTCHES: usize = 240;
const SCROLL_GAP: Duration = Duration::from_millis(16);
const IDLE: Duration = Duration::from_secs(3);
/// Rest before the idle window, so the tail of a scroll animation (scroll
/// bars fading, inertia) is not counted as idle cost.
const IDLE_REST: Duration = Duration::from_secs(2);
const STEP: Duration = Duration::from_millis(10);
const FOREGROUND_STABLE: Duration = Duration::from_millis(100);
const ACTIVATION_TRANSITION: Duration = Duration::from_millis(250);

#[derive(Serialize, Default)]
struct Sample {
    run: usize,
    verdict: String,
    refresh_hz: Option<f64>,
    failed_step: Option<String>,
    foreground_pid_on_failure: Option<u32>,
    capture_hwnd: Option<isize>,
    nav_handled_ms: Option<Summary>,
    nav_first_paint_ms: Option<Summary>,
    nav_settled_ms: Option<Summary>,
    nav_unseen: usize,
    scroll_first_paint_ms: Option<f64>,
    scroll_input_gap_ms: Option<Summary>,
    scroll_fps: Option<f64>,
    scroll_frame_ms: Option<Summary>,
    scroll_stutter_pct: Option<f64>,
    idle_cpu_pct: Option<f64>,
    idle_redraws_per_s: Option<f64>,
    uia_pages: Vec<TreeStats>,
    exit: String,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    scenario: &'static str,
    candidate: String,
    profile: &'static str,
    started_unix_s: u64,
    method: &'static str,
    not_measured: &'static str,
    samples: Vec<Sample>,
}

/// Waits until the window has been quiet for `QUIET_MS` (or `SETTLE_MAX`);
/// returns (first visible redraw, last redraw) in ms after `since`.
fn settle(session: &Session, watch: &Watch, since: i64) -> (Option<f64>, Option<f64>) {
    let start = Instant::now();
    loop {
        win::wait_for_exit(&session.child, STEP);
        let frames = watch.frames_since(since, MIN_SHARE);
        let last = frames.last().map(|f| f.qpc);
        let quiet = qpc_ms(qpc_now() - last.unwrap_or(since));
        if quiet >= QUIET_MS || start.elapsed() > SETTLE_MAX {
            let first = frames.first().map(|f| qpc_ms(f.qpc - since));
            return (first, last.map(|l| qpc_ms(l - since)));
        }
    }
}

fn await_foreground(session: &Session, startup: bool) -> Result<(), String> {
    let limit = if startup { crate::run::FOREGROUND_GRACE } else { ACTIVATION_TRANSITION };
    if startup && !win::is_foreground(session.window) {
        win::request_foreground(session.window);
    }
    let started = Instant::now();
    let mut stable_since = None;
    loop {
        if win::is_foreground(session.window) {
            let since = stable_since.get_or_insert_with(Instant::now);
            if !startup || since.elapsed() >= FOREGROUND_STABLE {
                return Ok(());
            }
        } else {
            stable_since = None;
            if !startup && win::foreground_pid().is_some_and(|pid| pid != session.child.id()) {
                break;
            }
        }
        if started.elapsed() >= limit || win::wait_for_exit(&session.child, STEP) {
            break;
        }
    }
    Err("NOT VERIFIED: could not establish foreground focus before sending input".into())
}

fn drive_page(
    session: &mut Session,
    sample: &mut Sample,
    step: String,
    page: Page,
) -> Res<Result<(i64, f64), String>> {
    let outcome = match await_foreground(session, false) {
        Ok(()) => {
            let since = qpc_now();
            session.drive(Action::Show(page))?.map(|ms| (since, ms))
        }
        Err(reason) => Err(reason),
    };
    if outcome.is_err() {
        sample.failed_step = Some(step);
        sample.foreground_pid_on_failure = win::foreground_pid();
    }
    Ok(outcome)
}

fn navigate(session: &mut Session, watch: &Watch, sample: &mut Sample) -> Res<Result<(), String>> {
    let (mut handled, mut first, mut settled) = (Vec::new(), Vec::new(), Vec::new());
    for round in 1..=NAV_ROUNDS {
        for page in PAGES {
            let step = format!("navigation round {round}, {}", page.label());
            let (since, latency) = match drive_page(session, sample, step, page)? {
                Ok(times) => times,
                Err(reason) => return Ok(Err(reason)),
            };
            handled.push(latency);
            match settle(session, watch, since) {
                (Some(f), Some(s)) => {
                    first.push(f);
                    settled.push(s);
                }
                _ => sample.nav_unseen += 1,
            }
        }
    }
    sample.nav_handled_ms = summarize(&handled);
    sample.nav_first_paint_ms = summarize(&first);
    sample.nav_settled_ms = summarize(&settled);
    Ok(Ok(()))
}

fn scroll(session: &mut Session, watch: &Watch, sample: &mut Sample) -> Res<Result<(), String>> {
    if let Err(reason) = drive_page(session, sample, "open Data Lab for scrolling".into(), Page::Data)? {
        return Ok(Err(reason));
    }
    let _ = settle(session, watch, qpc_now());
    let since = qpc_now();
    let mut inputs = Vec::with_capacity(SCROLL_NOTCHES);
    for notch in 1..=SCROLL_NOTCHES {
        if !win::is_foreground(session.window) || !win::wheel_over(session.window, 1) {
            sample.failed_step = Some(format!("scroll notch {notch}"));
            sample.foreground_pid_on_failure = win::foreground_pid();
            return Ok(Err("NOT VERIFIED: wheel input refused or focus lost".into()));
        }
        inputs.push(qpc_now());
        win::wait_for_exit(&session.child, SCROLL_GAP);
    }
    let input_gaps: Vec<f64> = inputs.windows(2).map(|w| qpc_ms(w[1] - w[0])).collect();
    sample.scroll_input_gap_ms = summarize(&input_gaps);
    let _ = settle(session, watch, qpc_now());
    let frames = watch.frames_since(since, MIN_SHARE);
    let (Some(head), Some(tail)) = (frames.first(), frames.last()) else {
        return Ok(Err("FAILED: no visible redraw while scrolling".into()));
    };
    sample.scroll_first_paint_ms = Some(qpc_ms(head.qpc - since));
    let gaps: Vec<f64> = frames.windows(2).map(|w| qpc_ms(w[1].qpc - w[0].qpc)).collect();
    let span_s = qpc_ms(tail.qpc - head.qpc) / 1000.0;
    if span_s > 0.0 {
        sample.scroll_fps = Some(gaps.len() as f64 / span_s);
    }
    let period = 1000.0 / watch.refresh_hz.max(1.0);
    if !gaps.is_empty() {
        let stutters = gaps.iter().filter(|g| **g > 2.0 * period).count();
        sample.scroll_stutter_pct = Some(stutters as f64 * 100.0 / gaps.len() as f64);
    }
    sample.scroll_frame_ms = summarize(&gaps);
    Ok(Ok(()))
}

fn idle(session: &Session, watch: &Watch, sample: &mut Sample) {
    let cpu = |s: &Session| win::process_metrics(&s.child).map(|m| m.cpu_user_ms + m.cpu_kernel_ms);
    win::wait_for_exit(&session.child, IDLE_REST);
    let (before, since) = (cpu(session), qpc_now());
    win::wait_for_exit(&session.child, IDLE);
    let elapsed_ms = qpc_ms(qpc_now() - since);
    if let (Some(a), Some(b)) = (before, cpu(session)) {
        sample.idle_cpu_pct = Some(b.saturating_sub(a) as f64 * 100.0 / elapsed_ms.max(1.0));
    }
    let redraws = watch.frames_since(since, MIN_SHARE).len();
    sample.idle_redraws_per_s = Some(redraws as f64 * 1000.0 / elapsed_ms.max(1.0));
}

fn accessibility(session: &mut Session, watch: &Watch, sample: &mut Sample) -> Res<Result<(), String>> {
    for page in PAGES {
        let step = format!("accessibility, {}", page.label());
        let (since, _) = match drive_page(session, sample, step, page)? {
            Ok(times) => times,
            Err(reason) => return Ok(Err(reason)),
        };
        let _ = settle(session, watch, since);
        sample.uia_pages.push(tree_stats(session.window.raw()));
    }
    Ok(Ok(()))
}

fn start_capture(session: &mut Session) -> Result<Watch, String> {
    for _ in 0..2 {
        let pid = session.child.id();
        if let Some(active) = win::foreground_workbench(pid).or_else(|| win::visible_window(pid)) {
            session.window = active;
        }
        await_foreground(session, true)?;
        let watch = Watch::start(session.window.raw())
            .map_err(|error| format!("NOT MEASURED: desktop duplication unavailable ({error})"))?;
        if win::foreground_workbench(pid).is_some_and(|active| active != session.window) {
            watch.stop().map_err(|error| format!("NOT VERIFIED: desktop duplication stopped ({error})"))?;
            continue;
        }
        return Ok(watch);
    }
    Err("NOT VERIFIED: foreground Workbench HWND changed during capture setup".into())
}

/// One timed part of S20: `Ok(Err(reason))` ends the run with that verdict.
type Step = fn(&mut Session, &Watch, &mut Sample) -> Res<Result<(), String>>;

fn run_one(exe: &Path, data_dir: &Path, markers: &Path, sample: &mut Sample) -> Res<()> {
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok(());
        }
    };
    let watch = match start_capture(&mut session) {
        Ok(watch) => watch,
        Err(reason) => {
            sample.verdict = reason;
            sample.failed_step = Some("capture setup".into());
            sample.foreground_pid_on_failure = win::foreground_pid();
            sample.exit = session.close()?;
            return Ok(());
        }
    };
    sample.refresh_hz = Some(watch.refresh_hz);
    sample.capture_hwnd = Some(session.window.raw());
    if let Err(reason) = await_foreground(&session, true) {
        sample.verdict = reason;
        sample.failed_step = Some("before navigation".into());
        sample.foreground_pid_on_failure = win::foreground_pid();
        let _ = watch.stop();
        sample.exit = session.close()?;
        return Ok(());
    }
    let _ = settle(&session, &watch, qpc_now());
    let steps: [Step; 2] = [navigate, scroll];
    let mut verdict = Ok(());
    for step in steps {
        verdict = step(&mut session, &watch, sample)?;
        if verdict.is_err() {
            break;
        }
    }
    if verdict.is_ok() {
        idle(&session, &watch, sample);
        verdict = accessibility(&mut session, &watch, sample)?;
    }
    sample.verdict = match (verdict, watch.stop()) {
        (Err(reason), _) => reason,
        (Ok(()), Err(e)) => format!("NOT VERIFIED: desktop duplication stopped ({e})"),
        (Ok(()), Ok(())) => "VERIFIED".to_string(),
    };
    if let Some(active) = win::foreground_workbench(session.child.id()) {
        session.window = active;
    }
    sample.exit = session.close()?;
    Ok(())
}

/// `run --scenario s20`.
pub fn ux(opts: &Opts) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts.exe.clone().unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    if opts.profile != Profile::Bench {
        println!("note: S20 is specified for the bench profile; pass --profile bench");
    }
    let data_dir = profile_dir(&opts.root, candidate);
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-s20-markers.jsonl"));
    let mut samples = Vec::with_capacity(opts.runs);
    for run in 1..=opts.runs {
        reseed(opts, candidate)?;
        let mut sample = Sample { run, ..Sample::default() };
        run_one(&exe, &data_dir, &markers, &mut sample)?;
        println!(
            "run {run:>2}: nav paint p50 {} ms, scroll {} fps, stutter {}%, {}",
            sample.nav_first_paint_ms.as_ref().map_or("-".into(), |s| format!("{:.1}", s.p50)),
            sample.scroll_fps.map_or("-".into(), |v| format!("{v:.1}")),
            sample.scroll_stutter_pct.map_or("-".into(), |v| format!("{v:.1}")),
            sample.verdict
        );
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;
    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S20",
        candidate: candidate.to_string(),
        profile: opts.profile.name(),
        started_unix_s,
        method: concat!(
            "Fresh bench profile per run; capture starts after foreground activation; page chords and wheel notches with SendInput; ",
            "screen times from DXGI ",
            "Desktop Duplication (QPC present time of each composed frame that redrew at least 0.5 % of the ",
            "window); wheel input gaps use QPC after SendInput; accessibility from UI Automation FindAll ",
            "on each page"
        ),
        not_measured: "Pixel correctness of each frame; GPU time; screen-reader speech output",
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-s20.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let verified = report.samples.iter().filter(|s| s.verdict == "VERIFIED").count();
    println!("verified {verified}/{} runs; raw results: {}", report.samples.len(), out.display());
    Ok(())
}

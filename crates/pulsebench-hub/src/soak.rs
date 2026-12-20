//! Stage 8, S21: stability under a long mixed session.
//!
//! 600 keyboard actions cycling through every page, task edits, table sorts
//! and filters, the controls tour and theme toggles. Every action must be
//! answered by the app's own `action` marker with the right number and name,
//! so a dropped, doubled or misrouted command fails the run. Memory and
//! handles are sampled every 50 actions: steady growth after warm-up is a
//! leak, reported as MiB per 100 actions.

use crate::persist::Session;
use crate::stats::{summarize, Summary};
use crate::win::{self, HandleCounts};
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::Page;
use pulsebench_core::shortcut::Action;
use serde::Serialize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const ACTIONS: usize = 600;
const SAMPLE_EVERY: usize = 50;
/// Samples before this action are warm-up and do not count towards drift.
const WARM_UP: usize = 100;

/// One lap of the soak; toggles come in pairs so the data ends where it began.
pub(crate) fn lap() -> Vec<Action> {
    vec![
        Action::Show(Page::Notes),
        Action::Show(Page::Tasks),
        Action::NextTask,
        Action::ToggleTask,
        Action::ToggleTask,
        Action::PrevTask,
        Action::Show(Page::Data),
        Action::SortNext,
        Action::RowFilterNext,
        Action::SortReverse,
        Action::Show(Page::Controls),
        Action::TourStep,
        Action::Show(Page::Settings),
        Action::ToggleTheme,
        Action::ToggleTheme,
    ]
}

#[derive(Serialize, Default)]
struct Sample {
    run: usize,
    verdict: String,
    actions_ok: usize,
    action_latency_ms: Option<Summary>,
    /// Latencies over 100 ms: a hitch a person notices.
    hitches_over_100ms: usize,
    private_mib_by_50: Vec<f64>,
    handles_by_50: Vec<HandleCounts>,
    private_drift_mib_per_100: Option<f64>,
    handle_drift_per_100: Option<f64>,
    /// CPU time over wall time while the actions ran, in percent of one core.
    active_cpu_pct: Option<f64>,
    /// Highest private memory and working set sampled while active, MiB.
    active_private_mib_peak: Option<f64>,
    active_working_set_mib_peak: Option<f64>,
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
    samples: Vec<Sample>,
}

/// Least-squares slope of `ys` against equally spaced steps, per step.
fn slope(ys: &[f64]) -> Option<f64> {
    if ys.len() < 2 {
        return None;
    }
    let n = ys.len() as f64;
    let mean_x = (n - 1.0) / 2.0;
    let mean_y = ys.iter().sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, y) in ys.iter().enumerate() {
        let dx = i as f64 - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    (den > 0.0).then(|| num / den)
}

fn soak_run(session: &mut Session, sample: &mut Sample) -> Res<()> {
    let script: Vec<Action> = lap().into_iter().cycle().take(ACTIONS).collect();
    let mut latencies = Vec::with_capacity(ACTIONS);
    let cpu = |s: &Session| win::process_metrics(&s.child).map(|m| m.cpu_user_ms + m.cpu_kernel_ms);
    let (cpu_before, started) = (cpu(session), std::time::Instant::now());
    let mut working_set_peak: Option<f64> = None;
    for (i, action) in script.into_iter().enumerate() {
        match session.drive(action)? {
            Ok(ms) => latencies.push(ms),
            Err(reason) => {
                sample.verdict = format!("{reason} (action {})", i + 1);
                break;
            }
        }
        if (i + 1) % SAMPLE_EVERY == 0 {
            if let Some(m) = win::process_metrics(&session.child) {
                sample.private_mib_by_50.push(m.private_bytes as f64 / (1024.0 * 1024.0));
                let ws = m.working_set_bytes as f64 / (1024.0 * 1024.0);
                working_set_peak = Some(working_set_peak.map_or(ws, |p| p.max(ws)));
            }
            if let Some(h) = win::handle_counts(&session.child) {
                sample.handles_by_50.push(h);
            }
        }
    }
    sample.actions_ok = latencies.len();
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    if let (Some(a), Some(b)) = (cpu_before, cpu(session)) {
        sample.active_cpu_pct = Some(b.saturating_sub(a) as f64 * 100.0 / wall_ms.max(1.0));
    }
    sample.active_private_mib_peak = sample.private_mib_by_50.iter().copied().reduce(f64::max);
    sample.active_working_set_mib_peak = working_set_peak;
    sample.hitches_over_100ms = latencies.iter().filter(|ms| **ms > 100.0).count();
    sample.action_latency_ms = summarize(&latencies);
    let skip = WARM_UP / SAMPLE_EVERY;
    let per_100 = 100.0 / SAMPLE_EVERY as f64;
    sample.private_drift_mib_per_100 = slope(sample.private_mib_by_50.get(skip..).unwrap_or(&[])).map(|s| s * per_100);
    let handles: Vec<f64> = sample.handles_by_50.iter().map(|h| f64::from(h.handles + h.gdi + h.user)).collect();
    sample.handle_drift_per_100 = slope(handles.get(skip..).unwrap_or(&[])).map(|s| s * per_100);
    if sample.verdict.is_empty() {
        sample.verdict = "VERIFIED".to_string();
    }
    Ok(())
}

fn run_one(exe: &Path, data_dir: &Path, markers: &Path, sample: &mut Sample) -> Res<()> {
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok(());
        }
    };
    soak_run(&mut session, sample)?;
    sample.exit = session.close()?;
    Ok(())
}

/// `run --scenario s21`.
pub fn soak(opts: &Opts) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts.exe.clone().unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    let data_dir = profile_dir(&opts.root, candidate);
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-s21-markers.jsonl"));
    let mut samples = Vec::with_capacity(opts.runs);
    for run in 1..=opts.runs {
        reseed(opts, candidate)?;
        let mut sample = Sample { run, ..Sample::default() };
        run_one(&exe, &data_dir, &markers, &mut sample)?;
        println!(
            "run {run:>2}: {}/{ACTIONS} actions, drift {} MiB/100, {}",
            sample.actions_ok,
            sample.private_drift_mib_per_100.map_or("-".into(), |v| format!("{v:.2}")),
            sample.verdict
        );
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;
    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S21",
        candidate: candidate.to_string(),
        profile: opts.profile.name(),
        started_unix_s,
        method: concat!(
            "Fresh profile per run; 600 Ctrl chords with SendInput, each confirmed by the app's numbered action ",
            "marker; private bytes and handle counts every 50 actions; drift is the least-squares slope after ",
            "the first 100 actions"
        ),
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-s21.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let verified = report.samples.iter().filter(|s| s.verdict == "VERIFIED").count();
    println!("verified {verified}/{} runs; raw results: {}", report.samples.len(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::slope;

    #[test]
    fn slope_of_a_line_and_a_flat_series() {
        assert_eq!(slope(&[1.0, 3.0, 5.0, 7.0]), Some(2.0));
        assert_eq!(slope(&[4.0, 4.0, 4.0]), Some(0.0));
        assert_eq!(slope(&[1.0]), None);
    }
}

//! S19 item 4 as a hub probe: the controls tour opens the gallery's modal
//! dialog, the hub presses a real Escape, and the app's `escape` marker must
//! report the dialog closed. Run with `run --scenario esc`.

use crate::persist::{Session, ACTION_TIMEOUT};
use crate::run::{Marker, POLL};
use crate::win;
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::identity::app_id;
use pulsebench_core::markers::{EV_ESCAPE, EV_TOUR};
use pulsebench_core::shortcut::Action;
use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The tour step that opens the dialog, as `Gallery` names it.
const MODAL_OPEN: &str = "modal-open";
/// Tour steps tried before giving up on reaching the dialog.
const MAX_STEPS: usize = 25;
/// How long Escape stays held: longer than two 60 Hz frames, as a person
/// holds a key across frames.
const KEY_HOLD: Duration = Duration::from_millis(50);

#[derive(Serialize, Default)]
struct Sample {
    run: usize,
    /// Gallery summary after the tour opened the dialog.
    opened: Option<String>,
    /// Gallery summary from the app's `escape` marker.
    after_escape: Option<String>,
    escape_ms: Option<f64>,
    exit: String,
    verdict: String,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    scenario: &'static str,
    candidate: String,
    app_id: String,
    started_unix_s: u64,
    method: &'static str,
    samples: Vec<Sample>,
}

/// Waits for the first new marker of kind `ev`.
fn wait_for(session: &mut Session, ev: &str) -> Res<Option<Marker>> {
    let start = Instant::now();
    loop {
        let fresh = session.fresh();
        session.other.extend(fresh);
        if let Some(at) = session.other.iter().position(|m| m.ev == ev) {
            let found = session.other.remove(at);
            session.other.drain(..at);
            return Ok(Some(found));
        }
        if start.elapsed() > ACTION_TIMEOUT || session.child.try_wait()?.is_some() {
            return Ok(None);
        }
        win::wait_for_exit(&session.child, POLL);
    }
}

/// Drives the tour until the dialog is open; returns the gallery summary.
fn open_dialog(session: &mut Session) -> Res<Result<String, String>> {
    for _ in 0..MAX_STEPS {
        if let Err(reason) = session.drive(Action::TourStep)? {
            return Ok(Err(reason));
        }
        let Some(tour) = wait_for(session, EV_TOUR)? else {
            return Ok(Err("FAILED: no tour marker".to_string()));
        };
        let opened = tour.detail.strip_prefix(MODAL_OPEN).and_then(|s| s.strip_prefix('|'));
        if let Some(summary) = opened {
            return Ok(Ok(summary.to_string()));
        }
    }
    Ok(Err("FAILED: the tour never opened the dialog".to_string()))
}

/// Presses Escape and reads the app's answer.
fn press_escape(session: &mut Session, sample: &mut Sample) -> Res<()> {
    if !win::is_foreground(session.window) {
        sample.verdict = "NOT VERIFIED: the window lost the foreground".to_string();
        return Ok(());
    }
    let sent = Instant::now();
    let Some(held) = win::send_escape(session.window) else {
        sample.verdict = "NOT VERIFIED: the system rejected the keystroke".to_string();
        return Ok(());
    };
    // The hub has no UI thread: waiting on the child's handle is its timer.
    win::wait_for_exit(&session.child, KEY_HOLD);
    drop(held);
    match wait_for(session, EV_ESCAPE)? {
        None => sample.verdict = "GAP: no escape marker (Escape not handled)".to_string(),
        Some(marker) => {
            sample.escape_ms = Some(sent.elapsed().as_secs_f64() * 1000.0);
            sample.verdict = if marker.n == 0 {
                "VERIFIED".to_string()
            } else {
                "GAP: Escape seen, the dialog stayed open".to_string()
            };
            sample.after_escape = Some(marker.detail);
        }
    }
    Ok(())
}

fn run_one(exe: &Path, data_dir: &Path, markers: &Path, run: usize) -> Res<Sample> {
    let mut sample = Sample { run, ..Sample::default() };
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok(sample);
        }
    };
    match open_dialog(&mut session)? {
        Err(reason) => sample.verdict = reason,
        Ok(opened) => {
            sample.opened = Some(opened);
            press_escape(&mut session, &mut sample)?;
        }
    }
    sample.exit = session.close()?;
    Ok(sample)
}

/// `run --scenario esc`.
pub fn escape(opts: &Opts) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts
        .exe
        .clone()
        .unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    let data_dir = profile_dir(&opts.root, candidate);
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-esc-markers.jsonl"));
    let mut samples = Vec::with_capacity(opts.runs);
    for run in 1..=opts.runs {
        reseed(opts, candidate)?;
        let sample = run_one(&exe, &data_dir, &markers, run)?;
        println!("run {run:>2}: {}", sample.verdict);
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;
    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S19-escape",
        candidate: candidate.to_string(),
        app_id: app_id(candidate),
        started_unix_s,
        method: concat!(
            "Fresh profile; Ctrl+G tour steps until the dialog opens, then one Escape with ",
            "SendInput; the app's escape marker must report the dialog closed"
        ),
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-esc.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let verified = report.samples.iter().filter(|s| s.verdict == "VERIFIED").count();
    println!("verified {verified}/{} runs; raw results: {}", report.samples.len(), out.display());
    Ok(())
}

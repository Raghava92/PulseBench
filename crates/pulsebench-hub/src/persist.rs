//! Stage 2 gate: S06 autosave/restart and S07 task digests.
//!
//! Both scenarios drive the contender only through the shared keyboard
//! contract (`pulsebench_core::shortcut`) and plain typed text, then read the
//! contender's own database after it has gone away. The expected S07 state is
//! computed by applying the same action script to a fresh in-memory
//! Workbench over the same fixture, so the comparison is exact.
//!
//! Each run starts from a freshly seeded profile, so runs are independent.

use crate::run::{ms_since, new_markers, shut_down, Marker, FOREGROUND_GRACE, POLL, RUN_TIMEOUT};
use crate::stats::{summarize, Summary};
use crate::win::{self, Window};
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::Page;
use pulsebench_core::fixture::{generate, DEFAULT_SEED};
use pulsebench_core::identity::{app_id, DATA_DIR_ENV, DB_FILE};
use pulsebench_core::markers::{Markers, EV_ACTION, EV_FIRST_FRAME, EV_INTERACTIVE, EV_MATERIAL, EV_SAVED, EV_TRAY, MARKERS_ENV};
use pulsebench_core::shortcut::Action;
use pulsebench_core::{Store, Workbench};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long one keyboard action may take before the run fails.
pub(crate) const ACTION_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a chord stays held if the app has not answered yet: longer than
/// two 60 Hz frames, shorter than a typical human key press.
const CHORD_HOLD: Duration = Duration::from_millis(50);
/// S06: pause between the new-note confirmation and typing.
pub(crate) const FOCUS_SETTLE: Duration = Duration::from_millis(300);
/// S06: quiet time after the last save before the hub decides saving is over.
const SAVE_SETTLE: Duration = Duration::from_millis(1_500);
/// S06: the text typed into the new note. ASCII only, no newline, so every
/// toolkit's editor receives it the same way.
pub const S06_TEXT: &str = "S06 autosave probe: the quick brown fox jumps over 13 lazy dogs.";

/// The S07 action script. It completes everything, re-opens the first 100
/// tasks one by one, edits priority and due date on ten of them, then
/// switches to the Open filter and moves five due dates earlier. Every step
/// changes the final digest, so a dropped or doubled key is caught.
pub fn s07_script() -> Vec<Action> {
    let mut script = vec![Action::Show(Page::Tasks), Action::CompleteVisible];
    for _ in 0..100 {
        script.push(Action::ToggleTask);
        script.push(Action::NextTask);
    }
    for _ in 0..10 {
        script.extend([
            Action::PrevTask,
            Action::CyclePriority,
            Action::DueLater,
            Action::DueLater,
        ]);
    }
    script.push(Action::CycleFilter);
    for _ in 0..5 {
        script.extend([Action::DueEarlier, Action::NextTask]);
    }
    script
}

/// The task digest the S07 script must leave behind.
pub fn s07_expected(opts: &Opts) -> Res<String> {
    let fixture = generate(opts.profile, DEFAULT_SEED)?;
    let mut store = Store::open_in_memory()?;
    store.seed(&fixture)?;
    let mut wb = Workbench::with_store(store, Markers::disabled())?;
    for action in s07_script() {
        wb.apply(action);
    }
    Ok(wb.task_digest()?)
}

/// A launched contender that has reached `interactive` and holds the
/// foreground.
pub(crate) struct Session {
    pub(crate) child: Child,
    pub(crate) window: Window,
    markers: PathBuf,
    seen: usize,
    actions: i64,
    pub(crate) interactive_ms: f64,
    /// Markers other than `action` seen while driving, oldest first.
    pub(crate) other: Vec<Marker>,
}

impl Session {
    pub(crate) fn launch(exe: &Path, data_dir: &Path, markers: &Path) -> Res<Result<Self, String>> {
        match std::fs::remove_file(markers) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let start = Instant::now();
        let mut child = Command::new(exe)
            .env(MARKERS_ENV, markers)
            .env(DATA_DIR_ENV, data_dir)
            .stdin(Stdio::null())
            .spawn()?;
        let mut window = None;
        let mut seen = 0usize;
        let mut first_frame_at = None;
        let mut interactive: Option<(Instant, f64)> = None;
        let mut keyboard = win::KeyboardReady::default();
        // Markers other than readiness, kept for the scenario (S13 material).
        let mut other = Vec::new();
        loop {
            if window.is_none() {
                window = win::visible_window(child.id());
            }
            for marker in new_markers(markers, &mut seen) {
                if marker.ev == EV_FIRST_FRAME && first_frame_at.is_none() {
                    first_frame_at = Some(Instant::now());
                } else if marker.ev == EV_INTERACTIVE && interactive.is_none() {
                    interactive = Some((Instant::now(), ms_since(start)));
                } else if marker.ev == EV_MATERIAL || marker.ev == EV_TRAY {
                    other.push(marker);
                }
            }
            if let (Some(target), Some(ready)) = (window, interactive.map(|(at, _)| at).or(first_frame_at)) {
                let keyboard_ready = keyboard.check(target);
                if win::is_foreground(target) {
                    if let Some((_, ms)) = interactive.filter(|_| keyboard_ready) {
                        return Ok(Ok(Self {
                            child,
                            window: target,
                            markers: markers.to_path_buf(),
                            seen,
                            actions: 0,
                            interactive_ms: ms,
                            other: std::mem::take(&mut other),
                        }));
                    }
                    if interactive.is_some() && ready.elapsed() > FOREGROUND_GRACE {
                        let exit = shut_down(&mut child, window)?;
                        return Ok(Err(format!("NOT VERIFIED: the embedded WebView did not acquire native keyboard focus ({exit})")));
                    }
                } else if ready.elapsed() <= FOREGROUND_GRACE {
                    win::request_foreground(target);
                } else {
                    let exit = shut_down(&mut child, window)?;
                    return Ok(Err(format!(
                        "NOT VERIFIED: the window was not in the foreground ({exit})"
                    )));
                }
            }
            if let Some(status) = child.try_wait()? {
                return Ok(Err(format!("FAILED: process exited early ({status})")));
            }
            if start.elapsed() > RUN_TIMEOUT {
                let exit = shut_down(&mut child, window)?;
                return Ok(Err(format!("FAILED: not interactive in time ({exit})")));
            }
            win::wait_for_exit(&child, POLL);
        }
    }

    pub(crate) fn fresh(&mut self) -> Vec<Marker> {
        new_markers(&self.markers, &mut self.seen)
    }

    /// Presses the action's chord and waits for its `action` marker.
    /// Returns the latency in ms, or the reason the run cannot continue.
    pub(crate) fn drive(&mut self, action: Action) -> Res<Result<f64, String>> {
        if !win::is_foreground(self.window) {
            return Ok(Err("NOT VERIFIED: the window lost the foreground".to_string()));
        }
        let (key, ctrl, shift) = action.chord();
        let sent = Instant::now();
        // Held until the app answers or CHORD_HOLD passes, whichever is
        // first; the release happens on drop, so latency is unaffected.
        let Some(chord) = win::send_chord(self.window, key, ctrl, shift) else {
            return Ok(Err(
                "NOT VERIFIED: the system rejected the synthetic keystrokes".to_string(),
            ));
        };
        let mut held = Some(chord);
        let want = self.actions + 1;
        while sent.elapsed() < ACTION_TIMEOUT {
            if sent.elapsed() >= CHORD_HOLD {
                held = None;
            }
            let mut outcome = None;
            for marker in self.fresh() {
                if outcome.is_some() || marker.ev != EV_ACTION {
                    // Kept for the scenario: table, tour and preview markers.
                    self.other.push(marker);
                    continue;
                }
                outcome = Some(if marker.n != want || marker.detail != action.name() {
                    Err(format!(
                        "FAILED: expected action #{want} {}, the app reported #{} {}",
                        action.name(),
                        marker.n,
                        marker.detail
                    ))
                } else {
                    self.actions = want;
                    Ok(ms_since(sent))
                });
            }
            if let Some(outcome) = outcome {
                return Ok(outcome);
            }
            if let Some(status) = self.child.try_wait()? {
                return Ok(Err(format!("FAILED: process exited ({status})")));
            }
            win::wait_for_exit(&self.child, POLL);
        }
        drop(held);
        Ok(Err(format!(
            "FAILED: no response to {} within {} ms",
            action.name(),
            ACTION_TIMEOUT.as_millis()
        )))
    }

    pub(crate) fn close(mut self) -> Res<String> {
        shut_down(&mut self.child, Some(self.window))
    }

    /// Ends the process without any chance to save: the crash case.
    fn kill(mut self) -> Res<String> {
        self.child.kill()?;
        let status = self.child.wait()?;
        Ok(format!("killed: {status}"))
    }
}

#[derive(Serialize)]
struct Sample {
    run: usize,
    verdict: String,
    interactive_ms: Option<f64>,
    actions_sent: usize,
    action_latency_ms: Option<Summary>,
    /// S06: saves observed while typing; fewer than the characters typed
    /// means the writes were coalesced.
    saves: Option<usize>,
    note_id: Option<String>,
    exit: String,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    scenario: &'static str,
    candidate: String,
    app_id: String,
    profile: &'static str,
    started_unix_s: u64,
    method: &'static str,
    expected: String,
    samples: Vec<Sample>,
    action_latency_ms: Option<Summary>,
}

fn blank(run: usize) -> Sample {
    Sample {
        run,
        verdict: String::new(),
        interactive_ms: None,
        actions_sent: 0,
        action_latency_ms: None,
        saves: None,
        note_id: None,
        exit: String::new(),
    }
}

fn open_profile(data_dir: &Path) -> Res<Store> {
    Ok(Store::open(&data_dir.join(DB_FILE))?)
}

fn s07_run(
    run: usize,
    exe: &Path,
    data_dir: &Path,
    markers: &Path,
    expected: &str,
) -> Res<(Sample, Vec<f64>)> {
    let mut sample = blank(run);
    let mut latencies = Vec::new();
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok((sample, latencies));
        }
    };
    sample.interactive_ms = Some(session.interactive_ms);
    for action in s07_script() {
        match session.drive(action)? {
            Ok(ms) => {
                latencies.push(ms);
                sample.actions_sent += 1;
            }
            Err(reason) => {
                sample.verdict = reason;
                break;
            }
        }
    }
    sample.exit = session.close()?;
    sample.action_latency_ms = summarize(&latencies);
    if !sample.verdict.is_empty() {
        return Ok((sample, latencies));
    }
    let store = open_profile(data_dir)?;
    let actual = store.digests()?.tasks;
    sample.verdict = if !store.integrity_ok()? {
        "FAILED: database integrity check".to_string()
    } else if actual == expected {
        "VERIFIED".to_string()
    } else {
        format!("FAILED: task digest {actual} differs from expected")
    };
    Ok((sample, latencies))
}

/// Why the stored note fails the S06 check, or `None` when it passes.
fn s06_problem(store: &Store, id: &str, bytes: i64) -> Res<Option<String>> {
    if !store.integrity_ok()? {
        return Ok(Some("database integrity check".to_string()));
    }
    let Some(note) = store.note(id)? else {
        return Ok(Some(format!("note {id} is missing")));
    };
    if note.body.matches(S06_TEXT).count() != 1 {
        return Ok(Some(
            "the typed text is not in the saved body exactly once".to_string(),
        ));
    }
    if note.body.len() as i64 != bytes {
        return Ok(Some(format!(
            "saved body is {} bytes, the last save reported {bytes}",
            note.body.len()
        )));
    }
    Ok(None)
}

/// The number of saves seen, and the last one's (note id, body bytes).
type SaveTally = (usize, Option<(String, i64)>);

/// Collects `saved` markers until saving has been quiet for `SAVE_SETTLE`.
/// The inner `Err` is a gate failure; the outer one is a hub error.
fn collect_saves(session: &mut Session) -> Res<Result<SaveTally, String>> {
    let typed = Instant::now();
    let mut saves = 0usize;
    let mut last = None;
    let mut last_save_at: Option<Instant> = None;
    loop {
        for marker in session.fresh() {
            if marker.ev == EV_SAVED {
                saves += 1;
                last = Some((marker.detail, marker.n));
                last_save_at = Some(Instant::now());
            }
        }
        let settled = last_save_at.is_some_and(|at| at.elapsed() >= SAVE_SETTLE);
        if settled || typed.elapsed() > RUN_TIMEOUT {
            return Ok(Ok((saves, last)));
        }
        if let Some(status) = session.child.try_wait()? {
            return Ok(Err(format!("FAILED: process exited ({status})")));
        }
        win::wait_for_exit(&session.child, POLL);
    }
}

fn s06_run(run: usize, exe: &Path, data_dir: &Path, markers: &Path) -> Res<(Sample, Vec<f64>)> {
    let mut sample = blank(run);
    let mut latencies = Vec::new();
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok((sample, latencies));
        }
    };
    sample.interactive_ms = Some(session.interactive_ms);
    match session.drive(Action::NewNote)? {
        Ok(ms) => {
            latencies.push(ms);
            sample.actions_sent = 1;
        }
        Err(reason) => {
            sample.verdict = reason;
            sample.exit = session.close()?;
            return Ok((sample, latencies));
        }
    }
    // Toolkits move focus to the new editor on their next layout pass or
    // task turn, after the action marker; typing waits for that, equally
    // for every contender.
    win::wait_for_exit(&session.child, FOCUS_SETTLE);
    if !win::type_text(session.window, S06_TEXT) {
        sample.verdict =
            "NOT VERIFIED: typing was refused or the window lost the foreground".to_string();
        sample.exit = session.close()?;
        return Ok((sample, latencies));
    }
    let (saves, last) = match collect_saves(&mut session)? {
        Ok(found) => found,
        Err(reason) => {
            sample.verdict = reason;
            return Ok((sample, latencies));
        }
    };
    sample.saves = Some(saves);
    let Some((id, bytes)) = last else {
        sample.verdict = "FAILED: no autosave after typing".to_string();
        sample.exit = session.close()?;
        return Ok((sample, latencies));
    };
    sample.note_id = Some(id.clone());
    // The crash: no close message, no chance to flush.
    let killed = session.kill()?;
    if let Some(problem) = s06_problem(&open_profile(data_dir)?, &id, bytes)? {
        sample.verdict = format!("FAILED after kill: {problem}");
        sample.exit = killed;
        return Ok((sample, latencies));
    }
    // Restart: the app must open the same data and leave it intact.
    let restarted = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session.close()?,
        Err(reason) => {
            sample.verdict = format!("{reason} (on restart)");
            sample.exit = killed;
            return Ok((sample, latencies));
        }
    };
    sample.exit = format!("{killed}; restart {restarted}");
    sample.verdict = match s06_problem(&open_profile(data_dir)?, &id, bytes)? {
        Some(problem) => format!("FAILED after restart: {problem}"),
        None if saves >= S06_TEXT.len() => {
            "FAILED: every keystroke was written; autosave is not coalesced".to_string()
        }
        None => "VERIFIED".to_string(),
    };
    Ok((sample, latencies))
}

/// `run --scenario s06|s07`.
pub fn persist(opts: &Opts, scenario: &'static str) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts
        .exe
        .clone()
        .unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    let data_dir = profile_dir(&opts.root, candidate);
    let expected = if scenario == "S07" {
        s07_expected(opts)?
    } else {
        format!("note body holds {S06_TEXT:?} once and matches the last save")
    };
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let tag = scenario.to_ascii_lowercase();
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-{tag}-markers.jsonl"));

    let mut samples = Vec::with_capacity(opts.runs);
    let mut all = Vec::new();
    for run in 1..=opts.runs {
        reseed(opts, candidate)?;
        let (sample, latencies) = if scenario == "S07" {
            s07_run(run, &exe, &data_dir, &markers, &expected)?
        } else {
            s06_run(run, &exe, &data_dir, &markers)?
        };
        println!(
            "run {run:>2}: {} actions, saves {}, {}",
            sample.actions_sent,
            sample.saves.map_or("-".into(), |s| s.to_string()),
            sample.verdict
        );
        all.extend(latencies);
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    // Leave the profile as the fixture made it for the next scenario.
    reseed(opts, candidate)?;

    let report = Report {
        schema: "pulsebench.run.v1",
        scenario,
        candidate: candidate.to_string(),
        app_id: app_id(candidate),
        profile: opts.profile.name(),
        started_unix_s,
        method: concat!(
            "Fresh profile per run; Ctrl chords and layout-aware text sent with SendInput, ",
            "each confirmed by the app's action marker; ",
            "database read by the hub after the process ended"
        ),
        expected,
        action_latency_ms: summarize(&all),
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-{tag}.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let verified = report.samples.iter().filter(|s| s.verdict == "VERIFIED").count();
    println!(
        "verified {verified}/{} runs; raw results: {}",
        report.samples.len(),
        out.display()
    );
    if let Some(s) = &report.action_latency_ms {
        println!(
            "action latency ms: n={} min={:.1} p50={:.1} max={:.1}",
            s.n, s.min, s.p50, s.max
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_long_and_starts_on_tasks() {
        let script = s07_script();
        assert_eq!(script.len(), 2 + 200 + 40 + 1 + 10);
        assert_eq!(script[0], Action::Show(Page::Tasks));
    }

    #[test]
    fn expected_digest_is_stable_and_differs_from_the_fixture() {
        let opts = Opts {
            root: std::env::temp_dir(),
            candidate: None,
            profile: pulsebench_core::Profile::Normal,
            runs: 1,
            exe: None,
            scenario: "s07".to_string(),
        };
        let fixture = generate(opts.profile, DEFAULT_SEED).unwrap();
        let expected = s07_expected(&opts).unwrap();
        assert_ne!(expected, fixture.expected.tasks_sha256);
        assert_eq!(expected, s07_expected(&opts).unwrap());
    }
}

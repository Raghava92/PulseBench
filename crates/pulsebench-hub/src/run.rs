//! S01 startup: launch the packaged release build, time it on the hub's own
//! clock, and accept "interactive" only after a search typed through the OS
//! input queue returns the fixture's expected result.
//!
//! Timing method: one monotonic clock in this process. Marker lines are
//! timestamped when the hub sees them (1 ms poll), so the contender's clock is
//! never subtracted from the hub's.

use crate::stats::{summarize, Summary};
use crate::win::{self, ProcessMetrics};
use crate::{exe_path, profile_dir, tool_version, Opts, Res};
use pulsebench_core::digest::sha256_hex;
use pulsebench_core::fixture::{generate, DEFAULT_SEED};
use pulsebench_core::identity::{app_id, DATA_DIR_ENV};
use pulsebench_core::markers::{EV_FIRST_FRAME, EV_INTERACTIVE, EV_SEARCH, MARKERS_ENV};
use pulsebench_core::search::{normalize, note_matches};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PROBE_QUERY: &str = "latency";
pub(crate) const RUN_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const FOREGROUND_GRACE: Duration = Duration::from_secs(2);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const POLL: Duration = Duration::from_millis(1);

#[derive(Deserialize, Clone)]
pub(crate) struct Marker {
    pub(crate) ev: String,
    pub(crate) detail: String,
    pub(crate) n: i64,
}

#[derive(Serialize)]
struct Sample {
    run: usize,
    window_visible_ms: Option<f64>,
    first_frame_marker_ms: Option<f64>,
    interactive_marker_ms: Option<f64>,
    /// Launch until the typed search returned the expected rows.
    typed_search_validated_ms: Option<f64>,
    /// Keystrokes sent until that result was observed.
    typed_search_latency_ms: Option<f64>,
    probe: String,
    search_count: Option<i64>,
    metrics_at_validation: Option<ProcessMetrics>,
    exit: String,
}

#[derive(Serialize)]
struct Environment {
    os: &'static str,
    rustc: String,
    total_ram_bytes: Option<u64>,
    available_ram_bytes_at_start: Option<u64>,
    exe: String,
    exe_bytes: u64,
    exe_sha256: String,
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
    caveats: Vec<&'static str>,
    probe_query: &'static str,
    expected_search_count: i64,
    environment: Environment,
    samples: Vec<Sample>,
    window_visible_ms: Option<Summary>,
    typed_search_validated_ms: Option<Summary>,
    working_set_bytes: Option<Summary>,
    private_bytes: Option<Summary>,
}

pub(crate) fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

/// Complete marker lines beyond the first `seen`.
pub(crate) fn new_markers(path: &Path, seen: &mut usize) -> Vec<Marker> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    let fresh: Vec<Marker> = complete
        .lines()
        .skip(*seen)
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    *seen = complete.lines().count();
    fresh
}

pub(crate) fn shut_down(child: &mut Child, window: Option<win::Window>) -> Res<String> {
    if child.try_wait()?.is_some() {
        return Ok("exited before close".to_string());
    }
    if let Some(window) = window {
        win::request_close(window);
        let asked = Instant::now();
        while asked.elapsed() < CLOSE_TIMEOUT {
            if let Some(status) = child.try_wait()? {
                return Ok(format!("closed: {status}"));
            }
            win::wait_for_exit(child, POLL);
        }
    }
    child.kill()?;
    child.wait()?;
    Ok("killed after close timeout".to_string())
}

fn one_run(
    run: usize,
    exe: &Path,
    data_dir: &Path,
    markers: &Path,
    expected: i64,
) -> Res<Sample> {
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

    let mut sample = Sample {
        run,
        window_visible_ms: None,
        first_frame_marker_ms: None,
        interactive_marker_ms: None,
        typed_search_validated_ms: None,
        typed_search_latency_ms: None,
        probe: String::new(),
        search_count: None,
        metrics_at_validation: None,
        exit: String::new(),
    };
    let mut window = None;
    let mut seen = 0usize;
    let mut typed_at: Option<Instant> = None;
    let mut first_frame_at = None;
    let mut interactive_at: Option<Instant> = None;
    let mut keyboard = win::KeyboardReady::default();

    sample.probe = loop {
        if window.is_none() {
            window = win::visible_window(child.id());
            if window.is_some() {
                sample.window_visible_ms = Some(ms_since(start));
            }
        }
        for marker in new_markers(markers, &mut seen) {
            let now = ms_since(start);
            if marker.ev == EV_FIRST_FRAME && sample.first_frame_marker_ms.is_none() {
                sample.first_frame_marker_ms = Some(now);
                first_frame_at = Some(Instant::now());
            } else if marker.ev == EV_INTERACTIVE && interactive_at.is_none() {
                sample.interactive_marker_ms = Some(now);
                interactive_at = Some(Instant::now());
            } else if marker.ev == EV_SEARCH && marker.detail == PROBE_QUERY {
                if let Some(typed) = typed_at {
                    sample.typed_search_validated_ms = Some(now);
                    sample.typed_search_latency_ms = Some(ms_since(typed));
                    sample.search_count = Some(marker.n);
                }
            }
        }
        if let Some(count) = sample.search_count {
            sample.metrics_at_validation = win::process_metrics(&child);
            break if count == expected {
                "VERIFIED".to_string()
            } else {
                format!("FAILED: search returned {count}, fixture expects {expected}")
            };
        }
        if let (Some(target), Some(ready), None) = (window, interactive_at.or(first_frame_at), typed_at) {
            let keyboard_ready = keyboard.check(target);
            if win::is_foreground(target) {
                if interactive_at.is_some() && keyboard_ready {
                    typed_at = Some(Instant::now());
                    if !win::type_text(target, PROBE_QUERY) {
                        break "NOT VERIFIED: the system rejected the synthetic keystrokes".to_string();
                    }
                } else if interactive_at.is_some() && ready.elapsed() > FOREGROUND_GRACE {
                    break "NOT VERIFIED: the embedded WebView did not acquire native keyboard focus".to_string();
                }
            } else if ready.elapsed() <= FOREGROUND_GRACE {
                win::request_foreground(target);
            } else {
                // Never type into a window that is not ours.
                break "NOT VERIFIED: the window was not in the foreground".to_string();
            }
        }
        if let Some(status) = child.try_wait()? {
            break format!("FAILED: process exited early ({status})");
        }
        if start.elapsed() > RUN_TIMEOUT {
            break "FAILED: timed out".to_string();
        }
        win::wait_for_exit(&child, POLL);
    };
    sample.exit = shut_down(&mut child, window)?;
    Ok(sample)
}

fn series(samples: &[Sample], pick: impl Fn(&Sample) -> Option<f64>) -> Option<Summary> {
    summarize(&samples.iter().filter_map(pick).collect::<Vec<_>>())
}

pub fn startup(opts: &Opts) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts
        .exe
        .clone()
        .unwrap_or_else(|| exe_path(&opts.root, candidate));
    let exe_bytes = std::fs::read(&exe)
        .map_err(|e| format!("release build missing at {}: {e}", exe.display()))?;
    let data_dir = profile_dir(&opts.root, candidate);
    if !data_dir.join(pulsebench_core::identity::DB_FILE).exists() {
        return Err(format!(
            "profile not seeded; run: pulsebench-hub reset --candidate {candidate}"
        )
        .into());
    }

    // The list a contender shows is the non-archived notes matching the query.
    let fixture = generate(opts.profile, DEFAULT_SEED)?;
    let needle = normalize(PROBE_QUERY);
    let expected = fixture
        .notes
        .iter()
        .filter(|note| !note.archived && note_matches(note, &needle))
        .count() as i64;

    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-s01-markers.jsonl"));
    let memory = win::physical_memory();

    let mut samples = Vec::with_capacity(opts.runs);
    for run in 1..=opts.runs {
        let sample = one_run(run, &exe, &data_dir, &markers, expected)?;
        println!(
            "run {run:>2}: window {:>8} ms, validated {:>8} ms, {}",
            sample.window_visible_ms.map_or("-".into(), |v| format!("{v:.1}")),
            sample.typed_search_validated_ms.map_or("-".into(), |v| format!("{v:.1}")),
            sample.probe
        );
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);

    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S01",
        candidate: candidate.to_string(),
        app_id: app_id(candidate),
        profile: opts.profile.name(),
        started_unix_s,
        method: "External launch on the hub's monotonic clock; 1 ms poll; interactive after a keyboard-layout-aware search returned the expected count",
        caveats: vec![
            "Run 1 follows whatever the file cache held; true cold start (after reboot or cache flush) is NOT MEASURED",
            "Metrics cover the contender process only, not a process tree",
            "First-frame time comes from the contender's marker, observed by polling",
        ],
        probe_query: PROBE_QUERY,
        expected_search_count: expected,
        environment: Environment {
            os: std::env::consts::OS,
            rustc: tool_version("rustc"),
            total_ram_bytes: memory.map(|m| m.0),
            available_ram_bytes_at_start: memory.map(|m| m.1),
            exe: exe.display().to_string(),
            exe_bytes: exe_bytes.len() as u64,
            exe_sha256: sha256_hex(&exe_bytes),
        },
        window_visible_ms: series(&samples, |s| s.window_visible_ms),
        typed_search_validated_ms: series(&samples, |s| s.typed_search_validated_ms),
        working_set_bytes: series(&samples, |s| {
            s.metrics_at_validation.map(|m| m.working_set_bytes as f64)
        }),
        private_bytes: series(&samples, |s| {
            s.metrics_at_validation.map(|m| m.private_bytes as f64)
        }),
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-s01.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;

    let verified = report.samples.iter().filter(|s| s.probe == "VERIFIED").count();
    println!("verified {verified}/{} runs; raw results: {}", report.samples.len(), out.display());
    for (name, summary) in [
        ("window visible ms", &report.window_visible_ms),
        ("typed search validated ms", &report.typed_search_validated_ms),
    ] {
        if let Some(s) = summary {
            println!("{name}: n={} min={:.1} p50={:.1} max={:.1}", s.n, s.min, s.p50, s.max);
        }
    }
    Ok(())
}

//! S13, Windows material: each contender is started twice on a fresh
//! profile, with the saved Mica setting off and then on. The app's own
//! `material` marker says what it applied; the hub reads the window's
//! `DWMWA_SYSTEMBACKDROP_TYPE` back from DWM to check it. Whether the client
//! area shows Mica (rather than only the title bar) needs a screenshot, so
//! the hub records the claim and leaves the pixels to the manual check.

use crate::persist::{Session, ACTION_TIMEOUT};
use crate::run::{Marker, POLL};
use crate::win;
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::SETTING_MICA;
use pulsebench_core::identity::{app_id, DB_FILE};
use pulsebench_core::markers::{
    EV_MATERIAL, MATERIAL_MICA, MATERIAL_NEUTRAL, MATERIAL_TITLE_BAR, MATERIAL_UNAVAILABLE,
};
use pulsebench_core::Store;
use pulsebench_material as material;
use serde::Serialize;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Every contender's window title starts with this.
const TITLE_PREFIX: &str = "PulseBench Workbench";

/// One start of the app with the Mica setting `mica`.
#[derive(Serialize, Default)]
struct Sample {
    mica: bool,
    /// The app's last `material` marker detail, if it sent one.
    marker: Option<String>,
    /// `DWMWA_SYSTEMBACKDROP_TYPE` read back from the window (2 = Mica).
    dwm_backdrop: Option<i32>,
    /// What the screenshot must confirm: `client` (Mica behind the content),
    /// `title-bar` (title bar only, STYLE_ONLY for the client) or `none`.
    claim: &'static str,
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
    not_measured: &'static str,
    samples: Vec<Sample>,
}

/// Saves the Mica setting into the candidate's freshly seeded profile.
fn save_mica(data_dir: &Path, on: bool) -> Res<()> {
    let store = Store::open(&data_dir.join(DB_FILE))?;
    store.set_setting(SETTING_MICA, if on { "on" } else { "off" })?;
    Ok(())
}

/// Collects markers until a `material` marker arrives or the wait ends;
/// returns the last one seen.
fn wait_material(session: &mut Session) -> Res<Option<Marker>> {
    let start = Instant::now();
    // Launch may already have collected it while waiting for readiness.
    let mut last = session.other.iter().rev().find(|m| m.ev == EV_MATERIAL).cloned();
    loop {
        for marker in session.fresh() {
            if marker.ev == EV_MATERIAL {
                last = Some(marker);
            }
        }
        if last.is_some() || start.elapsed() > ACTION_TIMEOUT {
            return Ok(last);
        }
        if session.child.try_wait()?.is_some() {
            return Ok(last);
        }
        win::wait_for_exit(&session.child, POLL);
    }
}

/// The verdict of one sample from the marker and the DWM value.
fn judge(sample: &mut Sample) {
    let dwm_mica = sample.dwm_backdrop == Some(material::BACKDROP_MICA);
    let marker = sample.marker.as_deref();
    sample.claim = match marker {
        Some(MATERIAL_MICA) => "client",
        Some(MATERIAL_TITLE_BAR) => "title-bar",
        _ => "none",
    };
    sample.verdict = match (sample.mica, marker) {
        (_, None) => "NOT VERIFIED: no material marker".to_string(),
        (false, Some(MATERIAL_NEUTRAL)) if !dwm_mica => "VERIFIED".to_string(),
        (true, Some(MATERIAL_MICA | MATERIAL_TITLE_BAR)) if dwm_mica => "VERIFIED".to_string(),
        (true, Some(MATERIAL_UNAVAILABLE)) => "NOT VERIFIED: the app reports Mica unavailable".to_string(),
        (_, Some(other)) => format!(
            "NOT VERIFIED: marker {other:?} with DWM backdrop {:?}",
            sample.dwm_backdrop
        ),
    };
}

fn run_one(exe: &Path, data_dir: &Path, markers: &Path, mica: bool) -> Res<Sample> {
    let mut sample = Sample {
        mica,
        ..Sample::default()
    };
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok(sample);
        }
    };
    sample.marker = wait_material(&mut session)?.map(|m| m.detail);
    let pid = session.child.id();
    sample.dwm_backdrop = material::window_of_process(pid, TITLE_PREFIX)
        .and_then(|hwnd| material::backdrop_type(hwnd).ok());
    sample.exit = session.close()?;
    judge(&mut sample);
    Ok(sample)
}

/// `run --scenario s13`.
pub fn s13(opts: &Opts) -> Res<()> {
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
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-s13-markers.jsonl"));

    let mut samples = Vec::new();
    for mica in [false, true] {
        reseed(opts, candidate)?;
        save_mica(&data_dir, mica)?;
        let sample = run_one(&exe, &data_dir, &markers, mica)?;
        println!(
            "mica {}: marker {:?}, DWM backdrop {:?}, {}",
            if mica { "on " } else { "off" },
            sample.marker,
            sample.dwm_backdrop,
            sample.verdict
        );
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;

    let report = Report {
        schema: "pulsebench.run.v1",
        scenario: "S13",
        candidate: candidate.to_string(),
        app_id: app_id(candidate),
        started_unix_s,
        method: concat!(
            "Fresh profile per start with the saved Mica setting off, then on; the app's material ",
            "marker compared with DWMWA_SYSTEMBACKDROP_TYPE read back from its window"
        ),
        not_measured: concat!(
            "Whether Mica is visible behind the content (claim `client`) or only in the title bar ",
            "(`title-bar`, STYLE_ONLY): confirmed by screenshot in docs/S13_RESULTS.md"
        ),
        samples,
    };
    let out = raw_dir.join(format!("{started_unix_s}-{candidate}-s13.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    let verified = report.samples.iter().filter(|s| s.verdict == "VERIFIED").count();
    println!("verified {verified}/{} starts; raw results: {}", report.samples.len(), out.display());
    Ok(())
}

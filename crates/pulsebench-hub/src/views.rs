//! Stage 3 and 4 gates: S05 Markdown preview, S09 virtual table, S11
//! controls tour.
//!
//! Like S06/S07 these drive the contender only through the shared keyboard
//! contract and typed text. Each step's result is the contender's own
//! marker (`preview`, `table`, `tour`), compared exactly with the same step
//! replayed on an in-memory Workbench over the same fixture. What a marker
//! cannot show (pixels, frame pacing) is reported as NOT MEASURED, never
//! guessed.

use crate::persist::{Session, ACTION_TIMEOUT, FOCUS_SETTLE};
use crate::run::{ms_since, Marker, POLL};
use crate::stats::{summarize, Summary};
use crate::win::{self, HandleCounts};
use crate::{exe_path, profile_dir, reseed, Opts, Res};
use pulsebench_core::app::Page;
use pulsebench_core::fixture::{generate, Profile, DEFAULT_SEED};
use pulsebench_core::identity::app_id;
use pulsebench_core::markdown;
use pulsebench_core::markers::{Markers, EV_PREVIEW, EV_SEARCH, EV_TABLE, EV_TOUR};
use pulsebench_core::search::normalize;
use pulsebench_core::shortcut::Action;
use pulsebench_core::{Store, Workbench};
use serde::Serialize;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// S05: typed into the focused search box; the first match is opened. Every
/// ordinary fixture note has a `## Notes` heading, a nested list, a checklist,
/// a table and a code fence. (The fixture's Unicode sampler is archived, so it
/// never appears in the list; Unicode rendering stays a manual check.)
pub const S05_QUERY: &str = "Notes";
/// S09: wheel notches per scroll pass (down, then back up).
const S09_NOTCHES: i32 = 150;
/// S09: scroll passes; the memory plateau compares the last two.
const S09_PASSES: usize = 3;
/// S09: growth between the last two passes still called a plateau.
const PLATEAU_TOLERANCE: f64 = 0.10;

/// The S09 script: every column sorted, reversed twice, every preset filter
/// (the last preset clears the filter again).
pub fn s09_script() -> Vec<Action> {
    let mut script = vec![Action::Show(Page::Data)];
    script.extend([Action::SortNext; 7]);
    script.extend([Action::SortReverse; 2]);
    script.extend([Action::RowFilterNext; 4]);
    script
}

/// The S11 script: the controls page, then the 25-step tour.
pub fn s11_script() -> Vec<Action> {
    let mut script = vec![Action::Show(Page::Controls)];
    script.extend([Action::TourStep; pulsebench_core::gallery::TOUR.len()]);
    script
}

fn reference(profile: Profile) -> Res<Workbench> {
    let fixture = generate(profile, DEFAULT_SEED)?;
    let mut store = Store::open_in_memory()?;
    store.seed(&fixture)?;
    Ok(Workbench::with_store(store, Markers::disabled())?)
}

/// What the contender's `table` marker must say after each S09 action
/// (`None` for actions that do not reorder).
pub fn s09_expected(profile: Profile) -> Res<Vec<Option<(String, i64)>>> {
    let mut wb = reference(profile)?;
    let mut out = Vec::new();
    for action in s09_script() {
        let before = (wb.sort(), wb.row_filter().to_string(), wb.row_order.len());
        wb.apply(action);
        let after = (wb.sort(), wb.row_filter().to_string(), wb.row_order.len());
        let reorders = !matches!(action, Action::Show(_)) || before != after;
        out.push(reorders.then(|| {
            let (key, descending) = wb.sort();
            let first = wb.row_at(0).map_or(0, |row| row.id);
            let direction = if descending { "desc" } else { "asc" };
            (
                format!("{}:{direction}:{first}", key.label()),
                wb.row_order.len() as i64,
            )
        }));
    }
    Ok(out)
}

/// The `tour` marker detail expected after each tour step.
pub fn s11_expected(profile: Profile) -> Res<Vec<String>> {
    let mut wb = reference(profile)?;
    let mut out = Vec::new();
    for _ in 0..pulsebench_core::gallery::TOUR.len() {
        let step = wb.gallery.next_step();
        out.push(format!("{}|{}", step.name(), wb.gallery.summary()));
    }
    Ok(out)
}

/// The note S05 opens and its Markdown block count.
pub fn s05_expected(profile: Profile) -> Res<Option<(String, i64)>> {
    let fixture = generate(profile, DEFAULT_SEED)?;
    let mut store = Store::open_in_memory()?;
    store.seed(&fixture)?;
    let heads = store.note_heads(S05_QUERY)?;
    let Some(head) = heads.first() else {
        return Ok(None);
    };
    let body = fixture
        .notes
        .iter()
        .find(|n| n.id == head.id)
        .map(|n| n.body.clone())
        .unwrap_or_default();
    Ok(Some((head.id.clone(), markdown::parse(&body).len() as i64)))
}

#[derive(Serialize, Default)]
struct Sample {
    run: usize,
    verdict: String,
    interactive_ms: Option<f64>,
    actions_sent: usize,
    action_latency_ms: Option<Summary>,
    /// S05: from Ctrl+O to the app answering the next chord, i.e. until the
    /// preview frame was laid out and input was accepted again.
    preview_ready_ms: Option<f64>,
    /// S09: private bytes after each scroll pass.
    private_bytes_by_pass: Vec<u64>,
    /// S09: chord latency right after scrolling.
    after_scroll_ms: Option<f64>,
    /// S11: handles and GUI objects before and after the tour.
    handles_before: Option<HandleCounts>,
    handles_after: Option<HandleCounts>,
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
    not_measured: &'static str,
    samples: Vec<Sample>,
    action_latency_ms: Option<Summary>,
}

/// Waits for a marker of kind `ev` (already seen while driving, or new).
fn wait_marker(
    session: &mut Session,
    ev: &str,
    want: impl Fn(&Marker) -> bool,
) -> Res<Option<Marker>> {
    let start = Instant::now();
    loop {
        let fresh = session.fresh();
        session.other.extend(fresh);
        if let Some(at) = session.other.iter().position(|m| m.ev == ev && want(m)) {
            let found = session.other.remove(at);
            session.other.drain(..at);
            return Ok(Some(found));
        }
        if start.elapsed() > ACTION_TIMEOUT {
            return Ok(None);
        }
        if session.child.try_wait()?.is_some() {
            return Ok(None);
        }
        win::wait_for_exit(&session.child, POLL);
    }
}

/// The last marker of kind `ev` collected while driving, removing all.
fn take_last(session: &mut Session, ev: &str) -> Option<Marker> {
    let mut last = None;
    session.other.retain(|m| {
        if m.ev == ev {
            last = Some(m.clone());
            false
        } else {
            true
        }
    });
    last
}

/// Runs `script`, checking after each action with `check`; returns the
/// latencies, or the failure verdict.
fn run_script(
    session: &mut Session,
    script: &[Action],
    sample: &mut Sample,
    mut check: impl FnMut(usize, &mut Session) -> Option<String>,
) -> Res<Result<Vec<f64>, String>> {
    let mut latencies = Vec::new();
    for (i, action) in script.iter().enumerate() {
        match session.drive(*action)? {
            Ok(ms) => {
                latencies.push(ms);
                sample.actions_sent += 1;
            }
            Err(reason) => return Ok(Err(reason)),
        }
        if let Some(problem) = check(i, session) {
            return Ok(Err(problem));
        }
    }
    Ok(Ok(latencies))
}

fn s05_run(session: &mut Session, sample: &mut Sample, expected: &(String, i64)) -> Res<Vec<f64>> {
    if !win::type_text(session.window, S05_QUERY) {
        sample.verdict = "NOT VERIFIED: typing was refused".to_string();
        return Ok(Vec::new());
    }
    let query = normalize(S05_QUERY);
    if wait_marker(session, EV_SEARCH, |m| m.detail == query)?.is_none() {
        sample.verdict = "FAILED: the typed search was not applied".to_string();
        return Ok(Vec::new());
    }
    let sent = Instant::now();
    let mut latencies = Vec::new();
    for action in [Action::OpenFirst, Action::Show(Page::Notes)] {
        match session.drive(action)? {
            Ok(ms) => {
                latencies.push(ms);
                sample.actions_sent += 1;
            }
            Err(reason) => {
                sample.verdict = reason;
                return Ok(latencies);
            }
        }
    }
    sample.preview_ready_ms = Some(ms_since(sent));
    sample.verdict = match take_last(session, EV_PREVIEW) {
        None => "FAILED: no preview marker after Ctrl+O".to_string(),
        Some(m) if (m.detail.as_str(), m.n) == (expected.0.as_str(), expected.1) => {
            "VERIFIED".to_string()
        }
        Some(m) => format!(
            "FAILED: opened {} with {} blocks, expected {} with {}",
            m.detail, m.n, expected.0, expected.1
        ),
    };
    Ok(latencies)
}

fn s09_run(
    session: &mut Session,
    sample: &mut Sample,
    expected: &[Option<(String, i64)>],
) -> Res<Vec<f64>> {
    let script = s09_script();
    let outcome = run_script(session, &script, sample, |i, s| {
        let want = expected.get(i)?.as_ref()?;
        match take_last(s, EV_TABLE) {
            Some(m) if (m.detail.as_str(), m.n) == (want.0.as_str(), want.1) => None,
            Some(m) => Some(format!(
                "FAILED: step {} gave {} ({} rows), expected {} ({} rows)",
                i + 1,
                m.detail,
                m.n,
                want.0,
                want.1
            )),
            None => Some(format!("FAILED: step {} left no table marker", i + 1)),
        }
    })?;
    let mut latencies = match outcome {
        Ok(l) => l,
        Err(reason) => {
            sample.verdict = reason;
            return Ok(Vec::new());
        }
    };
    for _ in 0..S09_PASSES {
        if !win::is_foreground(session.window)
            || !win::wheel_over(session.window, S09_NOTCHES)
            || !win::wheel_over(session.window, -S09_NOTCHES)
        {
            sample.verdict = "NOT VERIFIED: wheel input refused or focus lost".to_string();
            return Ok(latencies);
        }
        win::wait_for_exit(&session.child, FOCUS_SETTLE);
        if let Some(m) = win::process_metrics(&session.child) {
            sample.private_bytes_by_pass.push(m.private_bytes);
        }
    }
    match session.drive(Action::Show(Page::Data))? {
        Ok(ms) => {
            sample.after_scroll_ms = Some(ms);
            latencies.push(ms);
            sample.actions_sent += 1;
        }
        Err(reason) => {
            sample.verdict = format!("{reason} (after scrolling)");
            return Ok(latencies);
        }
    }
    let plateau = match sample.private_bytes_by_pass.as_slice() {
        [.., a, b] if *a > 0 => (*b as f64 - *a as f64) / *a as f64 <= PLATEAU_TOLERANCE,
        _ => false,
    };
    sample.verdict = if plateau {
        "VERIFIED".to_string()
    } else {
        "FAILED: private bytes kept growing across scroll passes".to_string()
    };
    Ok(latencies)
}

fn s11_run(session: &mut Session, sample: &mut Sample, expected: &[String]) -> Res<Vec<f64>> {
    sample.handles_before = win::handle_counts(&session.child);
    let script = s11_script();
    let outcome = run_script(session, &script, sample, |i, s| {
        if i == 0 {
            return None;
        }
        let want = expected.get(i - 1)?;
        match take_last(s, EV_TOUR) {
            Some(m) if &m.detail == want => None,
            Some(m) => Some(format!("FAILED: tour step {i} gave {}, expected {want}", m.detail)),
            None => Some(format!("FAILED: tour step {i} left no tour marker")),
        }
    })?;
    sample.handles_after = win::handle_counts(&session.child);
    match outcome {
        Ok(latencies) => {
            sample.verdict = "VERIFIED".to_string();
            Ok(latencies)
        }
        Err(reason) => {
            sample.verdict = reason;
            Ok(Vec::new())
        }
    }
}

/// `run --scenario s05|s09|s11`.
pub fn views(opts: &Opts, scenario: &'static str) -> Res<()> {
    let candidate = opts.candidate()?;
    let exe = opts
        .exe
        .clone()
        .unwrap_or_else(|| exe_path(&opts.root, candidate));
    if !exe.is_file() {
        return Err(format!("release build missing at {}", exe.display()).into());
    }
    if scenario == "S09" && opts.profile != Profile::Bench {
        println!("note: S09 is specified for 10k rows; pass --profile bench");
    }
    let expected = Expected {
        s05: s05_expected(opts.profile)?,
        s09: s09_expected(opts.profile)?,
        s11: s11_expected(opts.profile)?,
    };
    let data_dir = profile_dir(&opts.root, candidate);
    let started_unix_s = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let raw_dir = opts.root.join("results").join("raw");
    std::fs::create_dir_all(&raw_dir)?;
    let tag = scenario.to_ascii_lowercase();
    let markers = raw_dir.join(format!("{started_unix_s}-{candidate}-{tag}-markers.jsonl"));

    let mut samples = Vec::with_capacity(opts.runs);
    let mut all = Vec::new();
    for run in 1..=opts.runs {
        reseed(opts, candidate)?;
        let mut sample = Sample {
            run,
            ..Sample::default()
        };
        let (latencies, exit) = run_one(&exe, &data_dir, &markers, scenario, &mut sample, &expected)?;
        sample.exit = exit;
        sample.action_latency_ms = summarize(&latencies);
        println!("run {run:>2}: {} actions, {}", sample.actions_sent, sample.verdict);
        all.extend(latencies);
        samples.push(sample);
    }
    let _ = std::fs::remove_file(&markers);
    reseed(opts, candidate)?;

    let report = Report {
        schema: "pulsebench.run.v1",
        scenario,
        candidate: candidate.to_string(),
        app_id: app_id(candidate),
        profile: opts.profile.name(),
        started_unix_s,
        method: concat!(
            "Fresh profile per run; Ctrl chords and layout-aware text with SendInput, mouse wheel over the ",
            "content area; each step confirmed by the app's own marker and compared with the ",
            "same step replayed on an in-memory Workbench"
        ),
        not_measured: concat!(
            "Pixels of the preview and table, frame pacing and stalls (need ETW/WPR captures), ",
            "column resizing, screen-reader output: recorded by hand in docs/STAGE4_MANUAL.md"
        ),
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
    Ok(())
}

/// The replayed expectations of all three scenarios.
struct Expected {
    s05: Option<(String, i64)>,
    s09: Vec<Option<(String, i64)>>,
    s11: Vec<String>,
}

fn run_one(
    exe: &Path,
    data_dir: &Path,
    markers: &Path,
    scenario: &str,
    sample: &mut Sample,
    expected: &Expected,
) -> Res<(Vec<f64>, String)> {
    let mut session = match Session::launch(exe, data_dir, markers)? {
        Ok(session) => session,
        Err(reason) => {
            sample.verdict = reason;
            return Ok((Vec::new(), String::new()));
        }
    };
    sample.interactive_ms = Some(session.interactive_ms);
    let latencies = match (scenario, &expected.s05) {
        ("S05", Some(note)) => s05_run(&mut session, sample, note)?,
        ("S05", None) => {
            sample.verdict = format!("NOT VERIFIED: no note matches {S05_QUERY:?}");
            Vec::new()
        }
        ("S09", _) => s09_run(&mut session, sample, &expected.s09)?,
        _ => s11_run(&mut session, sample, &expected.s11)?,
    };
    Ok((latencies, session.close()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s09_expectations_cover_every_reordering_step() {
        let expected = s09_expected(Profile::Normal).unwrap();
        assert_eq!(expected.len(), s09_script().len());
        assert!(expected[1..].iter().all(Option::is_some));
        // The last preset clears the filter: every row is back.
        assert_eq!(expected.last().unwrap().as_ref().unwrap().1, 1_000);
        // "zzz-nomatch" leaves nothing.
        assert_eq!(expected[expected.len() - 2].as_ref().unwrap().1, 0);
    }

    #[test]
    fn s11_ends_where_the_core_tour_ends() {
        let expected = s11_expected(Profile::Normal).unwrap();
        assert_eq!(expected.len(), 25);
        assert!(expected[0].starts_with("click|c1 "));
    }

    #[test]
    fn s05_finds_a_rich_note() {
        let (id, blocks) = s05_expected(Profile::Normal).unwrap().unwrap();
        assert!(id.starts_with("n-"));
        assert!(blocks > 3);
    }
}

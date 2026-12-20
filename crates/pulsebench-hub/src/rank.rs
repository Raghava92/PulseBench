//! Stage 7 and 8: the Windows leaderboard, from the newest raw report of each
//! scenario per contender, plus the hand assessment in
//! `results/ux/assessment.json` for what no probe can measure.
//!
//! Gates first (launch, typed search, save and theme persistence). Then ten
//! categories, each ranked on its own: speed, responsiveness, smoothness,
//! heavy load, resources, size, stability, accessibility, UI/UX and features.
//!
//! Every metric gets two scores. *Raw*: 100 for the best gated contender,
//! others by ratio. *Practical*: a difference smaller than the metric's
//! just-noticeable difference (JND) counts as a tie, so 5 ms against 7 ms, or
//! 20 MiB against 23 MiB, no longer decides anything. Category ranks and the
//! "desktop" weighting use practical scores; the v4 policy weighting keeps raw
//! scores, as that policy was written. A metric with no report is N/A, never
//! zero. No weighting is a universal verdict; the HTML says so.

use crate::rank_out::{print_board, write_outputs};
use crate::{exe_path, Res};
use pulsebench_core::identity::CANDIDATES;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Rustolonia's NativeAOT host, outside the project: part of its footprint.
const RUSTOLONIA_HOST: &str = "rustolonia\\host\\12.2.3\\win-x64";

/// Category names, in the order of every weight table below.
pub const CATEGORIES: [&str; 10] = [
    "speed", "responsiveness", "smoothness", "heavy_load", "resources", "size", "stability", "accessibility", "ux", "features",
];

/// Weightings over `CATEGORIES`: name, uses practical scores, weights.
pub const WEIGHTINGS: [(&str, bool, [f64; 10]); 4] = [
    // What a person choosing a desktop app weighs: look, controls and feel
    // first, once speed and memory are inside what anyone can notice.
    ("desktop", true, [5.0, 15.0, 10.0, 5.0, 7.0, 3.0, 10.0, 15.0, 20.0, 10.0]),
    // The v4 instruction file's 30/30/20/15 (effort has no data), split evenly
    // over the categories that make up each of its groups.
    ("v4_policy", false, [7.5, 7.5, 7.5, 7.5, 24.0, 6.0, 15.0, 6.0, 8.0, 6.0]),
    ("equal", true, [10.0; 10]),
    ("performance", true, [15.0, 20.0, 15.0, 15.0, 15.0, 10.0, 10.0, 0.0, 0.0, 0.0]),
];

/// One metric: category index, direction, and its just-noticeable difference
/// as an absolute amount and a share of the best value (the larger applies).
pub struct MetricDef {
    pub name: &'static str,
    pub category: usize,
    pub higher_better: bool,
    pub jnd_abs: f64,
    pub jnd_rel: f64,
}

const fn m(name: &'static str, category: usize, higher_better: bool, jnd_abs: f64, jnd_rel: f64) -> MetricDef {
    MetricDef { name, category, higher_better, jnd_abs, jnd_rel }
}

/// Every ranked metric. JNDs: 100 ms for one-off waits (Nielsen's "instant"
/// limit), one 60 Hz frame (17 ms) for in-app reactions, 20 MiB or 15 % for
/// memory on this 8 GB machine, 10 MiB or 25 % for disk.
/// S20's "settled" time is published in the raw report but not ranked: a
/// blinking caret repaints the whole window in most frameworks, so the last
/// redraw after a switch measures the caret, not the app.
pub const METRICS: [MetricDef; 29] = [
    m("s01_window_visible_ms", 0, false, 100.0, 0.0),
    m("s01_search_validated_ms", 0, false, 100.0, 0.0),
    m("s01_startup_cpu_ms", 0, false, 100.0, 0.0),
    m("s20_nav_paint_p50_ms", 1, false, 17.0, 0.0),
    m("s20_nav_paint_p95_ms", 1, false, 17.0, 0.0),
    m("s06_action_ms", 1, false, 17.0, 0.0),
    m("s05_preview_ready_ms", 1, false, 50.0, 0.0),
    m("s20_scroll_fps", 2, true, 5.0, 0.0),
    m("s20_scroll_frame_p95_ms", 2, false, 4.0, 0.0),
    m("s20_scroll_stutter_pct", 2, false, 1.0, 0.0),
    m("s09_action_ms", 3, false, 17.0, 0.0),
    m("s09_peak_private_mib", 3, false, 20.0, 0.15),
    m("s20_scroll_first_paint_ms", 3, false, 17.0, 0.0),
    m("s01_working_set_mib", 4, false, 20.0, 0.15),
    m("s01_private_mib", 4, false, 20.0, 0.15),
    m("s20_idle_cpu_pct", 4, false, 1.0, 0.0),
    m("s20_idle_redraws_per_s", 4, false, 2.0, 0.0),
    m("exe_mib", 5, false, 5.0, 0.20),
    m("install_mib", 5, false, 10.0, 0.25),
    m("verified_ratio", 6, true, 0.0, 0.0),
    m("s21_p99_ms", 6, false, 17.0, 0.0),
    m("s21_hitches", 6, false, 5.0, 0.0),
    m("s21_private_drift_mib_per_100", 6, false, 0.5, 0.0),
    m("s11_handle_growth", 6, false, 10.0, 0.0),
    m("uia_named_interactive", 7, true, 0.0, 0.10),
    m("uia_control_types", 7, true, 1.0, 0.0),
    m("material_level", 8, true, 0.0, 0.0),
    m("assessed_ux", 8, true, 5.0, 0.0),
    m("assessed_features", 9, true, 5.0, 0.0),
];

/// One contender's row: raw metrics, category scores, totals and ranks
/// (`cat:<category>` per category, the weighting name per weighting).
#[derive(Serialize)]
pub struct Entry {
    pub candidate: &'static str,
    pub gate: String,
    pub metrics: BTreeMap<&'static str, Option<f64>>,
    pub raw: BTreeMap<&'static str, Option<f64>>,
    pub practical: BTreeMap<&'static str, Option<f64>>,
    pub totals: BTreeMap<&'static str, Option<f64>>,
    pub ranks: BTreeMap<String, Option<usize>>,
}

/// Everything `rank` publishes, serialised as leaderboard.json.
#[derive(Serialize)]
pub struct Leaderboard {
    pub schema: &'static str,
    pub platform: &'static str,
    pub policy: &'static str,
    pub not_measured: Vec<&'static str>,
    pub caveats: Vec<&'static str>,
    pub sources: BTreeMap<String, String>,
    pub assessment: Option<Value>,
    pub entries: Vec<Entry>,
}

/// `hub rank`: writes results/rank/leaderboard.{json,csv,html} and prints it.
pub fn rank(root: &Path) -> Res<()> {
    let newest = newest_reports(&root.join("results").join("raw"))?;
    let assessment: Option<Value> = std::fs::read_to_string(root.join("results").join("ux").join("assessment.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let mut sources = BTreeMap::new();
    let mut entries = Vec::new();
    for candidate in CANDIDATES.iter().copied() {
        let reports: BTreeMap<String, Value> = newest
            .iter()
            .filter(|((c, _), _)| c == candidate)
            .filter_map(|((_, s), path)| {
                sources.insert(format!("{candidate}/{s}"), path.display().to_string());
                let text = std::fs::read_to_string(path).ok()?;
                Some((s.clone(), serde_json::from_str(&text).ok()?))
            })
            .collect();
        let mut metrics = metrics(root, candidate, &reports);
        let assessed = assessment.as_ref().and_then(|a| a.pointer(&format!("/scores/{candidate}")));
        metrics.insert("assessed_ux", assessed.and_then(|s| s.get("ux")?.as_f64()));
        metrics.insert("assessed_features", assessed.and_then(|s| s.get("features")?.as_f64()));
        entries.push(Entry {
            candidate,
            gate: gate(&reports),
            metrics,
            raw: BTreeMap::new(),
            practical: BTreeMap::new(),
            totals: BTreeMap::new(),
            ranks: BTreeMap::new(),
        });
    }
    score(&mut entries);
    let board = Leaderboard {
        schema: "pulsebench.leaderboard.v2",
        platform: "windows",
        policy: "gates first; ten categories ranked alone; practical scores tie differences below each metric's JND",
        not_measured: vec![
            "GPU time (no trace analyser installed)",
            "screen-reader speech output (the accessibility tree is measured, speech is not)",
            "development effort (no effort log)",
        ],
        caveats: vec![
            "one machine, 8 GB RAM, one display; MacType hooks every process (same for all)",
            "install size: exe, plus NSH's package folder and Rustolonia's NativeAOT host",
            "accessibility counts include the window's own title-bar buttons for every contender",
            "UI/UX and features are a scored hand assessment (results/ux/assessment.json), not a probe",
            "a weighted rank is one reading of the raw metrics, not a universal winner",
        ],
        sources,
        assessment,
        entries,
    };
    write_outputs(root, &board)?;
    print_board(&board);
    Ok(())
}

/// The newest `<unix>-<candidate>-<scenario>.json` per (candidate, scenario).
fn newest_reports(raw: &Path) -> Res<BTreeMap<(String, String), PathBuf>> {
    let mut newest: BTreeMap<(String, String), (u64, PathBuf)> = BTreeMap::new();
    for item in std::fs::read_dir(raw)? {
        let path = item?.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let mut parts = stem.splitn(3, '-');
        let (Some(t), Some(c), Some(s)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(t) = t.parse::<u64>() else { continue };
        let key = (c.to_string(), s.to_string());
        if newest.get(&key).is_none_or(|(old, _)| t > *old) {
            newest.insert(key, (t, path));
        }
    }
    Ok(newest.into_iter().map(|(k, (_, p))| (k, p)).collect())
}

/// The verdict text of one sample (S01 calls it `probe`).
fn verdict(sample: &Value) -> &str {
    sample
        .get("verdict")
        .or_else(|| sample.get("probe"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn samples(report: Option<&Value>) -> &[Value] {
    report
        .and_then(|r| r.get("samples"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// "PASS", or the first gate that failed: S01 needs one validated launch,
/// S06 and S07 every run VERIFIED.
fn gate(reports: &BTreeMap<String, Value>) -> String {
    let s01 = samples(reports.get("s01"));
    if !s01.iter().any(|s| verdict(s).starts_with("VERIFIED")) {
        return "FAIL: no validated S01 launch".to_string();
    }
    for scenario in ["s06", "s07"] {
        let runs = samples(reports.get(scenario));
        if runs.is_empty() || !runs.iter().all(|s| verdict(s).starts_with("VERIFIED")) {
            return format!("FAIL: {} not VERIFIED", scenario.to_uppercase());
        }
    }
    "PASS".to_string()
}

fn at(report: Option<&Value>, pointer: &str) -> Option<f64> {
    report?.pointer(pointer)?.as_f64()
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.retain(|v| v.is_finite());
    values.sort_by(f64::total_cmp);
    values.get(values.len().checked_sub(1)? / 2).copied()
}

/// Median over the VERIFIED samples of `report` of the value at `pointer`.
fn sample_median(report: Option<&Value>, pointer: &str) -> Option<f64> {
    median(
        samples(report)
            .iter()
            .filter(|s| verdict(s) == "VERIFIED")
            .filter_map(|s| s.pointer(pointer)?.as_f64())
            .collect(),
    )
}

const MIB: f64 = 1024.0 * 1024.0;

/// Every raw metric of one contender; `None` where no report holds it.
fn metrics(root: &Path, candidate: &str, r: &BTreeMap<String, Value>) -> BTreeMap<&'static str, Option<f64>> {
    let (s01, s09, s20, s21) = (r.get("s01"), r.get("s09"), r.get("s20"), r.get("s21"));
    let cpu = median(
        samples(s01)
            .iter()
            .filter_map(|s| {
                let m = s.get("metrics_at_validation")?;
                Some(m.get("cpu_user_ms")?.as_f64()? + m.get("cpu_kernel_ms")?.as_f64()?)
            })
            .collect(),
    );
    let peak = samples(s09)
        .iter()
        .flat_map(|s| s.get("private_bytes_by_pass").and_then(Value::as_array).into_iter().flatten())
        .filter_map(Value::as_f64)
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    let mut out = BTreeMap::new();
    out.insert("s01_window_visible_ms", at(s01, "/window_visible_ms/p50"));
    out.insert("s01_search_validated_ms", at(s01, "/typed_search_validated_ms/p50"));
    out.insert("s01_startup_cpu_ms", cpu);
    out.insert("s20_nav_paint_p50_ms", sample_median(s20, "/nav_first_paint_ms/p50"));
    out.insert("s20_nav_paint_p95_ms", sample_median(s20, "/nav_first_paint_ms/p95"));
    out.insert("s06_action_ms", at(r.get("s06"), "/action_latency_ms/p50"));
    out.insert("s05_preview_ready_ms", sample_median(r.get("s05"), "/preview_ready_ms"));
    out.insert("s20_scroll_fps", sample_median(s20, "/scroll_fps"));
    out.insert("s20_scroll_frame_p95_ms", sample_median(s20, "/scroll_frame_ms/p95"));
    out.insert("s20_scroll_stutter_pct", sample_median(s20, "/scroll_stutter_pct"));
    out.insert("s09_action_ms", at(s09, "/action_latency_ms/p50"));
    out.insert("s09_peak_private_mib", peak.map(|b| b / MIB));
    out.insert("s20_scroll_first_paint_ms", sample_median(s20, "/scroll_first_paint_ms"));
    out.insert("s01_working_set_mib", at(s01, "/working_set_bytes/p50").map(|b| b / MIB));
    out.insert("s01_private_mib", at(s01, "/private_bytes/p50").map(|b| b / MIB));
    out.insert("s20_idle_cpu_pct", sample_median(s20, "/idle_cpu_pct"));
    out.insert("s20_idle_redraws_per_s", sample_median(s20, "/idle_redraws_per_s"));
    out.insert("exe_mib", std::fs::metadata(exe_path(root, candidate)).ok().map(|m| m.len() as f64 / MIB));
    out.insert("install_mib", install_bytes(root, candidate).map(|b| b as f64 / MIB));
    out.insert("verified_ratio", verified_ratio(r));
    out.insert("s21_p99_ms", sample_median(s21, "/action_latency_ms/p99"));
    out.insert("s21_hitches", sample_median(s21, "/hitches_over_100ms"));
    out.insert("s21_private_drift_mib_per_100", sample_median(s21, "/private_drift_mib_per_100"));
    out.insert("s11_handle_growth", handle_growth(r.get("s11")));
    out.insert("uia_named_interactive", uia(s20, "named_interactive"));
    out.insert("uia_control_types", uia_types(s20));
    out.insert("material_level", material_level(r.get("s13")));
    out
}

/// S20: the mean over pages of one UIA count, median over runs.
fn uia(s20: Option<&Value>, field: &str) -> Option<f64> {
    median(
        samples(s20)
            .iter()
            .filter(|s| verdict(s) == "VERIFIED")
            .filter_map(|s| {
                let pages = s.get("uia_pages")?.as_array()?;
                let values: Vec<f64> = pages.iter().filter_map(|p| p.get(field)?.as_f64()).collect();
                (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
            })
            .collect(),
    )
}

/// S20: distinct UIA control types over all pages, median over runs.
fn uia_types(s20: Option<&Value>) -> Option<f64> {
    median(
        samples(s20)
            .iter()
            .filter(|s| verdict(s) == "VERIFIED")
            .filter_map(|s| {
                let pages = s.get("uia_pages")?.as_array()?;
                let mut kinds = std::collections::BTreeSet::new();
                for p in pages {
                    kinds.extend(p.get("control_types")?.as_array()?.iter().filter_map(Value::as_i64));
                }
                Some(kinds.len() as f64)
            })
            .collect(),
    )
}

/// S13 with Mica on: 100 when the client area shows it, 50 for the title
/// bar only, 0 when DWM does not hold it.
fn material_level(s13: Option<&Value>) -> Option<f64> {
    let on = samples(s13).iter().find(|s| s.get("mica").and_then(Value::as_bool) == Some(true))?;
    Some(match on.get("claim").and_then(Value::as_str) {
        Some("client") => 100.0,
        Some("title-bar") => 50.0,
        _ => 0.0,
    })
}

/// VERIFIED runs over all runs of every scenario, in percent.
fn verified_ratio(r: &BTreeMap<String, Value>) -> Option<f64> {
    let all: Vec<&Value> = r.values().flat_map(|v| samples(Some(v))).collect();
    let ok = all.iter().filter(|s| verdict(s).starts_with("VERIFIED")).count();
    (!all.is_empty()).then(|| ok as f64 * 100.0 / all.len() as f64)
}

/// S11: kernel, GDI and USER objects after the tour less before it (median).
fn handle_growth(s11: Option<&Value>) -> Option<f64> {
    let total = |h: &Value| -> Option<f64> {
        Some(h.get("handles")?.as_f64()? + h.get("gdi")?.as_f64()? + h.get("user")?.as_f64()?)
    };
    median(
        samples(s11)
            .iter()
            .filter_map(|s| Some(total(s.get("handles_after")?)? - total(s.get("handles_before")?)?))
            .collect(),
    )
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(items) = std::fs::read_dir(dir) else { return 0 };
    items
        .filter_map(Result::ok)
        .map(|item| match item.file_type() {
            Ok(t) if t.is_dir() => dir_bytes(&item.path()),
            Ok(_) => item.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

/// The exe; NSH's whole package folder; Rustolonia's exe and its host.
fn install_bytes(root: &Path, candidate: &str) -> Option<u64> {
    let exe = exe_path(root, candidate);
    let size = std::fs::metadata(&exe).ok()?.len();
    let packaged = exe.parent().is_some_and(|p| p.file_name().is_some_and(|n| n != "release"));
    if packaged {
        return exe.parent().map(dir_bytes);
    }
    if candidate == "rustolonia" {
        let host = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(RUSTOLONIA_HOST));
        return Some(size + host.as_deref().map_or(0, dir_bytes));
    }
    Some(size)
}

/// Raw and practical category scores, weighted totals, and ranks per
/// category and per weighting. Gated-out contenders get scores but no rank,
/// and do not set the best.
fn score(entries: &mut [Entry]) {
    let mut sums: Vec<[(f64, usize, f64, usize); 10]> = vec![[(0.0, 0, 0.0, 0); 10]; entries.len()];
    for def in &METRICS {
        let values: Vec<f64> = entries
            .iter()
            .filter(|e| e.gate == "PASS")
            .filter_map(|e| e.metrics.get(def.name).copied().flatten())
            .collect();
        let Some(best) = best_of(&values, def.higher_better) else { continue };
        for (e, sum) in entries.iter().zip(sums.iter_mut()) {
            let Some(v) = e.metrics.get(def.name).copied().flatten() else { continue };
            let slot = &mut sum[def.category];
            slot.0 += metric_score(v, best, def.higher_better);
            slot.1 += 1;
            slot.2 += practical_score(v, best, def);
            slot.3 += 1;
        }
    }
    for (e, sum) in entries.iter_mut().zip(&sums) {
        for (i, key) in CATEGORIES.iter().enumerate() {
            let (r, rn, p, pn) = sum[i];
            e.raw.insert(key, (rn > 0).then(|| r / rn as f64));
            e.practical.insert(key, (pn > 0).then(|| p / pn as f64));
        }
        for (name, practical, weights) in WEIGHTINGS {
            let cats = if practical { &e.practical } else { &e.raw };
            e.totals.insert(name, total(cats, &weights));
        }
    }
    for key in CATEGORIES {
        assign_ranks(entries, &format!("cat:{key}"), |e| e.practical.get(key).copied().flatten());
    }
    for (name, _, _) in WEIGHTINGS {
        assign_ranks(entries, name, |e| e.totals.get(name).copied().flatten());
    }
}

fn best_of(values: &[f64], higher_better: bool) -> Option<f64> {
    let fold = if higher_better { f64::max } else { f64::min };
    values.iter().copied().reduce(fold)
}

/// Competition ranking (1, 1, 3) of the gated contenders by `value`,
/// highest first; scores within 0.05 of each other share a place.
fn assign_ranks(entries: &mut [Entry], key: &str, value: impl Fn(&Entry) -> Option<f64>) {
    let mut order: Vec<(usize, f64)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.gate == "PASS")
        .filter_map(|(i, e)| Some((i, value(e)?)))
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut place = 0;
    for (n, (i, v)) in order.iter().enumerate() {
        if n == 0 || (order[n - 1].1 - v).abs() > 0.05 {
            place = n + 1;
        }
        entries[*i].ranks.insert(key.to_string(), Some(place));
    }
}

fn metric_score(value: f64, best: f64, higher_better: bool) -> f64 {
    if higher_better {
        if best <= 0.0 { 100.0 } else { (value / best * 100.0).clamp(0.0, 100.0) }
    } else if value <= 0.0 || best <= 0.0 {
        // A zero (no growth, no stutter) is the best possible; a negative is too.
        if value <= best.max(0.0) { 100.0 } else { 0.0_f64.max(100.0 - value) }
    } else {
        (best / value * 100.0).clamp(0.0, 100.0)
    }
}

/// 100 within the JND of the best; beyond it, the ratio to the edge of the
/// JND band, so only the part a person could notice costs points.
fn practical_score(value: f64, best: f64, def: &MetricDef) -> f64 {
    let jnd = def.jnd_abs.max(def.jnd_rel * best.abs());
    if def.higher_better {
        let edge = best - jnd;
        if value >= edge { 100.0 } else if edge <= 0.0 { 0.0 } else { (value / edge * 100.0).clamp(0.0, 100.0) }
    } else {
        let edge = best.max(0.0) + jnd;
        if value <= edge { 100.0 } else if edge <= 0.0 { 0.0 } else { (edge / value * 100.0).clamp(0.0, 100.0) }
    }
}

/// Weighted mean over the categories that have a value.
fn total(categories: &BTreeMap<&'static str, Option<f64>>, weights: &[f64; 10]) -> Option<f64> {
    let (mut sum, mut weight) = (0.0, 0.0);
    for (key, w) in CATEGORIES.iter().zip(weights) {
        if let Some(v) = categories.get(key).copied().flatten() {
            sum += v * w;
            weight += w;
        }
    }
    (weight > 0.0).then(|| sum / weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practical_score_ties_differences_below_the_jnd() {
        let latency = m("x", 1, false, 17.0, 0.0);
        assert_eq!(practical_score(20.0, 5.0, &latency), 100.0);
        assert!(practical_score(44.0, 5.0, &latency) < 100.0);
        let memory = m("y", 4, false, 20.0, 0.15);
        assert_eq!(practical_score(23.0, 20.0, &memory), 100.0);
        let fps = m("z", 2, true, 5.0, 0.0);
        assert_eq!(practical_score(56.0, 60.0, &fps), 100.0);
        assert!((practical_score(27.5, 60.0, &fps) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn weightings_sum_to_one_hundred() {
        for (name, _, w) in WEIGHTINGS {
            // v4's 5 % for development effort has no data and no category.
            let want = if name == "v4_policy" { 95.0 } else { 100.0 };
            assert!((w.iter().sum::<f64>() - want).abs() < 1e-9, "{name}");
        }
    }
}

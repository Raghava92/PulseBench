//! Output of `hub rank`: leaderboard.json, .csv and .html, and the console
//! table. Kept apart from the scoring so each file stays readable.

use crate::rank::{Entry, Leaderboard, CATEGORIES, METRICS, WEIGHTINGS};
use crate::Res;
use std::collections::BTreeMap;
use std::path::Path;

/// Why small differences are tied, shown at the top of the HTML.
const PRACTICAL_NOTE: &str = "Speed and memory matter until a person can no longer tell the difference. \
Suppose app A reacts in 5 ms and uses 20 MB, and app B reacts in 7 ms and uses 23 MB, but B has the clearer \
interface, the richer set of controls and faster in-app navigation. Nobody can see 2 ms or feel 3 MB on a \
desktop PC, so people choose B. The practical scores encode this: a difference below a metric's \
just-noticeable difference (JND) is a tie, and only the part beyond it costs points. That is why the desktop \
weighting gives UI/UX, accessibility and features real weight instead of letting tiny speed gaps decide.";

fn cell(v: Option<f64>) -> String {
    v.map_or_else(|| "N/A".to_string(), |v| format!("{v:.1}"))
}

fn rank_cell(e: &Entry, key: &str) -> String {
    e.ranks.get(key).copied().flatten().map_or("-".into(), |r| r.to_string())
}

/// HTML-escapes the few characters a gate message or path can carry.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Writes results/rank/leaderboard.{json,csv,html}.
pub fn write_outputs(root: &Path, board: &Leaderboard) -> Res<()> {
    let dir = root.join("results").join("rank");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("leaderboard.json"), serde_json::to_string_pretty(board)?)?;
    std::fs::write(dir.join("leaderboard.csv"), csv(board))?;
    std::fs::write(dir.join("leaderboard.html"), html(board))?;
    Ok(())
}

fn csv(board: &Leaderboard) -> String {
    let mut out = String::from("candidate,gate");
    for (name, _, _) in WEIGHTINGS {
        out.push_str(&format!(",rank_{name},total_{name}"));
    }
    for key in CATEGORIES {
        out.push_str(&format!(",rank_{key},practical_{key},raw_{key}"));
    }
    for def in &METRICS {
        out.push(',');
        out.push_str(def.name);
    }
    out.push('\n');
    for e in &board.entries {
        out.push_str(&format!("{},{}", e.candidate, e.gate.replace(',', ";")));
        for (name, _, _) in WEIGHTINGS {
            out.push_str(&format!(",{},{}", rank_cell(e, name), cell(e.totals[name])));
        }
        for key in CATEGORIES {
            let r = rank_cell(e, &format!("cat:{key}"));
            out.push_str(&format!(",{r},{},{}", cell(e.practical[key]), cell(e.raw[key])));
        }
        for def in &METRICS {
            out.push(',');
            out.push_str(&cell(e.metrics.get(def.name).copied().flatten()));
        }
        out.push('\n');
    }
    out
}

/// Rows of `entries` ordered by the rank under `key`.
fn ordered<'a>(entries: &'a [Entry], key: &str) -> Vec<&'a Entry> {
    let mut list: Vec<&Entry> = entries.iter().collect();
    list.sort_by_key(|e| e.ranks.get(key).copied().flatten().unwrap_or(usize::MAX));
    list
}

fn table(head: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::from("<table><thead><tr>");
    for h in head {
        out.push_str(&format!("<th>{}</th>", esc(h)));
    }
    out.push_str("</tr></thead><tbody>");
    for row in rows {
        out.push_str("<tr>");
        for c in row {
            out.push_str(&format!("<td>{}</td>", esc(c)));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
    out
}

fn weighting_table(board: &Leaderboard) -> String {
    let mut head = vec!["Contender".to_string(), "Gate".to_string()];
    for (name, practical, _) in WEIGHTINGS {
        let kind = if practical { "practical" } else { "raw" };
        head.push(format!("{name} ({kind}) rank"));
        head.push(format!("{name} total"));
    }
    let rows: Vec<Vec<String>> = ordered(&board.entries, "desktop")
        .into_iter()
        .map(|e| {
            let mut row = vec![e.candidate.to_string(), e.gate.clone()];
            for (name, _, _) in WEIGHTINGS {
                row.push(rank_cell(e, name));
                row.push(cell(e.totals[name]));
            }
            row
        })
        .collect();
    table(&head, &rows)
}

fn category_table(board: &Leaderboard) -> String {
    let mut head = vec!["Category".to_string()];
    head.extend((1..=board.entries.len()).map(|n| format!("#{n}")));
    let rows: Vec<Vec<String>> = CATEGORIES
        .iter()
        .map(|key| {
            let rank_key = format!("cat:{key}");
            let mut row = vec![key.replace('_', " ")];
            for e in ordered(&board.entries, &rank_key) {
                let score = cell(e.practical[key]);
                row.push(format!("{} {} ({score})", rank_cell(e, &rank_key), e.candidate));
            }
            row
        })
        .collect();
    table(&head, &rows)
}

fn metric_table(board: &Leaderboard) -> String {
    let mut head = vec!["Metric".to_string(), "Category".to_string(), "Better".to_string(), "JND".to_string()];
    head.extend(board.entries.iter().map(|e| e.candidate.to_string()));
    let rows: Vec<Vec<String>> = METRICS
        .iter()
        .map(|def| {
            let better = if def.higher_better { "higher" } else { "lower" };
            let jnd = match (def.jnd_abs > 0.0, def.jnd_rel > 0.0) {
                (true, true) => format!("{} or {:.0} %", def.jnd_abs, def.jnd_rel * 100.0),
                (false, true) => format!("{:.0} %", def.jnd_rel * 100.0),
                _ => def.jnd_abs.to_string(),
            };
            let mut row = vec![def.name.to_string(), CATEGORIES[def.category].to_string(), better.into(), jnd];
            row.extend(board.entries.iter().map(|e| cell(e.metrics.get(def.name).copied().flatten())));
            row
        })
        .collect();
    table(&head, &rows)
}

fn html(board: &Leaderboard) -> String {
    let list = |items: &[&str]| items.iter().map(|i| format!("<li>{}</li>", esc(i))).collect::<String>();
    let assessment = board
        .assessment
        .as_ref()
        .and_then(|a| serde_json::to_string_pretty(a).ok())
        .map_or_else(
            || "<p>No assessment file: UI/UX and features are N/A.</p>".to_string(),
            |t| format!("<pre>{}</pre>", esc(&t)),
        );
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>PulseBench Windows leaderboard</title>\
         <style>body{{font-family:'Segoe UI Variable Text','Segoe UI',sans-serif;margin:24px;color:#1a1a1a;background:#f3f3f3}}\
         table{{border-collapse:collapse;background:#fff;margin:8px 0 24px}}th,td{{border:1px solid #e5e5e5;padding:4px 8px;text-align:left}}\
         th{{background:#fbfbfb}}pre{{background:#fff;padding:12px;border:1px solid #e5e5e5;white-space:pre-wrap}}</style></head><body>\
         <h1>PulseBench Windows leaderboard</h1><p>{}</p><h2>Why small differences are ties</h2><p>{}</p>\
         <h2>Weightings</h2>{}<h2>Rank in each category (practical score)</h2>{}<h2>Raw metrics</h2>{}\
         <h2>Hand assessment</h2>{}<h2>Not measured</h2><ul>{}</ul><h2>Caveats</h2><ul>{}</ul></body></html>\n",
        esc(board.policy),
        esc(PRACTICAL_NOTE),
        weighting_table(board),
        category_table(board),
        metric_table(board),
        assessment,
        list(&board.not_measured),
        list(&board.caveats),
    )
}

/// The console table: weightings, then the winner of each category.
pub fn print_board(board: &Leaderboard) {
    println!("{:<4} {:<11} {:>8} {:>8} {:>8} {:>8}  gate", "rank", "contender", "desktop", "v4", "equal", "perf");
    for e in ordered(&board.entries, "desktop") {
        println!(
            "{:<4} {:<11} {:>8} {:>8} {:>8} {:>8}  {}",
            rank_cell(e, "desktop"),
            e.candidate,
            cell(e.totals["desktop"]),
            cell(e.totals["v4_policy"]),
            cell(e.totals["equal"]),
            cell(e.totals["performance"]),
            e.gate
        );
    }
    println!();
    for key in CATEGORIES {
        let rank_key = format!("cat:{key}");
        let mut firsts: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for e in &board.entries {
            if let Some(r) = e.ranks.get(&rank_key).copied().flatten() {
                firsts.entry(r).or_default().push(e.candidate);
            }
        }
        let line: Vec<String> = firsts.iter().map(|(r, names)| format!("{r}:{}", names.join("="))).collect();
        println!("{:<15} {}", key, if line.is_empty() { "N/A".to_string() } else { line.join("  ") });
    }
    println!("written: results/rank/leaderboard.json, .csv, .html");
}

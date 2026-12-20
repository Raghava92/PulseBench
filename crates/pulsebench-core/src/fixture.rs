//! The canonical, seeded, versioned fixture. Same seed and profile always
//! produce byte-identical records, on every platform.
//!
//! Changing anything that alters generated output requires bumping
//! `FIXTURE_SCHEMA_VERSION` and re-freezing `fixtures/manifest.json`.

use crate::digest::digest_json;
use crate::model::{DataRow, Note, Priority, Status, Task};
use crate::rng::SplitMix64;
use crate::search::{search_note_ids, search_row_ids};
use serde::{Deserialize, Serialize};

pub const FIXTURE_SCHEMA_VERSION: u32 = 1;
/// ASCII "PULSEB04".
pub const DEFAULT_SEED: u64 = 0x5055_4C53_4542_3034;
/// Milliseconds since the Unix epoch for 2026-01-01T00:00:00Z.
pub const EPOCH_MS: i64 = 1_767_225_600_000;
pub const LONG_NOTE_ID: &str = "n-0100";
pub const UNICODE_NOTE_ID: &str = "n-0002";
pub const LONG_NOTE_WORDS: usize = 5_000;

const NOTE_COUNT: usize = 100;
const TASK_COUNT: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// ~100 notes, 300 tasks, 1,000 rows.
    Normal,
    /// 10,000 rows and the 5,000-word note.
    Bench,
}

impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Bench => "bench",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "normal" => Some(Self::Normal),
            "bench" => Some(Self::Bench),
            _ => None,
        }
    }

    fn row_count(self) -> u32 {
        match self {
            Self::Normal => 1_000,
            Self::Bench => 10_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedSearch {
    pub query: String,
    pub note_ids: Vec<String>,
    pub row_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expected {
    pub notes_sha256: String,
    pub tasks_sha256: String,
    pub rows_sha256: String,
    pub searches: Vec<ExpectedSearch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixture {
    pub schema_version: u32,
    pub seed: u64,
    pub profile: String,
    pub notes: Vec<Note>,
    pub tasks: Vec<Task>,
    pub rows: Vec<DataRow>,
    pub expected: Expected,
}

const WORDS: &[&str] = &[
    "pulse", "latency", "frame", "budget", "render", "startup", "memory", "cache", "index",
    "query", "table", "column", "filter", "sort", "note", "task", "reminder", "workspace",
    "sidebar", "editor", "preview", "markdown", "theme", "density", "shortcut", "window",
    "layout", "offline", "storage", "digest", "recovery", "session", "scroll", "virtual", "row",
    "chart", "export", "import", "toast", "dialog", "focus", "keyboard", "touch", "android",
    "windows", "fluent", "mica", "native", "binary", "release", "profile", "trace", "sample",
    "median", "percentile", "warm", "cold", "idle", "peak", "thread", "batch", "update",
    "stream", "commit",
];
const FOLDERS: &[&str] = &["Inbox", "Projects", "Research", "Journal", "Reference"];
const TAGS: &[&str] = &["perf", "ui", "data", "ops", "idea", "todo"];
const CATEGORIES: &[&str] = &[
    "Hardware",
    "Software",
    "Services",
    "Support",
    "Licensing",
    "Training",
];
const REGIONS: &[&str] = &["North", "South", "East", "West", "Central"];
const QUERIES: &[&str] = &[
    "latency",
    "Budget",
    "frame budget",
    "north",
    "00042",
    "日本語",
    "zzz-nomatch",
];

const UNICODE_BODY: &str = "# Unicode and international text\n\n\
CJK: 日本語のテキスト、中文文本、한국어 텍스트。\n\n\
Emoji: 👩‍💻 🚀 🇮🇳 👍🏽 and a family 👨‍👩‍👧‍👦.\n\n\
RTL: مرحبا بالعالم and שלום עולם mixed with latin text.\n\n\
Complex script: नमस्ते दुनिया, தமிழ், ไทย.\n\n\
Combining marks: e\u{301} n\u{303} a\u{308}.\n\n\
- [ ] 検索 latency を確認\n- [x] Café déjà vu\n\n\
| 言語 | Sample |\n| --- | --- |\n| 日本語 | こんにちは |\n| العربية | مرحبا |\n\n\
A long line without breaks: pulse-latency-frame-budget-render-startup-memory-cache-index-query-table-column-filter-sort-note-task-reminder-workspace-sidebar-editor-preview-markdown-theme-density-shortcut-window-layout-offline-storage.\n";

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

fn words(rng: &mut SplitMix64, count: usize) -> String {
    let mut out = String::new();
    for i in 0..count {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(rng.pick(WORDS));
    }
    out
}

fn sentence(rng: &mut SplitMix64, count: usize) -> String {
    let mut text = capitalize(&words(rng, count));
    text.push('.');
    text
}

fn title(rng: &mut SplitMix64) -> String {
    (0..3)
        .map(|_| capitalize(rng.pick(WORDS)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn note_body(rng: &mut SplitMix64, id: &str, title: &str) -> String {
    let mut b = format!("# {title}\n\n");
    b.push_str(&format!("{} {}\n\n", sentence(rng, 12), sentence(rng, 10)));
    b.push_str("## Notes\n\n");
    b.push_str(&format!("- {}\n- {}\n  - {}\n\n", sentence(rng, 6), sentence(rng, 6), sentence(rng, 4)));
    b.push_str(&format!("1. {}\n2. {}\n\n", sentence(rng, 5), sentence(rng, 5)));
    b.push_str(&format!("- [ ] {}\n- [x] {}\n\n", sentence(rng, 4), sentence(rng, 4)));
    b.push_str("| Metric | Value |\n| --- | --- |\n");
    for _ in 0..2 {
        let metric = *rng.pick(WORDS);
        b.push_str(&format!("| {metric} | {} |\n", rng.below(1_000)));
    }
    b.push_str(&format!(
        "\n```rust\nfn main() {{\n    println!(\"{}\");\n}}\n```\n\n",
        rng.pick(WORDS)
    ));
    b.push_str(&format!("See [reference](https://example.invalid/{id}).\n"));
    b
}

fn long_note_body(rng: &mut SplitMix64, title: &str) -> String {
    const PARAGRAPH_WORDS: usize = 100;
    let mut b = format!("# {title}\n\n");
    for section in 0..(LONG_NOTE_WORDS / PARAGRAPH_WORDS) {
        if section % 5 == 0 {
            b.push_str(&format!("## Section {}\n\n", section / 5 + 1));
        }
        b.push_str(&sentence(rng, PARAGRAPH_WORDS));
        b.push_str("\n\n");
    }
    b
}

fn notes(rng: &mut SplitMix64, profile: Profile) -> Vec<Note> {
    (1..=NOTE_COUNT)
        .map(|n| {
            let id = format!("n-{n:04}");
            let mut note_title = title(rng);
            let folder = (*rng.pick(FOLDERS)).to_string();
            let tag_count = rng.below(3) as usize;
            let mut tags: Vec<String> = Vec::with_capacity(tag_count);
            for _ in 0..tag_count {
                let tag = (*rng.pick(TAGS)).to_string();
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            // Every note always consumes the ordinary body from the stream so
            // both profiles share the same records except the long note.
            let mut body = note_body(rng, &id, &note_title);
            if id == UNICODE_NOTE_ID {
                note_title = "Unicode Sampler".to_string();
                body = UNICODE_BODY.to_string();
            } else if id == LONG_NOTE_ID && profile == Profile::Bench {
                note_title = "Long Form Benchmark Note".to_string();
                let mut long_rng = SplitMix64::new(rng.next_u64());
                body = long_note_body(&mut long_rng, &note_title);
            }
            Note {
                id,
                title: note_title,
                folder,
                tags,
                body,
                archived: rng.below(20) == 0,
                updated_ms: EPOCH_MS + (n as i64) * 3_600_000,
            }
        })
        .collect()
}

fn tasks(rng: &mut SplitMix64) -> Vec<Task> {
    (1..=TASK_COUNT)
        .map(|n| {
            let due_day = rng.below(120) as i32;
            Task {
                id: format!("t-{n:04}"),
                title: sentence(rng, 4),
                priority: *rng.pick(&Priority::ALL),
                status: *rng.pick(&Status::ALL),
                due_day,
                reminder_day: (rng.below(4) == 0).then_some((due_day - 1).max(0)),
            }
        })
        .collect()
}

fn rows(rng: &mut SplitMix64, count: u32) -> Vec<DataRow> {
    (1..=count)
        .map(|id| DataRow {
            id,
            name: format!(
                "{} {} {id:05}",
                capitalize(rng.pick(WORDS)),
                capitalize(rng.pick(WORDS))
            ),
            category: (*rng.pick(CATEGORIES)).to_string(),
            region: (*rng.pick(REGIONS)).to_string(),
            amount_cents: rng.below(5_000_000) as i64,
            quantity: rng.below(500) as i32 + 1,
            score_milli: rng.below(100_000) as i32,
        })
        .collect()
}

/// Digests of the three record sets, in ascending id order.
pub fn digests(
    notes: &[Note],
    tasks: &[Task],
    rows: &[DataRow],
) -> Result<(String, String, String), serde_json::Error> {
    Ok((digest_json(notes)?, digest_json(tasks)?, digest_json(rows)?))
}

pub fn generate(profile: Profile, seed: u64) -> Result<Fixture, serde_json::Error> {
    // Independent streams per record kind: changing one kind's shape can
    // never shift another kind's content.
    let mut root = SplitMix64::new(seed);
    let mut note_rng = SplitMix64::new(root.next_u64());
    let mut task_rng = SplitMix64::new(root.next_u64());
    let mut row_rng = SplitMix64::new(root.next_u64());

    let notes = notes(&mut note_rng, profile);
    let tasks = tasks(&mut task_rng);
    let rows = rows(&mut row_rng, profile.row_count());

    let (notes_sha256, tasks_sha256, rows_sha256) = digests(&notes, &tasks, &rows)?;
    let searches = QUERIES
        .iter()
        .map(|query| ExpectedSearch {
            query: (*query).to_string(),
            note_ids: search_note_ids(&notes, query),
            row_ids: search_row_ids(&rows, query),
        })
        .collect();

    Ok(Fixture {
        schema_version: FIXTURE_SCHEMA_VERSION,
        seed,
        profile: profile.name().to_string(),
        notes,
        tasks,
        rows,
        expected: Expected {
            notes_sha256,
            tasks_sha256,
            rows_sha256,
            searches,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_for_same_seed() {
        let a = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let b = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        assert_eq!(a, b);
        let other = generate(Profile::Normal, DEFAULT_SEED + 1).unwrap();
        assert_ne!(a.expected.rows_sha256, other.expected.rows_sha256);
    }

    #[test]
    fn profile_scales_match_the_contract() {
        let normal = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        assert_eq!((normal.notes.len(), normal.tasks.len(), normal.rows.len()), (100, 300, 1_000));
        let bench = generate(Profile::Bench, DEFAULT_SEED).unwrap();
        assert_eq!(bench.rows.len(), 10_000);
        let long = bench.notes.iter().find(|n| n.id == LONG_NOTE_ID).unwrap();
        assert!(long.body.split_whitespace().count() >= LONG_NOTE_WORDS);
        // Tasks are identical across profiles.
        assert_eq!(normal.expected.tasks_sha256, bench.expected.tasks_sha256);
    }

    #[test]
    fn ids_are_canonical_and_ordered() {
        let f = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        assert_eq!(f.notes[0].id, "n-0001");
        assert_eq!(f.tasks[299].id, "t-0300");
        assert!(f.notes.windows(2).all(|w| w[0].id < w[1].id));
        assert!(f.rows.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn expected_searches_are_meaningful() {
        let f = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let by = |q: &str| f.expected.searches.iter().find(|s| s.query == q).unwrap();
        assert!(!by("latency").note_ids.is_empty());
        assert!(!by("north").row_ids.is_empty());
        assert_eq!(by("00042").row_ids, vec![42]);
        assert_eq!(by("日本語").note_ids, vec![UNICODE_NOTE_ID.to_string()]);
        assert!(by("zzz-nomatch").note_ids.is_empty() && by("zzz-nomatch").row_ids.is_empty());
    }

    #[test]
    fn survives_json_roundtrip() {
        let f = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let text = serde_json::to_string(&f).unwrap();
        let back: Fixture = serde_json::from_str(&text).unwrap();
        assert_eq!(f, back);
    }
}

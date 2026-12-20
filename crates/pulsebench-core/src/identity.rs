//! Per-contender identity. Every contender has its own id, data folder and
//! database so no two can overwrite each other.

use std::path::PathBuf;

/// Every contender in the competition.
pub const CANDIDATES: [&str; 8] = [
    "slint",
    "iced",
    "ferroui",
    "gpui",
    "nsh",
    "rustolonia",
    "egui",
    "cui",
];

/// Contenders available for individual validation while they work toward
/// the stage and measurement contract of the ranked board.
pub const JOINING: [&str; 8] = [
    "zgui", "freya", "floem", "dioxus", "rune", "awaui", "bui", "jalium",
];

pub const DATA_DIR_ENV: &str = "PULSEBENCH_DATA_DIR";
pub const DB_FILE: &str = "pulsebench.db";

pub fn is_candidate(name: &str) -> bool {
    CANDIDATES.contains(&name) || JOINING.contains(&name)
}

pub fn app_id(candidate: &str) -> String {
    format!("org.pulsebench.{candidate}")
}

/// The contender's private data folder. `PULSEBENCH_DATA_DIR` overrides it so
/// the hub can run against an isolated benchmark profile.
pub fn data_dir(candidate: &str) -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    default_data_dir(candidate)
}

pub fn default_data_dir(candidate: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(app_id(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_distinct_and_namespaced() {
        let ids: std::collections::BTreeSet<String> =
            CANDIDATES.iter().chain(&JOINING).map(|c| app_id(c)).collect();
        assert_eq!(ids.len(), CANDIDATES.len() + JOINING.len());
        assert!(ids.iter().all(|id| id.starts_with("org.pulsebench.")));    }
}

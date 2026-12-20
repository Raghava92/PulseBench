//! The same-stage rule, enforced. `stage-board.json` is the live record of
//! where every contender stands; `check` fails when one runs ahead.

use pulsebench_core::identity::CANDIDATES;
use serde::Deserialize;
use std::path::Path;

/// The board's file name, relative to the workspace root.
pub const BOARD_FILE: &str = "stage-board.json";
/// The final stage (daily use: tray and measured-defect fixes); the board
/// never goes past it.
pub const LAST_STAGE: i32 = 9;

/// One contender's position. Unknown JSON fields are rejected.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The contender id; must be one of `CANDIDATES`.
    pub id: String,
    /// Highest stage VERIFIED; -1 when none.
    pub verified_stage: i32,
    /// The stage this contender is being worked on now.
    pub working_stage: i32,
    /// The exact command and error that block this contender, if any.
    pub blocked: Option<String>,
}

/// The whole board. Unknown JSON fields are rejected.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    /// The one stage every unblocked contender is on.
    pub current_stage: i32,
    /// Exactly one entry per contender.
    pub contenders: Vec<Entry>,
}

/// Every way the board breaks the rule; empty when it holds.
pub fn violations(board: &Board) -> Vec<String> {
    let mut found = Vec::new();
    let stage = board.current_stage;
    if !(0..=LAST_STAGE).contains(&stage) {
        found.push(format!("current_stage {stage} is outside 0..={LAST_STAGE}"));
    }
    for candidate in CANDIDATES {
        let count = board.contenders.iter().filter(|e| e.id == candidate).count();
        if count != 1 {
            found.push(format!("{candidate}: listed {count} times, expected once"));
        }
    }
    for entry in &board.contenders {
        let id = &entry.id;
        if !CANDIDATES.contains(&id.as_str()) {
            found.push(format!("{id}: not a contender"));
        }
        if entry.verified_stage < -1 || entry.verified_stage > stage {
            found.push(format!(
                "{id}: verified_stage {} is beyond the current stage {stage}",
                entry.verified_stage
            ));
        }
        match &entry.blocked {
            Some(reason) if reason.trim().is_empty() => {
                found.push(format!("{id}: blocked without the command and error"));
            }
            Some(_) => {}
            None => {
                if entry.working_stage != stage {
                    found.push(format!(
                        "{id}: working on stage {} while the board is at stage {stage}",
                        entry.working_stage
                    ));
                }
                if entry.verified_stage < stage - 1 {
                    found.push(format!(
                        "{id}: stage {} is not VERIFIED, so the board cannot be at stage {stage}",
                        stage - 1
                    ));
                }
            }
        }
    }
    found
}

/// Reads the board under `root`. Fails when the file is missing or is not
/// exactly the board's JSON shape.
pub fn load(root: &Path) -> crate::Res<Board> {
    let path = root.join(BOARD_FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

/// Prints the board; an error means the same-stage rule is broken.
pub fn check(root: &Path) -> crate::Res<()> {
    let board = load(root)?;
    println!("stage board: current stage {}", board.current_stage);
    for entry in &board.contenders {
        let state = match &entry.blocked {
            Some(reason) => format!("BLOCKED: {reason}"),
            None if entry.verified_stage == board.current_stage => "VERIFIED".to_string(),
            None => "in progress".to_string(),
        };
        println!(
            "  {:<11} verified {:>2}  working {:>2}  {state}",
            entry.id, entry.verified_stage, entry.working_stage
        );
    }
    let problems = violations(&board);
    if problems.is_empty() {
        println!("same-stage rule: OK");
        return Ok(());
    }
    for problem in &problems {
        eprintln!("  violation: {problem}");
    }
    Err(format!("same-stage rule broken ({} violations)", problems.len()).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(stage: i32, edit: impl Fn(&mut Entry)) -> Board {
        Board {
            current_stage: stage,
            contenders: CANDIDATES
                .iter()
                .map(|id| {
                    let mut entry = Entry {
                        id: (*id).to_string(),
                        verified_stage: stage - 1,
                        working_stage: stage,
                        blocked: None,
                    };
                    edit(&mut entry);
                    entry
                })
                .collect(),
        }
    }

    #[test]
    fn everyone_on_the_current_stage_is_ok() {
        assert!(violations(&board(0, |_| {})).is_empty());
        assert!(violations(&board(3, |_| {})).is_empty());
    }

    #[test]
    fn a_contender_running_ahead_is_refused() {
        let b = board(1, |e| {
            if e.id == "slint" {
                e.working_stage = 2;
            }
        });
        assert_eq!(violations(&b).len(), 1);
    }

    #[test]
    fn the_board_cannot_advance_past_an_unverified_contender() {
        let b = board(2, |e| {
            if e.id == "cui" {
                e.verified_stage = 0;
            }
        });
        assert_eq!(violations(&b).len(), 1);
    }

    #[test]
    fn a_blocked_contender_with_a_reason_does_not_hold_the_rest() {
        let b = board(2, |e| {
            if e.id == "nsh" {
                e.verified_stage = -1;
                e.working_stage = 0;
                e.blocked = Some("cargo add nsh: crate not found".to_string());
            }
        });
        assert!(violations(&b).is_empty());
        let unexplained = board(2, |e| {
            if e.id == "nsh" {
                e.blocked = Some("  ".to_string());
            }
        });
        assert_eq!(violations(&unexplained).len(), 1);
    }

    #[test]
    fn missing_or_unknown_contenders_are_refused() {
        let mut b = board(0, |_| {});
        b.contenders.pop();
        assert_eq!(violations(&b).len(), 1);
        let renamed = board(0, |e| {
            if e.id == "egui" {
                e.id = "flutter".to_string();
            }
        });
        assert_eq!(violations(&renamed).len(), 2);
    }

    #[test]
    fn the_checked_in_board_holds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert!(violations(&load(&root).unwrap()).is_empty());
    }
}

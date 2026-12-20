//! pulsebench-hub: the one external controller that provisions, launches and
//! measures every contender. It never links a contender or a UI toolkit.

mod board;
#[cfg(windows)]
mod escape;
#[cfg(windows)]
mod material;
#[cfg(windows)]
mod persist;
mod rank;
mod rank_out;
#[cfg(windows)]
mod run;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod soak;
#[cfg(windows)]
mod states;
mod stats;
#[cfg(windows)]
mod uia;
#[cfg(windows)]
mod ux;
#[cfg(windows)]
mod views;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod resource_monitor;

use pulsebench_core::digest::sha256_hex;
use pulsebench_core::fixture::{generate, Profile, DEFAULT_SEED};
use pulsebench_core::identity::{app_id, is_candidate, CANDIDATES, DB_FILE, JOINING};
use pulsebench_core::Store;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "pulsebench-hub <command> [--candidate NAME] [--profile normal|bench] [--runs N] [--root DIR]
                   [--scenario s01|s05|s06|s07|s09|s11|s13|s20|s21|s22|esc] [--exe PATH]

Implemented:
  monitor DIR MS  Run the independent Windows resource sampler
  board      Print the stage board; fails when a contender is off the shared stage
  rank       Stage 7: Windows leaderboard from the newest raw reports (JSON, CSV, HTML)
  discover   Report the machine, toolchain and which contenders are built
  fixture    Generate and freeze the canonical fixtures under fixtures/
  seed       Seed a contender's isolated benchmark profile from the fixture
  reset      Delete that profile's database, then seed it again
  run        S01 (default): launch the release build repeatedly and measure startup
             S06: new note, rapid typing, coalesced autosave, kill, restart, verify
             S07: 253 task actions by keyboard, compare the exact task digest
             S05: search, open the first match, compare the preview's block count
             S09: sort, reverse and filter the Data Lab, wheel-scroll, memory plateau
             S11: the 25-step controls tour, compared step by step
  S13: Windows material, Mica off then on, checked against DWM
  esc: S19 item 4, the tour opens the dialog and a real Escape must close it
  S20: page switches and wheel scroll timed on screen (Desktop Duplication), idle cost, accessibility
  S21: 600-action soak; every action confirmed, memory and handle drift
  S22: CPU and memory while active, open but not used, and minimised to the taskbar

Not implemented yet (reported as such, never faked):
  provision build install trace analyze compare export uninstall-benchmark-only";

/// Every scenario `run --scenario` accepts.
const SCENARIOS: [&str; 11] = ["s01", "s05", "s06", "s07", "s09", "s11", "s13", "s20", "s21", "s22", "esc"];

pub struct Opts {
    pub root: PathBuf,
    pub candidate: Option<String>,
    pub profile: Profile,
    pub runs: usize,
    /// The contender's executable when it is not `target/release/
    /// pulsebench-<id>.exe`, for packaged apps that load files beside it.
    pub exe: Option<PathBuf>,
    /// Which scenario `run` performs: s01, s05, s06, s07, s09, s11 or s13.
    pub scenario: String,
}

impl Opts {
    fn parse(args: &[String]) -> Res<Self> {
        let mut opts = Opts {
            root: std::env::current_dir()?,
            candidate: None,
            profile: Profile::Normal,
            runs: 10,
            exe: None,
            scenario: "s01".to_string(),
        };
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let value = it
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))?;
            match flag.as_str() {
                "--root" => opts.root = PathBuf::from(value),
                "--candidate" => {
                    if !is_candidate(value) {
                        return Err(format!(
                            "unknown candidate {value:?}; expected one of {CANDIDATES:?} or {JOINING:?}"
                        )
                        .into());
                    }
                    opts.candidate = Some(value.clone());
                }
                "--profile" => {
                    opts.profile = Profile::parse(value)
                        .ok_or_else(|| format!("unknown profile {value:?}"))?;
                }
                "--exe" => {
                    let path = PathBuf::from(value);
                    if !path.is_file() {
                        return Err(format!("--exe {value:?} is not a file").into());
                    }
                    opts.exe = Some(path);
                }
                "--scenario" => {
                    let wanted = value.to_ascii_lowercase();
                    if !SCENARIOS.contains(&wanted.as_str()) {
                        return Err(format!("unknown scenario {value:?}; expected one of {SCENARIOS:?}").into());
                    }
                    opts.scenario = wanted;
                }
                "--runs" => {
                    opts.runs = value.parse().map_err(|_| format!("bad --runs {value:?}"))?;
                    if opts.runs == 0 || opts.runs > 1_000 {
                        return Err("--runs must be between 1 and 1000".into());
                    }
                }
                other => return Err(format!("unknown option {other:?}").into()),
            }
        }
        Ok(opts)
    }

    pub fn candidate(&self) -> Res<&str> {
        self.candidate
            .as_deref()
            .ok_or_else(|| "--candidate is required".into())
    }
}

/// The contender's isolated benchmark data folder; never its real user data.
pub fn profile_dir(root: &Path, candidate: &str) -> PathBuf {
    root.join("results").join("profiles").join(app_id(candidate))
}

/// `target/release/pulsebench-<id>.exe`, or, for a packaged app that needs
/// files beside it (NSH), `target/release/pulsebench-<id>/pulsebench-<id>.exe`.
pub fn exe_path(root: &Path, candidate: &str) -> PathBuf {
    let release = root.join("target").join("release");
    let name = format!("pulsebench-{candidate}{}", std::env::consts::EXE_SUFFIX);
    let packaged = release.join(format!("pulsebench-{candidate}")).join(&name);
    if packaged.is_file() {
        packaged
    } else {
        release.join(name)
    }
}

pub fn tool_version(tool: &str) -> String {
    std::process::Command::new(tool)
        .arg("-V")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_else(|| "NOT FOUND".to_string())
}

#[derive(Serialize)]
struct CandidateState {
    candidate: &'static str,
    app_id: String,
    release_exe: Option<u64>,
}

#[derive(Serialize)]
struct Discovery {
    os: &'static str,
    arch: &'static str,
    rustc: String,
    cargo: String,
    total_ram_bytes: Option<u64>,
    available_ram_bytes: Option<u64>,
    candidates: Vec<CandidateState>,
}

fn discover(opts: &Opts) -> Res<()> {
    #[cfg(windows)]
    let memory = win::physical_memory();
    #[cfg(not(windows))]
    let memory: Option<(u64, u64)> = None;
    let report = Discovery {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        rustc: tool_version("rustc"),
        cargo: tool_version("cargo"),
        total_ram_bytes: memory.map(|m| m.0),
        available_ram_bytes: memory.map(|m| m.1),
        candidates: CANDIDATES
            .iter()
            .map(|c| CandidateState {
                candidate: c,
                app_id: app_id(c),
                release_exe: std::fs::metadata(exe_path(&opts.root, c)).ok().map(|m| m.len()),
            })
            .collect(),
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[derive(Serialize)]
struct ManifestEntry {
    profile: &'static str,
    file: String,
    bytes: usize,
    file_sha256: String,
    notes: usize,
    tasks: usize,
    rows: usize,
    notes_sha256: String,
    tasks_sha256: String,
    rows_sha256: String,
}

#[derive(Serialize)]
struct Manifest {
    schema_version: u32,
    seed: u64,
    fixtures: Vec<ManifestEntry>,
}

fn freeze_fixtures(opts: &Opts) -> Res<()> {
    let dir = opts.root.join("fixtures");
    std::fs::create_dir_all(&dir)?;
    let mut fixtures = Vec::new();
    for profile in [Profile::Normal, Profile::Bench] {
        let fixture = generate(profile, DEFAULT_SEED)?;
        let bytes = serde_json::to_vec(&fixture)?;
        let file = format!(
            "pulsebench-fixture-v{}-{}.json",
            fixture.schema_version,
            profile.name()
        );
        std::fs::write(dir.join(&file), &bytes)?;
        fixtures.push(ManifestEntry {
            profile: profile.name(),
            file,
            bytes: bytes.len(),
            file_sha256: sha256_hex(&bytes),
            notes: fixture.notes.len(),
            tasks: fixture.tasks.len(),
            rows: fixture.rows.len(),
            notes_sha256: fixture.expected.notes_sha256,
            tasks_sha256: fixture.expected.tasks_sha256,
            rows_sha256: fixture.expected.rows_sha256,
        });
    }
    let manifest = Manifest {
        schema_version: pulsebench_core::fixture::FIXTURE_SCHEMA_VERSION,
        seed: DEFAULT_SEED,
        fixtures,
    };
    let text = serde_json::to_string_pretty(&manifest)?;
    std::fs::write(dir.join("manifest.json"), &text)?;
    println!("{text}");
    Ok(())
}

/// Deletes and re-seeds candidate's benchmark profile; used before every
/// scenario run that changes data.
pub fn reseed(opts: &Opts, candidate: &str) -> Res<()> {
    seed_candidate(opts, candidate, true)
}

fn seed(opts: &Opts, wipe: bool) -> Res<()> {
    seed_candidate(opts, opts.candidate()?, wipe)
}

fn seed_candidate(opts: &Opts, candidate: &str, wipe: bool) -> Res<()> {
    let dir = profile_dir(&opts.root, candidate);
    std::fs::create_dir_all(&dir)?;
    if wipe {
        // Only these three named files inside the benchmark profile folder.
        for name in [DB_FILE.to_string(), format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm")] {
            match std::fs::remove_file(dir.join(&name)) {
                Ok(()) => println!("removed {}", dir.join(&name).display()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    let fixture = generate(opts.profile, DEFAULT_SEED)?;
    let mut store = Store::open(&dir.join(DB_FILE))?;
    store.seed(&fixture)?;
    let digests = store.digests()?;
    let matches = digests.notes == fixture.expected.notes_sha256
        && digests.tasks == fixture.expected.tasks_sha256
        && digests.rows == fixture.expected.rows_sha256;
    println!(
        "seeded {} ({}) at {}: digests {}",
        app_id(candidate),
        opts.profile.name(),
        dir.display(),
        if matches { "MATCH" } else { "MISMATCH" }
    );
    if matches {
        Ok(())
    } else {
        Err("seeded database does not match the fixture digests".into())
    }
}

fn dispatch(command: &str, opts: &Opts) -> Res<ExitCode> {
    match command {
        "board" => board::check(&opts.root)?,
        "rank" => rank::rank(&opts.root)?,
        "discover" => discover(opts)?,
        "fixture" => freeze_fixtures(opts)?,
        "seed" => seed(opts, false)?,
        "reset" => seed(opts, true)?,
        "run" => {
            #[cfg(windows)]
            match opts.scenario.as_str() {
                "s06" => persist::persist(opts, "S06")?,
                "s07" => persist::persist(opts, "S07")?,
                "s05" => views::views(opts, "S05")?,
                "s09" => views::views(opts, "S09")?,
                "s11" => views::views(opts, "S11")?,
                "s13" => material::s13(opts)?,
                "s20" => ux::ux(opts)?,
                "s21" => soak::soak(opts)?,
                "s22" => states::states(opts)?,
                "esc" => escape::escape(opts)?,
                _ => run::startup(opts)?,
            }
            #[cfg(not(windows))]
            return Err("run is implemented for Windows only so far".into());
        }
        "provision" | "build" | "install" | "trace" | "analyze" | "compare"
        | "export" | "uninstall-benchmark-only" => {
            eprintln!("{command}: NOT IMPLEMENTED in this milestone");
            return Ok(ExitCode::from(2));
        }
        _ => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    #[cfg(windows)]
    if command == "monitor" {
        return match resource_monitor::run(rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("PulseBench monitor: {error}");
                ExitCode::FAILURE
            }
        };
    }
    match Opts::parse(rest).and_then(|opts| dispatch(command, &opts)) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

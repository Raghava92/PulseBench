//! Independent polling process for Windows resource evidence.

mod gpu;
mod process;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pulsebench_core::benchmark_clock;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};

use self::gpu::{GpuQuery, GpuSample};
use self::process::{Entry, Times};
use crate::win::{
    counts_for_handle, is_foreground, is_minimized, metrics_for_handle, visible_window, HandleCounts, ProcessMetrics,
};

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct Control {
    phase: String,
    root_pid: u32,
    created_filetime: u64,
    count_root: bool,
}

#[derive(Debug, Serialize)]
struct Sample {
    sequence: u64,
    qpc_ticks: i64,
    qpc_frequency: i64,
    elapsed_ms: f64,
    interval_ms: Option<f64>,
    missed_intervals: u128,
    collection_ms: f64,
    phase: String,
    root_pid: u32,
    system_cpu_percent: Option<f64>,
    available_physical_bytes: Option<u64>,
    system_commit_bytes: Option<u64>,
    snapshot_error: Option<String>,
    unreadable_pids: Vec<u32>,
    processes: Vec<ProcessSample>,
}

#[derive(Debug, Serialize)]
struct ProcessSample {
    pid: u32,
    parent_pid: u32,
    created_filetime: u64,
    exited_filetime: Option<u64>,
    image: String,
    threads: Option<u32>,
    time_user_100ns: u64,
    time_kernel_100ns: u64,
    cpu_percent: Option<f64>,
    memory: Option<ProcessMetrics>,
    handles: Option<HandleCounts>,
    io_read_bytes: Option<u64>,
    io_write_bytes: Option<u64>,
    window: Option<WindowSample>,
    gpu: Vec<GpuSample>,
}

#[derive(Debug, Serialize)]
struct WindowSample {
    visible_top_level: bool,
    foreground: Option<bool>,
    minimized: Option<bool>,
}

struct Tracked {
    parent: u32,
    image: String,
    handle: OwnedHandle,
    time: Times,
    last_sample: Option<i64>,
}

#[derive(Default)]
struct Tree {
    live: BTreeMap<u32, Tracked>,
    lifetimes: BTreeMap<u32, Times>,
}

impl Tree {
    fn discover(&mut self, control: &Control, entries: &[Entry]) -> Vec<u32> {
        let mut missing = Vec::new();
        if control.root_pid == 0 {
            return missing;
        }
        if !self.lifetimes.contains_key(&control.root_pid) {
            let Some(root) = entries.iter().find(|item| item.pid == control.root_pid) else {
                return vec![control.root_pid];
            };
            if let Some(tracked) = open_entry(root).filter(|item| item.time.created == control.created_filetime) {
                self.insert(root.pid, tracked);
            } else {
                return vec![control.root_pid];
            }
        }
        loop {
            let mut added = false;
            for item in entries {
                if item.pid == control.root_pid || self.live.contains_key(&item.pid) || missing.contains(&item.pid) {
                    continue;
                }
                let Some(parent) = self.lifetimes.get_mut(&item.parent) else { continue };
                if parent.exited.is_none() {
                    if let Some(tracked) = self.live.get(&item.parent) {
                        if let Some(current) = process::times(&tracked.handle) {
                            *parent = current;
                        }
                    }
                }
                let Some(child) = open_entry(item) else {
                    if parent.exited.is_none() { missing.push(item.pid); }
                    continue;
                };
                let birth = child.time.created;
                if birth < parent.created || parent.exited.is_some_and(|exit| birth > exit)
                    || self.lifetimes.get(&item.pid).is_some_and(|old| old.created == birth) {
                    continue;
                }
                self.insert(item.pid, child);
                added = true;
            }
            if !added { break; }
        }
        missing
    }

    fn insert(&mut self, pid: u32, tracked: Tracked) {
        self.lifetimes.insert(pid, tracked.time);
        self.live.insert(pid, tracked);
    }

    fn sample(&mut self, input: Sampling<'_>, mut gpu: BTreeMap<u32, Vec<GpuSample>>) -> Vec<ProcessSample> {
        let mut samples = Vec::new();
        let lifetimes = &mut self.lifetimes;
        self.live.retain(|&pid, item| {
            let Some(now) = process::times(&item.handle) else {
                return true;
            };
            lifetimes.insert(pid, now);
            let previous = item.time;
            let last_sample = item.last_sample.replace(input.tick);
            item.time = now;
            if input.control.count_root || pid != input.control.root_pid {
                samples.push(process_sample(pid, item, previous, last_sample, &input, gpu.remove(&pid)));
            }
            now.exited.is_none()
        });
        samples
    }
}

fn open_entry(entry: &Entry) -> Option<Tracked> {
    let handle = process::open(entry.pid)?;
    let time = process::times(&handle)?;
    Some(Tracked { parent: entry.parent, image: entry.name.clone(), handle, time, last_sample: None })
}

struct Sampling<'a> {
    control: &'a Control,
    entries: &'a [Entry],
    tick: i64,
    frequency: i64,
    cores: u32,
}

fn process_sample(
    pid: u32,
    process: &Tracked,
    previous: Times,
    last_sample: Option<i64>,
    input: &Sampling<'_>,
    gpu: Option<Vec<GpuSample>>,
) -> ProcessSample {
    let now = process.time;
    let active = now.exited.is_none();
    let raw = process.handle.as_raw_handle();
    let io = process::io_bytes(&process.handle);
    let cpu = last_sample.and_then(|last| {
        let interval = input.tick - last;
        (active && interval > 0 && input.cores != 0).then(|| {
            let delta = (now.kernel + now.user).saturating_sub(previous.kernel + previous.user);
            100.0 * (delta as f64 / 10_000_000.0) / (interval as f64 / input.frequency as f64) / f64::from(input.cores)
        })
    });
    ProcessSample {
        pid,
        parent_pid: process.parent,
        created_filetime: now.created,
        exited_filetime: now.exited,
        image: process.image.clone(),
        threads: active.then(|| input.entries.iter().find(|item| item.pid == pid).map(|item| item.threads)).flatten(),
        time_user_100ns: now.user,
        time_kernel_100ns: now.kernel,
        cpu_percent: cpu,
        memory: active.then(|| metrics_for_handle(raw)).flatten(),
        handles: active.then(|| counts_for_handle(raw)).flatten(),
        io_read_bytes: io.map(|io| io.0),
        io_write_bytes: io.map(|io| io.1),
        window: (active && process.image.to_ascii_lowercase().starts_with("pulsebench-")).then(|| {
            let window = visible_window(pid);
            WindowSample {
                visible_top_level: window.is_some(),
                foreground: window.map(is_foreground),
                minimized: window.map(is_minimized),
            }
        }),
        gpu: if active { gpu.unwrap_or_default() } else { Vec::new() },
    }
}

fn system_memory() -> Option<(u64, u64)> {
    // SAFETY: PERFORMANCE_INFORMATION is a C structure of scalar fields.
    let mut data: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    let bytes = std::mem::size_of_val(&data) as u32;
    data.cb = bytes;
    // SAFETY: data is live and cb matches the size of the out-parameter.
    let ok = unsafe { K32GetPerformanceInfo(&mut data, bytes) };
    (ok != 0).then(|| ((data.PhysicalAvailable * data.PageSize) as u64, (data.CommitTotal * data.PageSize) as u64))
}

#[derive(Default)]
struct History {
    qpc: Option<i64>,
    cpu: Option<(u64, u64)>,
}

struct Monitor {
    start: Instant,
    interval: Duration,
    frequency: i64,
    cores: u32,
    control: Control,
    tree: Tree,
    gpu: Option<GpuQuery>,
    history: History,
}

impl Monitor {
    fn sample(&mut self, sequence: u64) -> io::Result<Sample> {
        let start = Instant::now();
        let tick = benchmark_clock::ticks().ok_or_else(|| io::Error::other("performance counter unavailable"))?;
        let elapsed_ms = start.duration_since(self.start).as_secs_f64() * 1000.0;
        let interval_ms = self.history.qpc.replace(tick).map(|last| (tick - last) as f64 * 1000.0 / self.frequency as f64);
        let system = process::system_cpu();
        let cpu = self.history.cpu.zip(system).and_then(|(old, new)| {
            let total = new.1.checked_sub(old.1)?;
            let idle = new.0.checked_sub(old.0)?;
            (total != 0 && idle <= total).then(|| 100.0 * (total - idle) as f64 / total as f64)
        });
        self.history.cpu = system;
        let memory = system_memory();
        let (entries, snapshot_error) = match process::snapshot() {
            Ok(entries) => (entries, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        let unreadable_pids = self.tree.discover(&self.control, &entries);
        let gpu = self.gpu.as_ref().map(GpuQuery::sample).unwrap_or_default();
        let processes = self.tree.sample(Sampling {
            control: &self.control, entries: &entries, tick, frequency: self.frequency, cores: self.cores,
        }, gpu);
        Ok(Sample {
            sequence,
            qpc_ticks: tick,
            qpc_frequency: self.frequency,
            elapsed_ms,
            interval_ms,
            missed_intervals: interval_ms.map_or(0, |ms| {
                ((ms + self.interval.as_secs_f64() * 500.0) / (self.interval.as_secs_f64() * 1000.0)) as u128
            }).saturating_sub(1),
            collection_ms: start.elapsed().as_secs_f64() * 1000.0,
            phase: self.control.phase.clone(),
            root_pid: self.control.root_pid,
            system_cpu_percent: cpu,
            available_physical_bytes: memory.map(|m| m.0),
            system_commit_bytes: memory.map(|m| m.1),
            snapshot_error,
            unreadable_pids,
            processes,
        })
    }
}

fn control_from(path: &Path) -> io::Result<Option<Control>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [directory, interval] = args else { return Err("usage: pulsebench-hub monitor DIR MS".into()) };
    let interval = interval.parse::<u64>()?;
    if !(100..=1000).contains(&interval) {
        return Err("sampling interval must be 100–1000 ms".into());
    }
    let directory = PathBuf::from(directory);
    let mut output = BufWriter::new(File::options().create_new(true).write(true).open(directory.join("resource-samples.jsonl"))?);
    let control = directory.join("control.json");
    let stop = directory.join("stop");
    let mut monitor = Monitor {
        start: Instant::now(),
        interval: Duration::from_millis(interval),
        frequency: benchmark_clock::frequency().ok_or("performance counter frequency unavailable")?,
        cores: process::logical_processors(),
        control: Control { phase: "baseline".to_owned(), ..Control::default() },
        tree: Tree::default(),
        gpu: GpuQuery::open(),
        history: History::default(),
    };
    let mut sequence = 0;
    loop {
        let start = Instant::now();
        if let Some(next) = control_from(&control)? {
            monitor.control = next;
        }
        serde_json::to_writer(&mut output, &monitor.sample(sequence)?)?;
        output.write_all(b"\n")?;
        if sequence % 4 == 0 || monitor.control.root_pid == 0 {
            output.flush()?;
        }
        if sequence == 0 {
            fs::write(directory.join("ready"), b"ready")?;
        }
        if stop.exists() {
            break;
        }
        sequence += 1;
        std::thread::sleep(monitor.interval.saturating_sub(start.elapsed()));
    }
    output.flush()?;
    Ok(())
}

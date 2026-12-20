//! PulseBench Workbench, Rustolonia contender (Avalonia through a NativeAOT
//! host). Presentation only: every behaviour lives in
//! `pulsebench_core::Workbench`.
//!
//! The host is a .NET NativeAOT binary: its size and memory are part of this
//! contender's footprint and are measured, not excluded.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod fluent;
mod layers;
mod rows;
mod ui;
mod winui;

/// .NET GC settings for a desktop app that holds little managed data. The
/// NativeAOT runtime reads `DOTNET_*` variables when the host starts, so they
/// must be set before `load_from_env`. Values are hexadecimal, as the runtime
/// parses them. A value already set outside (for an experiment) is kept.
///
/// - `GCgen0size` 0x400000 (4 MiB): the default gen0 budget follows the CPU
///   cache size (often 8 to 32 MiB), and that much garbage stays resident
///   between collections; gen0 collections of a UI heap take well under 1 ms.
/// - `gcConcurrent` 0: no background GC thread and its reserved memory; a
///   heap this small finishes a blocking gen2 faster than a frame.
/// - `GCConserveMemory` 5: compacts gen2 instead of letting it fragment.
const GC_SETTINGS: [(&str, &str); 3] = [
    ("DOTNET_GCgen0size", "400000"),
    ("DOTNET_gcConcurrent", "0"),
    ("DOTNET_GCConserveMemory", "5"),
];

fn main() -> rustolonia::Result<()> {
    for (name, value) in GC_SETTINGS {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
        }
    }
    rustolonia::App::load_from_env()?.run(ui::build)
}

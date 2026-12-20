# PulseBench

**One app, sixteen UI toolkits, measured the same way.**

PulseBench builds the same Windows 11 desktop app, *PulseBench Workbench*, in 16 native UI toolkits. It then measures each build from the outside, the way Task Manager sees it: launch time, memory, CPU, GPU, smoothness and responsiveness.

- **Full results:** [PulseBench Final Report (.docx)](docs/PulseBench_Final_Report.docx)
- **Ready-to-run builds:** [latest release](../../releases/latest)

---

## Quick start

**Windows (PowerShell 7)**

```powershell
./build.ps1          # build all 16 contenders and the hub
./test.ps1           # unit tests, hub scenarios, benchmark, heavy use
```

**macOS / Linux (bash)**

```bash
./build.sh           # build the hub and the Rust contenders
./test.sh            # unit tests
```

- Each compiler's own log shows while building (for example cargo's `Building [==>  ] 120/430`).
- Press Ctrl+C at any time to stop a build or test run.
- Reports are written to `results/bench/<run-id>/report.md` and `report.html`.
- Measure on an idle machine. The benchmark refuses to start while a build or heavy load is running.

### Build or test one thing at a time

Every contender and every test can run on its own. Names: `awaui bui cui dioxus egui ferroui floem freya gpui hub iced jalium nsh rune rustolonia slint zgui`.

| Goal | Windows | macOS / Linux |
|---|---|---|
| Build one or more contenders | `./build.ps1 -Only iced,slint` | `./build.sh iced slint` |
| Build, then zip binaries for a release | `./build.ps1 -Zip` | |
| Unit tests only | `./test.ps1 -Suite Unit` | `./test.sh` |
| Unit tests of selected crates | | `./test.sh core hub` |
| Hub scenarios only | `./test.ps1 -Suite Hub` | |
| One hub scenario | `./test.ps1 -Suite Hub -Scenario s13` | |
| Benchmark only | `./test.ps1 -Suite Bench` | |
| One benchmark test | `./test.ps1 -Suite Bench -Test Launch` | |
| Heavy use only | `./test.ps1 -Suite Heavy` | |
| Any suite for selected contenders | `./test.ps1 -Suite Bench -Framework iced,slint` | |
| Merge earlier runs into one report | `./test.ps1 -Merge <run-id>,<run-id>` | |

- **Benchmark tests (`-Test`):** `Launch`, `Use`, `Minimise`, `Renderer`, or `All` (the default).
- **Hub scenarios (`-Scenario`):** `s01` startup, `s05` search, `s06` persistence, `s07` tasks, `s09` Data Lab, `s11` controls tour, `s13` window material, `esc` dialog Escape, `s20` screen timing, `s21` soak, `s22` idle states.
- **Hub, Bench and Heavy are Windows-only.** They read Windows processes, windows and GPU counters.

### Requirements

- [PowerShell 7](https://github.com/PowerShell/PowerShell) on Windows, or bash on macOS and Linux
- [Rust](https://rustup.rs). The pinned toolchain in `rust-toolchain.toml` installs itself.
- [.NET 11 SDK](https://dotnet.microsoft.com), for AwAUI and Jalium (Windows only)
- [NSH CLI](https://nsh.dev), for the NSH contender

---

## The Workbench app

Every contender implements the same feature set on the same shared Rust core (`crates/pulsebench-core`).

| Area | What it does |
|---|---|
| Notes | Searchable notes with a Markdown editor and live preview |
| Tasks | Filter, prioritise, schedule and complete tasks |
| Data Lab | Sort, filter and scroll 10,000 rows |
| Settings | Light/dark theme, density, font scale, animations, tray |
| Controls | A Fluent controls gallery |
| Window | Mica, Mica Alt, Acrylic or solid backdrop; system tray icon |

## Contenders

| Toolkit | Language | Version | Graphics in use | Backdrop scope |
|---|---|---|---|---|
| [AwAUI](https://github.com/AwAUI/AwAUI) | C# | 0.2.26 | Direct3D 11 | Whole window |
| [BUI](https://github.com/ppmpreetham/BUI) | Rust | 0.6.0 | Direct3D 11 | Title bar |
| [CUI](https://github.com/Inokinoki/cui-rs) | Rust | 0.1.3 | OpenGL | Whole window |
| [Dioxus](https://github.com/DioxusLabs/dioxus) | Rust | 0.7.3 | WebView2 | Title bar |
| [egui](https://github.com/emilk/egui) | Rust | 0.38.1 | Direct3D 12 / OpenGL | Whole window |
| [FerroUI](https://crates.io/crates/ferroui) | Rust | 0.6.0 | Direct3D 11 | Whole window |
| [Floem](https://github.com/lapce/floem) | Rust | 0.2.0 | Direct3D 12 | Title bar |
| [Freya](https://github.com/marc2332/freya) | Rust | 0.4.3 | OpenGL | Title bar |
| [GPUI](https://github.com/zed-industries/zed) ([GPUI Kit](https://github.com/longbridge/gpui-kit)) | Rust | git pin | Direct3D 11 | Whole window |
| [Iced](https://github.com/iced-rs/iced) | Rust | 0.14.0 | CPU (tiny-skia) | Whole window |
| [Jalium.UI](https://github.com/VeryJokerJal/Jalium.UI) | C# | 26.11.2 | Direct3D 12 | Whole window |
| [NSH](https://github.com/longbridge/nsh) | Rust | 0.10.1 | Direct3D 11 | Whole window |
| [Rune](https://github.com/anomalyco/rune) | Rust | git pin | Direct3D 12 | Whole window |
| [Rustolonia](https://github.com/Devolutions/rustolonia) | Rust | 12.2.4 | CPU (tiny-skia) | Whole window |
| [Slint](https://github.com/slint-ui/slint) | Rust | 1.19.0 | CPU (software) | Whole window |
| [zgui](https://crates.io/crates/zgui) | Rust | 0.1.0 | Direct3D 12 / OpenGL | Title bar |

- **Graphics in use:** the graphics API each build actually loaded, read from its process modules.
- **Title-bar backdrop:** the toolkit's renderer draws an opaque client area, so Mica shows only in the title bar.

## What is measured

| Group | Measurements |
|---|---|
| Launch | Window shown, ready and still, first run with an empty data folder |
| Idle | CPU, private memory, private commit, GPU memory |
| Use | Scroll smoothness (frame gap, stalls, blank frames), typing, page and theme switch |
| Heavy use | 3 minutes of scripted work: CPU, GPU and memory average and peak, UI-thread latency |
| Background | Minimised to taskbar and to tray; memory kept one minute after heavy use |
| Correctness | Hub scenarios: persistence, task digests, search, Data Lab, controls tour, material, soak |

Methods:
- Memory is read for the whole process tree.
- Frames are timed from the composed screen.
- Nothing comes from the app's own markers.
- Values the harness could not read are reported as *not measured*.

## Repository layout

```text
apps/          one folder per contender
crates/        shared Rust crates: core, FFI, Fluent tokens, window material, tray, hub
fixtures/      canonical data every contender loads
assets/        Fluent System Icons (MIT)
third_party/   patched upstream crates (cui-sys, gpui_platform_windows), see PULSEBENCH_PATCH.md
tools/         benchmark probe (Probe.cs) and hand-observed notes
docs/          the final report
build.ps1/.sh  build script (Windows / macOS and Linux)
test.ps1/.sh   test and benchmark script (Windows / macOS and Linux)
```

## Known limitations

- **Floem:** the window appears very early, but its content fills in late and loading looks buggy, so its launch times flatter it.
- **Title-bar-only backdrop:** BUI, Dioxus, Floem, Freya and zgui show Mica in the title bar only.
- **Fixed renderer:** Iced and Slint choose their renderer at start.
- **Platform:** results are for Windows 11. Other platforms build but are not measured.

## License

- [MIT](LICENSE), except `apps/bui` and its executable, which are GPL-3.0-or-later because BUI is.
- Vendored crates and icons keep their own licenses; [LICENSE](LICENSE) lists them.

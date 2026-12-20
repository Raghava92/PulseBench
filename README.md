# PulseBench

**16 cross-platform desktop UI frameworks. One application. Direct comparison.**

PulseBench compares 16 desktop UI frameworks by building the same application, **PulseBench Workbench**, with each one. The goal is to find fast, lightweight and easy-to-use frameworks for everything from small utilities to large desktop applications. Tests measure startup speed, RAM, CPU, GPU, scrolling, responsiveness, background usage and UI quality on Windows 11.

[Full benchmark report (PDF)](docs/PulseBench_Final_Report.pdf) · [Executable releases](../../releases)

## Why PulseBench Workbench?

A simple demo cannot show how a framework performs in a real desktop application. Workbench combines searchable notes, Markdown editing and live preview, task management, a sortable 10,000-row data list, Fluent controls, themes, window effects and system tray support.

All 16 applications use the same Rust core and test data to compare everyday interaction, large-list rendering, background resource usage and heavier workloads under similar conditions.

## Test environment and method

Windows 11 · Intel Core i5 (8th generation) · 8 GB RAM · NVIDIA GeForce MX150 (2 GB) · 60 Hz at 125% scaling · Release builds.

- **Scripted tests:** 10 warm launches, first run with an empty data folder, scrolling, typing, page and theme changes, three minutes of heavy use, background resource usage and correctness scenarios. Process-tree counters and composed-screen changes are measured externally.
- **Task Manager tests:** all 16 applications launched together, left idle, minimized to the taskbar and tray, then reopened.
- **Hands-on tests:** startup, responsiveness, controls, appearance and ease of use.

## Contenders

| Toolkit | Language | Version | Graphics backend | Backdrop scope |
|---|---|---|---|---|
| [AwAUI](https://github.com/AwAUI/AwAUI) | C# | 0.2.26 | Direct3D 11 | Whole window |
| [BUI](https://github.com/ppmpreetham/BUI) | Rust | 0.6.0 | Direct3D 11 | Title bar |
| [CUI](https://docs.rs/cui-rs/latest/cui/) | Rust and C | 0.1.3 | OpenGL | Whole window |
| [Dioxus](https://github.com/DioxusLabs/dioxus) | Rust | 0.7.3 | WebView2 | Title bar |
| [egui](https://github.com/emilk/egui) | Rust | 0.38.1 | Direct3D 12 / OpenGL | Whole window |
| [FerroUI](https://github.com/wieslawsoltes/FerroUI) | Rust | 0.6.0 | Direct3D 11 | Whole window |
| [Floem](https://github.com/lapce/floem) | Rust | 0.2.0 | Direct3D 12 | Title bar |
| [Freya](https://github.com/freya-rs/freya) | Rust | 0.4.3 | OpenGL | Title bar |
| [GPUI](https://gpui.rs/) ([GPUI Kit](https://github.com/longbridge/gpui-kit)) | Rust | git pin | Direct3D 11 | Whole window |
| [Iced](https://github.com/iced-rs/iced) | Rust | 0.14.0 | CPU (tiny-skia) | Whole window |
| [Jalium.UI](https://github.com/VeryJokerJal/Jalium.UI) | C# | 26.11.2 | Direct3D 12 | Whole window |
| [NSH](https://nsh.dev/) | Rust | 0.10.1 | Direct3D 11 | Whole window |
| [Rune](https://github.com/anomalyco/rune) | Rust | git pin | Direct3D 12 | Whole window |
| [Rustolonia](https://docs.rs/crate/rustolonia/latest) | Rust and .NET | 12.2.4 | CPU (tiny-skia) | Whole window |
| [Slint](https://slint.dev/) | Rust | 1.19.0 | CPU (software) | Whole window |
| [zgui](https://crates.io/crates/zgui) | Rust | 0.1.0 | Direct3D 12 / OpenGL | Title bar |

- **Graphics backend:** reported configuration and graphics modules loaded by each build.
- **Title-bar backdrop:** the toolkit's renderer draws an opaque client area, so Mica shows only in the title bar.

## Results

Executable sizes, Task Manager memory readings and scripted test results. Lower values are better.

| Framework | EXE (MB) | Launch RAM (MB) | Tray idle RAM (MB) | Warm ready (ms) | Heavy CPU avg (%) | Heavy RAM avg (MB) | Heavy UI p95 (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Iced | 14 | 14.2 | 0.1 | 456.0 | 3.9 | 16.1 | 25.7 |
| Rustolonia | 3.9 | 32.2 | 0.2 | 488.8 | 3.9 | 73.0 | 0.2 |
| NSH | 25 | 32.1 | 1.0 | 786.3 | 1.7 | 55.4 | 0.2 |
| GPUI | 30 | 20.4 | 0.9 | 737.6 | 1.8 | 35.5 | 0.8 |
| egui | 16 | 131.4 | 1.3 | 964.8 | 2.8 | 125.4 | 14.3 |
| AwAUI | 20 | 37.3 | 0.8 | 812.3 | 0.9 | 106.9 | 0.5 |
| Rune | 45 | 90.9 | 1.0 | 241.2 | 7.9 | 159.1 | 13.2 |
| FerroUI | 52 | 56.4 | 1.2 | 744.0 | 2.0 | 107.9 | 0.8 |
| Slint | 19 | 27.1 | 0.9 | 440.7 | 3.2 | 11.6 | 3.0 |
| BUI | 9.5 | 33.6 | 0.4 | 401.5 | 0.2 | 42.7 | 0.1 |
| CUI | 2.6 | 17.1 | 0.6 | 504.3 | 15.2 | 25.5 | 14.4 |
| Jalium.UI | 54 | 71.0 | 0.6 | 947.5 | 3.4 | 199.2 | 14.9 |
| Floem | 18 | 129.9 | 0.5 | 408.9 | 1.6 | 138.8 | 9.9 |
| Freya | 26 | 24.8 | 1.2 | 640.7 | 1.5 | 25.3 | 2.4 |
| Dioxus | 6.7 | 88.3 | 15.2 | 980.4 | 8.6 | 213.4 | 0.6 |
| zgui | 31 | 135.6 | 1.5 | 4,820.5 | 1.8 | 177.5 | 10.7 |

Launch and tray idle RAM are Task Manager readings (tray idle after 10+ minutes). Windows can reduce RAM usage without freeing all allocated memory. Warm ready measures when the app is ready to use; p95 is the 95th percentile. EXE sizes exclude separate dependencies.

### Best results by performance metric

| Measurement | Best recorded result |
|---|---|
| Smallest executable | CUI — 2.6 MB |
| Lowest launch RAM | Iced — 14.2 MB |
| Lowest settled tray RAM | Iced — 0.1 MB |
| Fastest warm readiness | Rune — 241.2 ms |
| Fastest first run | Iced — 300 ms |
| Lowest idle and tray commit | Slint — 12.0 MB and 11.9 MB |
| Lowest heavy-use RAM | Slint — 11.6 MB |
| Lowest heavy-use CPU | AwAUI — 0.9% average |
| Lowest heavy-use CPU peak | Freya — 3.6% |
| Lowest heavy UI-thread latency | NSH and Rustolonia — 0.2 ms p95 |
| Lowest heavy peak and post-heavy commit | Slint — 14.1 MB and 13.7 MB |
| Shortest scroll visual-change gap | zgui — 18.2 ms p95 |
| Fastest first scroll response | NSH — 11 ms |
| Lowest scroll CPU | Freya — 1.3% |
| Lowest scroll UI-thread latency | FerroUI and Dioxus — 0.3 ms p95 |
| Highest scroll update rate | Jalium.UI — 32.7 updates/s |
| Lowest typing CPU | AwAUI — 0.1% |
| Fastest page switch | CUI — 19.5 ms |
| Fastest theme switch | AwAUI — 38 ms |

Scripted workload comparisons include builds with recorded scroll updates. Scroll update rates are not display FPS.

## Overall rankings and tiers

The rankings reflect overall hands-on experience.

| Rank | Framework | Tier |
|---:|---|---|
| 1 | Iced | Leading |
| 2 | Rustolonia | Leading |
| 3 | NSH | Excellent |
| 4 | GPUI | Excellent |
| 5 | egui | Excellent |
| 6 | AwAUI | Excellent |
| 7 | Rune | Great |
| 8 | FerroUI | Great |
| 9 | Slint | Great |
| 10 | BUI | Great |
| 11 | CUI and Jalium.UI | Conditional |
| 12 | Floem, Freya and Dioxus | Conditional |
| 13 | zgui | Conditional |

### UI, UX and control rankings

Rankings consider the range and quality of controls, consistency with Fluent design principles, typography, layout, visual feedback, interaction smoothness, accessibility features, customization and ease of development. They reflect hands-on assessment rather than a formal accessibility audit.

1. GPUI and NSH
2. Rustolonia and egui
3. Rune
4. FerroUI
5. AwAUI and Jalium.UI
6. Slint
7. Iced
8. CUI and BUI
9. Floem, Freya and Dioxus
10. zgui

## Framework recommendations by application type

Priority 1 is the first choice; lower priorities are alternatives.

| Application type | Priority 1 | Priority 2 | Priority 3 | Priority 4 |
|---|---|---|---|---|
| Tiny utilities, tray tools, launchers and installers | Iced | Slint | — | — |
| File managers | GPUI | NSH | Iced | Rustolonia |
| Backup, sync and system utilities | Iced | Rustolonia | NSH | — |
| Notes, calendars, email and productivity | Rustolonia | Iced | GPUI | — |
| IDEs, editors, terminals, Git and database tools | GPUI | NSH | Rustolonia | egui |
| Enterprise suites, CRM, ERP, inventory and complex forms | Rustolonia | AwAUI | FerroUI | — |
| Docker, Kubernetes, infrastructure and network clients | Iced | Rustolonia | GPUI | — |
| Data visualization, CAD, scientific and engine tools | egui | GPUI | Slint | — |
| Embedded interfaces and industrial HMI | Slint | — | — | — |
| Custom GPU interfaces and animation | Rune | GPUI | — | — |
| Web and native hybrid applications | Dioxus | Native shell with WebView2 on Windows | — | — |

## Conclusions

- **Iced:** Best overall for lightweight desktop apps, with fast startup and low memory use. Advanced controls and polished custom designs require more development effort.
- **Rustolonia:** A leading choice alongside Iced, especially for feature-rich desktop apps. Avalonia provides a broad control set and flexible styling. Rust and .NET integration adds deployment complexity.
- **NSH:** Excellent controls, smooth scrolling, fast input response and low CPU use under load. Startup readiness is slower than Iced and Rustolonia in the tested builds.
- **GPUI:** Excellent for editors, file managers, IDEs and complex multi-panel interfaces. Custom application controls may require additional development.
- **egui:** Great for interactive tools, engineering interfaces and visualizations. Its immediate-mode approach and higher measured memory use may be less suitable for lightweight background apps.
- **AwAUI:** Excellent CPU efficiency, fast interactions and a broad control library. Its young ecosystem and long-term production maturity remain considerations.
- **Rune:** Promising for custom GPU-rendered interfaces, animation and fast warm startup. Higher active memory use and a developing ecosystem are trade-offs.
- **FerroUI:** Strong Fluent-style design and controls for Windows applications. Its executable and active memory footprint are relatively large.
- **Slint:** Excellent memory efficiency, particularly for small utilities, embedded interfaces and resource-constrained devices. Complex desktop workflows may require custom controls and integration.
- **BUI:** Lightweight executable and promising resource efficiency. Its smaller ecosystem and control selection limit its appeal for complex applications.
- **CUI:** Smallest executable and fast page switching. Native C dependencies reduce memory-safety guarantees, and heavy-use CPU consumption is high.
- **Jalium.UI:** Rich Windows-style controls and strong scroll update rates. Higher startup and heavy-use memory make it less suitable for resource-constrained apps.
- **Floem:** Offers a reactive UI architecture, but the tested build showed noticeable lag, loading glitches and relatively high active memory use. It needs further improvement before it can be recommended for general desktop applications.
- **Freya:** Low CPU use during scrolling and heavy workloads. Recurring background CPU activity and a developing control ecosystem are trade-offs.
- **Dioxus:** Useful for teams familiar with web development and hybrid interfaces. WebView2 adds browser-process overhead, and the tested build retains more memory during idle and heavy use.
- **zgui:** Offers immediate-mode UI for graphical tools, but slow startup, high active memory use and limited general-purpose controls make it difficult to recommend at present.

Floem and zgui are not recommended for new general-purpose desktop projects at this stage. Both need further development or improvements in their tested implementations before reconsideration.

Iced and Rustolonia are the leading general-purpose choices. NSH and GPUI stand out for rich, responsive interfaces, while egui and AwAUI offer strong options for interactive tools and CPU-efficient applications. The best choice depends on the workload, required controls and deployment needs.

Results describe the tested Windows builds, not every possible implementation. Performance on macOS, Linux and much larger workloads has not been established by these tests.

## Quick start

Requirements: [Rust](https://rust-lang.org/), [PowerShell 7](https://learn.microsoft.com/en-us/powershell/) on Windows or Bash on macOS and Linux, [.NET 11 SDK](https://dotnet.microsoft.com/en-us/) for Windows .NET contenders, and the [NSH CLI](https://nsh.dev/docs/installation/) for NSH. The Rust version is pinned in `rust-toolchain.toml`.

| Action | Windows (PowerShell 7) | macOS and Linux (Bash) |
|---|---|---|
| Build all supported apps | `./build.ps1` | `./build.sh` |
| Run all supported tests | `./test.ps1` | `./test.sh` |
| Build selected apps | `./build.ps1 -Only iced,slint` | `./build.sh iced slint` |
| Package binaries | `./build.ps1 -Zip` | — |
| Unit tests | `./test.ps1 -Suite Unit` | `./test.sh` |
| Unit tests for selected crates | — | `./test.sh core hub` |
| Hub scenarios | `./test.ps1 -Suite Hub` | — |
| One hub scenario | `./test.ps1 -Suite Hub -Scenario s13` | — |
| Benchmark | `./test.ps1 -Suite Bench` | — |
| One benchmark test | `./test.ps1 -Suite Bench -Test Launch` | — |
| Heavy workload | `./test.ps1 -Suite Heavy` | — |
| Benchmark selected frameworks | `./test.ps1 -Suite Bench -Framework iced,slint` | — |
| Merge benchmark runs | `./test.ps1 -Merge <run-id>,<run-id>` | — |

- **Framework IDs:** `awaui bui cui dioxus egui ferroui floem freya gpui hub iced jalium nsh rune rustolonia slint zgui`.
- **Benchmark tests:** `Launch`, `Use`, `Minimise`, `Renderer`, `All`.
- **Hub scenarios:** `s01` startup, `s05` search, `s06` persistence, `s07` tasks, `s09` Data Lab, `s11` controls, `s13` window material, `esc` dialog Escape, `s20` screen timing, `s21` soak, `s22` idle states.

Hub, Bench and Heavy require Windows. Run benchmarks on an idle machine. Reports are generated in `results/bench/<run-id>/report.md` and `report.html`.

## License

[MIT](LICENSE), except BUI's implementation and executable, which are GPL-3.0-or-later. Vendored components retain their respective licenses.

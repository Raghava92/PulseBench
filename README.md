# PulseBench

**16 desktop UI frameworks for cross-platform application development. One real-world application.**

PulseBench is an open-source project that builds the same desktop application with 16 UI frameworks to compare startup, resource usage, responsiveness, rendering and UI quality. Its goal is to help developers choose the right foundation for everything from small utilities to complex desktop applications.

![PulseBench benchmark highlights: Iced first run 300 ms; NSH first scroll response 11 ms; Slint average heavy RAM 11.6 MB; AwAUI average heavy CPU 0.9%](assets/visuals/01-overview.svg)

[Full benchmark report (PDF)](docs/PulseBench_Final_Report.pdf) · [Download executables](../../releases)

**Overall picks:** Iced and Rustolonia. GPUI and NSH lead the UI, UX and control rankings.

## The benchmark application

PulseBench Workbench combines searchable notes, Markdown editing and live preview, task management, a sortable 10,000-row data list, Fluent controls, themes, window effects and system tray support. Unlike a simple demo, it tests everyday interactions, data-heavy views and background behavior using the same Rust core and test data.

<details>
<summary>View Workbench screenshots</summary>

![Earlier Workbench builds: NSH notes and controls, AwAUI tasks and egui settings](assets/visuals/09-workbench-ui-showcase.png)

Selected original captures from earlier builds.

</details>

## Test environment and method

Windows 11 · Intel Core i5 (8th generation) · 8 GB RAM · NVIDIA GeForce MX150 (2 GB) · 60 Hz at 125% scaling · Release builds.

- **Scripted tests:** 10 warm launches, first run with an empty data folder, scrolling, typing, page and theme changes, three minutes of heavy use, background measurements and correctness tests.
- **Task Manager tests:** all 16 applications launched together, left idle, minimized to the taskbar and tray, then restored.
- **Hands-on tests:** startup, responsiveness, controls, appearance and ease of development.

Scripted measurements use process-tree counters and composed-screen changes.

## Contenders (16)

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

## Benchmark results

### Resource efficiency

![Resource efficiency map: heavy-use CPU and RAM, with bubble area representing executable size](assets/visuals/02-resource-efficiency-map.svg)

### Performance comparison

![Performance fingerprint: all 16 frameworks compared across executable size, launch RAM, tray RAM, warm startup, heavy CPU, heavy RAM and UI-thread latency](assets/visuals/03-performance-fingerprint.svg)

Lower values generally indicate lower resource usage or latency. Warm ready measures the time until content is ready and still; p95 is the 95th percentile. Each heatmap column is ranked separately.

<details>
<summary>Executable size and launch memory</summary>

![Executable size and launch RAM of all 16 frameworks](assets/visuals/04-size-and-launch.svg)

EXE sizes exclude separate dependencies.

</details>

<details>
<summary>CPU and memory during heavy use</summary>

![Average CPU and memory usage during three minutes of scripted work](assets/visuals/05-heavy-use.svg)

</details>

<details>
<summary>Memory lifecycle — launch, idle, taskbar, tray and restore</summary>

![Memory across ten Task Manager test states for all 16 frameworks](assets/visuals/06-memory-lifecycle.svg)

Task Manager measures resident memory; Windows can trim the working set without freeing all committed memory.

</details>

<details>
<summary>Scrolling and UI responsiveness</summary>

![First scroll response, scroll UI-thread latency, page switch and theme switch](assets/visuals/07-responsiveness.svg)

Scroll update rates are not display FPS. Scripted workload comparisons include builds with recorded scroll updates.

</details>

<details>
<summary>Additional benchmark leaders</summary>

| Measurement | Best recorded result |
|---|---|
| Lowest idle and tray commit | Slint — 12.0 MB and 11.9 MB |
| Lowest heavy-use CPU peak | Freya — 3.6% |
| Lowest heavy peak and post-heavy commit | Slint — 14.1 MB and 13.7 MB |
| Shortest scroll visual-change gap | zgui — 18.2 ms p95 |
| Lowest scroll CPU | Freya — 1.3% |
| Lowest scroll UI-thread latency | FerroUI and Dioxus — 0.3 ms p95 |
| Highest scroll update rate | Jalium.UI — 32.7 updates/s |
| Lowest typing CPU | AwAUI — 0.1% |
| Fastest page switch | CUI — 19.5 ms |
| Fastest theme switch | AwAUI — 38 ms |

</details>

## Overall rankings and tiers

The rankings reflect overall hands-on experience.

![Overall framework tiers: Leading, Excellent, Great and Conditional](assets/visuals/08-framework-tiers.svg)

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

![Framework selection matrix with four recommendation priorities for each application type](assets/visuals/10-framework-selection.svg)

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
- **zgui:** A developing GUI framework with a retained GPU renderer. Slow startup and high active memory use in the tested build make it difficult to recommend for general desktop applications at present.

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

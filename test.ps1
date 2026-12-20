#Requires -Version 7
<#
.SYNOPSIS
    Runs every PulseBench test: unit tests, the hub scenarios and the external benchmark.

.DESCRIPTION
    Phases (-Suite):
      Unit   cargo test of the shared crates and the hub (all platforms).
      Hub    pulsebench-hub scenarios per contender (startup, persistence, tasks, search, Data Lab,
             controls tour, material, Escape, screen timing, soak, idle states), then its leaderboard.
      Bench  the external benchmark (launch, idle, scrolling, typing, page and theme switch,
             minimise, tray, renderer), measured from outside the app like Task Manager.
      Heavy  three minutes of heavy use per contender, then one minute after.
      All    every phase above, in that order (default).

    Hub, Bench and Heavy measure Windows processes, windows and GPU counters, so they run on Windows
    only; on macOS and Linux the script runs Unit and says what it skipped. Build first: ./build.ps1

    Output: results/bench/<run-id>/report.md and report.html, plus CSV and JSON per contender;
    hub results under results/raw and results/rank.

.EXAMPLE
    ./test.ps1
.EXAMPLE
    ./test.ps1 -Suite Bench -Framework iced,slint
.EXAMPLE
    ./test.ps1 -Suite Bench -Merge 20261217-212138,20261217-222157
#>
param(
    [ValidateSet('All', 'Unit', 'Hub', 'Bench', 'Heavy')][string]$Suite = 'All',
    [string[]]$Framework = @('iced', 'rustolonia', 'slint', 'egui', 'gpui', 'nsh', 'ferroui', 'cui',
        'dioxus', 'floem', 'freya', 'zgui', 'rune', 'awaui', 'bui', 'jalium'),
    # Hub scenarios run per contender (see pulsebench-hub's usage).
    [string[]]$Scenario = @('s01', 's06', 's07', 's05', 's09', 's11', 's13', 'esc', 's20', 's21', 's22'),
    [ValidateSet('Observe', 'Manual')][string]$Mode = 'Observe',
    # Benchmark tests inside the Bench phase.
    [ValidateSet('All', 'Launch', 'Use', 'Minimise', 'Renderer')][string]$Test = 'All',
    [ValidateRange(30, 1800)][int]$HeavySeconds = 180,
    [ValidateRange(3, 50)][int]$Trials = 10,
    [ValidateRange(100, 2000)][int]$SampleMs = 250,
    [ValidateRange(10, 3600)][int]$ManualSeconds = 120,
    [switch]$AllowBusy,
    # Run ids under results/bench to combine into one report, measuring nothing; a later run wins per app.
    [string[]]$Merge = @()
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
# pwsh -File passes "a,b,c" as one string, not an array.
$Framework = @($Framework | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$Scenario = @($Scenario | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$Merge = @($Merge | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$root = $PSScriptRoot
$runId = Get-Date -Format 'yyyyMMdd-HHmmss'
$runDir = Join-Path $root 'results' 'bench' $runId
$hubExe = Join-Path $root 'target' 'release' ("pulsebench-hub" + $(if ($IsWindows) { '.exe' } else { '' }))
$phaseResults = [Collections.Generic.List[object]]::new()

# Runs a program on this console, not through a pipe, so its live output shows; returns its exit code.
function Invoke-Native([string]$exe, [string[]]$arguments) {
    Write-Host "> $exe $($arguments -join ' ')" -ForegroundColor DarkGray
    $process = Start-Process -FilePath $exe -ArgumentList $arguments -WorkingDirectory $root -NoNewWindow -PassThru
    $null = $process.Handle  # cached now, so ExitCode is readable after exit
    try {
        # Short waits keep Ctrl+C responsive; the compiler gets the same Ctrl+C from the console.
        while (!$process.WaitForExit(250)) { }
    } finally {
        # Ctrl+C or an error stopped the script: end the compiler and its children too.
        if (!$process.HasExited) { $process.Kill($true) }
    }
    return $process.ExitCode
}

function Add-Phase([string]$phase, [string]$result, [TimeSpan]$took) {
    $phaseResults.Add([pscustomobject]@{ Phase = $phase; Result = $result; Minutes = [math]::Round($took.TotalMinutes, 1) })
}

function Invoke-UnitTests {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Write-Host "`n=== unit tests ===" -ForegroundColor Cyan
    $code = Invoke-Native 'cargo' @('test', '-j', '2', '-p', 'pulsebench-core', '-p', 'pulsebench-fluent',
        '-p', 'pulsebench-material', '-p', 'pulsebench-hub')
    Add-Phase 'unit tests' $(if ($code -eq 0) { 'OK' } else { "FAILED (exit $code)" }) $clock.Elapsed
}

function Invoke-HubScenarios {
    if (!(Test-Path -LiteralPath $hubExe)) { throw "No hub build. Build it first: ./build.ps1 -Only hub" }
    foreach ($app in $Framework) {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $failed = [Collections.Generic.List[string]]::new()
        $n = 0
        foreach ($s in $Scenario) {
            $n++
            Write-Host "`n=== hub $app $s ($n/$($Scenario.Count)) ===" -ForegroundColor Cyan
            $code = Invoke-Native $hubExe @('run', '--candidate', $app, '--scenario', $s, '--root', $root)
            if ($code -ne 0) { $failed.Add($s) }
        }
        $result = if ($failed.Count -eq 0) { 'OK' } else { "FAILED: $($failed -join ', ')" }
        Add-Phase "hub $app" $result $clock.Elapsed
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Write-Host "`n=== hub leaderboard ===" -ForegroundColor Cyan
    $code = Invoke-Native $hubExe @('rank', '--root', $root)
    Add-Phase 'hub rank' $(if ($code -eq 0) { 'OK' } else { "FAILED (exit $code)" }) $clock.Elapsed
}

# ---------------------------------------------------------------------------------------------------
# External benchmark (Windows). Nothing is taken from the app's own markers. Launch time is read from
# the screen (process start -> window -> first content -> settled). Memory is read from the kernel for
# the whole process tree (private working set = Task Manager's Memory column, private commit = what the
# app really holds, also when minimised). GPU memory and engine use come from the same PDH counters
# Task Manager uses. Scrolling, typing and page switches are timed from the composed screen, so frame
# drops, stalls and blank flashes are counted as a person would see them. UI-thread latency is the
# round trip of WM_NULL to the window during heavy use.
# ---------------------------------------------------------------------------------------------------

# Virtual keys used by the scripted session.
$VK = @{ D = 0x44; N = 0x4E; J = 0x4A; Digit = 0x30; Space = 0x20 }

function Get-Exe([string]$app) {
    $paths = @(
        (Join-Path $root "target\release\pulsebench-$app.exe"),
        (Join-Path $root "target\release\pulsebench-$app\pulsebench-$app.exe"),
        (Join-Path $root "apps\$app\target\release\pulsebench-$app.exe")
    )
    foreach ($p in $paths) { if (Test-Path -LiteralPath $p -PathType Leaf) { return $p } }
    throw "No release build of $app. Build it first: ./build.ps1 -Only $app"
}

function Assert-QuietMachine {
    $others = @(Get-Process -Name 'pulsebench-*' -ErrorAction SilentlyContinue | Where-Object Name -ne 'pulsebench-hub')
    if ($others) {
        throw "Close these first (one app at a time): $(($others | ForEach-Object { "$($_.Name)#$($_.Id)" }) -join ', ')"
    }
    $builds = @(Get-Process -Name 'cargo', 'rustc', 'link', 'dotnet', 'ilc' -ErrorAction SilentlyContinue)
    if ($builds -and !$AllowBusy) { throw 'A build is running (cargo/rustc/dotnet). Measure on an idle PC, or pass -AllowBusy.' }
    $load = (Get-Counter '\Processor(_Total)\% Processor Time' -SampleInterval 1 -MaxSamples 3).CounterSamples |
        Measure-Object -Property CookedValue -Average
    if ($load.Average -gt 15 -and !$AllowBusy) {
        throw ("Machine is busy ({0:N0}% CPU). Close other programs, or pass -AllowBusy." -f $load.Average)
    }
}

function New-StartInfo([string]$app, [string]$tray) {
    $info = [Diagnostics.ProcessStartInfo]::new((Get-Exe $app))
    $info.WorkingDirectory = Split-Path -Parent $info.FileName
    $info.UseShellExecute = $false
    $info.Environment['PULSEBENCH_DATA_DIR'] = Join-Path $runDir "data\$app"
    $info.Environment['PULSEBENCH_TRAY'] = $tray
    $info
}

function Stop-Contender([int]$procId, [IntPtr]$hwnd) {
    $proc = Get-Process -Id $procId -ErrorAction SilentlyContinue
    if (!$proc) { return 'exited' }
    if ($hwnd -ne [IntPtr]::Zero) { [PulseBench.Win]::Close($hwnd) }
    if ($proc.WaitForExit(5000)) { return 'closed' }
    $proc.Kill($true)
    $proc.WaitForExit(5000) | Out-Null
    'killed'
}

function Get-Pct([double[]]$values, [double]$p) {
    $v = @($values | Where-Object { ![double]::IsNaN($_) } | Sort-Object)
    if ($v.Count -eq 0) { return [double]::NaN }
    $v[[Math]::Min($v.Count - 1, [int][Math]::Floor($p / 100 * $v.Count))]
}

function Get-Avg([double[]]$values) {
    $v = @($values | Where-Object { ![double]::IsNaN($_) })
    if ($v.Count -eq 0) { return [double]::NaN }
    ($v | Measure-Object -Average).Average
}

function Start-Ready([string]$app, [string]$tray) {
    $r = [PulseBench.Launcher]::Run((New-StartInfo $app $tray), 30000)
    if ([double]::IsNaN($r.ReadyMs)) {
        Stop-Contender $r.Pid ([PulseBench.Win]::MainWindow($r.Pid)) | Out-Null
        throw "$app was not ready within 30 s: $($r.Stage)."
    }
    $r
}

# Launch: one first run (creates and seeds the database) and $Trials warm runs.
function Measure-Launch([string]$app, [string]$dir) {
    $rows = for ($i = 0; $i -le $Trials; $i++) {
        $r = Start-Ready $app 'off'
        $how = Stop-Contender $r.Pid ([PulseBench.Win]::MainWindow($r.Pid))
        [pscustomobject]@{
            Trial = $i; Kind = if ($i -eq 0) { 'first' } else { 'warm' }
            WindowMs = [Math]::Round($r.WindowMs, 1); PaintMs = [Math]::Round($r.PaintMs, 1)
            ReadyMs = [Math]::Round($r.ReadyMs, 1); PrivateWsMb = [Math]::Round($r.PrivateWsMb, 1)
            CommitMb = [Math]::Round($r.CommitMb, 1); Closed = $how
        }
        Write-Host ("  launch {0,2}: window {1,6:N0} ms  content {2,6:N0} ms  ready {3,6:N0} ms" -f $i, $r.WindowMs, $r.PaintMs, $r.ReadyMs)
        Start-Sleep -Milliseconds 2000
    }
    $rows | Export-Csv -LiteralPath (Join-Path $dir 'launch.csv')
    $rows
}

function Invoke-Idle($mon, [string]$phase, [int]$seconds) {
    $mon.PingWindow = $false
    $mon.Phase = $phase
    Start-Sleep -Seconds $seconds
}

function Get-PacingRow([string]$phase, $p) {
    $gaps = [double[]]$p.Gaps.ToArray()
    [pscustomobject]@{
        Phase = $phase; Updates = $p.Updates
        UpdatesPerS = [Math]::Round($p.Updates / [Math]::Max(0.001, $p.DurationS), 1)
        FirstResponseMs = [Math]::Round($p.FirstResponseMs, 1)
        GapP50Ms = [Math]::Round((Get-Pct $gaps 50), 1); GapP95Ms = [Math]::Round((Get-Pct $gaps 95), 1)
        GapMaxMs = [Math]::Round((Get-Pct $gaps 100), 1)
        Stalls = @($gaps | Where-Object { $_ -gt 100 }).Count; BlankFrames = $p.Blank
    }
}

function Invoke-Paced($mon, [IntPtr]$hwnd, [string]$phase, [scriptblock]$step, [double]$stepMs, [double]$seconds) {
    $mon.Phase = $phase
    $mon.PingWindow = $true
    $action = [Action]$step
    Get-PacingRow $phase ([PulseBench.Pacing]::Watch($hwnd, $action, $stepMs, $seconds))
}

function Invoke-Page($mon, [IntPtr]$hwnd, [int]$page) {
    [PulseBench.Win]::Key($VK.Digit + $page, $true, $false)
    Start-Sleep -Milliseconds 600
}

# Scrolling: Data Lab (10,000 rows) steady and flung, then the notes list.
function Invoke-Scrolling($mon, [IntPtr]$hwnd) {
    Invoke-Page $mon $hwnd 3
    [PulseBench.Win]::Point($hwnd, 0.6, 0.6)
    Invoke-Paced $mon $hwnd 'scroll-data' { [PulseBench.Win]::Wheel(-120) } 16 8
    Invoke-Paced $mon $hwnd 'scroll-fling' { [PulseBench.Win]::Wheel(-720) } 8 4
    Invoke-Paced $mon $hwnd 'scroll-back' { [PulseBench.Win]::Wheel(360) } 8 4
    Invoke-Page $mon $hwnd 1
    [PulseBench.Win]::Point($hwnd, 0.12, 0.5)
    Invoke-Paced $mon $hwnd 'scroll-notes' { [PulseBench.Win]::Wheel(-120) } 16 5
}

function Invoke-Typing($mon, [IntPtr]$hwnd) {
    Invoke-Page $mon $hwnd 1
    [PulseBench.Win]::Key($VK.N, $true, $false)
    Start-Sleep -Milliseconds 400
    $script:typed = 0
    $type = {
        $script:typed++
        $letter = if ($script:typed % 7 -eq 0) { $VK.Space } else { 0x41 + ($script:typed % 26) }
        [PulseBench.Win]::Key([byte]$letter, $false, $false)
    }
    Invoke-Paced $mon $hwnd 'typing' $type 30 9
}

# Page switches and theme changes, each timed until the window is still for 150 ms.
function Invoke-Switching($mon, [IntPtr]$hwnd) {
    $mon.Phase = 'navigate'
    $mon.PingWindow = $true
    $rows = foreach ($round in 1..4) {
        foreach ($page in 1..5) {
            $press = [Action] { [PulseBench.Win]::Key([byte]($VK.Digit + $page), $true, $false) }
            $t = [PulseBench.Pacing]::Settle($hwnd, $press, 150, 3000)
            [pscustomobject]@{
                Action = "page$page"; Round = $round; FirstMs = [Math]::Round($t[0], 1); SettledMs = [Math]::Round($t[1], 1)
            }
        }
    }
    $mon.Phase = 'theme'
    $rows += foreach ($round in 1..4) {
        $t = [PulseBench.Pacing]::Settle($hwnd, [Action] { [PulseBench.Win]::Key([byte]$VK.D, $true, $false) }, 150, 3000)
        [pscustomobject]@{ Action = 'theme'; Round = $round; FirstMs = [Math]::Round($t[0], 1); SettledMs = [Math]::Round($t[1], 1) }
    }
    $rows
}

# Screenshots of the Notes and Controls pages in both themes, for comparing text rendering.
function Save-Shots([IntPtr]$hwnd, [string]$dir) {
    foreach ($theme in 'a', 'b') {
        foreach ($page in 1, 5) {
            [PulseBench.Win]::Key([byte]($VK.Digit + $page), $true, $false)
            Start-Sleep -Milliseconds 700
            [PulseBench.Pacing]::Snapshot($hwnd, (Join-Path $dir "shot-theme$theme-page$page.bmp"))
        }
        [PulseBench.Win]::Key([byte]$VK.D, $true, $false)
        Start-Sleep -Milliseconds 700
    }
}

function Measure-Use([string]$app, [string]$dir) {
    $r = Start-Ready $app 'off'
    $hwnd = [PulseBench.Win]::MainWindow($r.Pid)
    $mon = [PulseBench.Monitor]::new($r.Pid, $SampleMs)
    $mon.Window = $hwnd
    $mon.Start()
    $pacing = @(); $actions = @()
    try {
        [PulseBench.Win]::Front($hwnd)
        Invoke-Idle $mon 'idle' 15
        [PulseBench.Native]::ShowWindow($hwnd, 3) | Out-Null
        Invoke-Idle $mon 'idle-maximised' 10
        [PulseBench.Win]::Front($hwnd)
        $pacing += Invoke-Scrolling $mon $hwnd
        $pacing += Invoke-Typing $mon $hwnd
        $actions = @(Invoke-Switching $mon $hwnd)
        Invoke-Idle $mon 'after-use' 15
        [PulseBench.Native]::ShowWindow($hwnd, 9) | Out-Null
        Save-Shots $hwnd $dir
        [PulseBench.Native]::ShowWindow($hwnd, 6) | Out-Null
        Invoke-Idle $mon 'minimised-taskbar' 20
    } finally {
        $samples = $mon.Stop()
        Stop-Contender $r.Pid $hwnd | Out-Null
    }
    $pacing | Export-Csv -LiteralPath (Join-Path $dir 'pacing.csv')
    $actions | Export-Csv -LiteralPath (Join-Path $dir 'actions.csv')
    [pscustomobject]@{ Samples = $samples; Pacing = $pacing; Actions = $actions }
}

$VKH = @{ S = 0x53; R = 0x52; D = 0x44; N = 0x4E; J = 0x4A; T = 0x54; P = 0x50; L = 0x4C; E = 0x45; F = 0x46; Enter = 0x0D }

function Send-Key([byte]$vk, [bool]$ctrl = $true, [bool]$shift = $false) {
    [PulseBench.Win]::Key($vk, $ctrl, $shift)
    Start-Sleep -Milliseconds 60
}

# One round of everything a heavy user does, on every page, through the shared keyboard shortcuts.
function Invoke-HeavyRound([IntPtr]$hwnd, [int]$round) {
    Invoke-Page $null $hwnd 3
    [PulseBench.Win]::Point($hwnd, 0.6, 0.6)
    foreach ($i in 1..25) { [PulseBench.Win]::Wheel(-720); Start-Sleep -Milliseconds 16 }
    Send-Key $VKH.S $true $true
    foreach ($i in 1..25) { [PulseBench.Win]::Wheel(360); Start-Sleep -Milliseconds 16 }
    Send-Key $VKH.R $true $true
    Send-Key $VKH.D $true $true
    Invoke-Page $null $hwnd 1
    Send-Key $VKH.N
    Start-Sleep -Milliseconds 200
    foreach ($i in 1..40) {
        $letter = if ($i % 7 -eq 0) { $VK.Space } else { 0x41 + (($i + $round) % 26) }
        [PulseBench.Win]::Key([byte]$letter, $false, $false)
        Start-Sleep -Milliseconds 25
    }
    [PulseBench.Win]::Point($hwnd, 0.12, 0.5)
    foreach ($i in 1..20) { [PulseBench.Win]::Wheel(-240); Start-Sleep -Milliseconds 16 }
    Invoke-Page $null $hwnd 2
    foreach ($k in $VKH.J, $VKH.T, $VKH.P, $VKH.L, $VKH.E, $VKH.J, $VKH.Enter) { Send-Key $k }
    Send-Key $VKH.F $true $true
    Invoke-Page $null $hwnd 4
    Send-Key $VKH.D
    Invoke-Page $null $hwnd 5
    [PulseBench.Win]::Point($hwnd, 0.6, 0.6)
    foreach ($i in 1..15) { [PulseBench.Win]::Wheel(-240); Start-Sleep -Milliseconds 16 }
    foreach ($i in 1..15) { [PulseBench.Win]::Wheel(240); Start-Sleep -Milliseconds 16 }
}

# Heavy use for HeavySeconds, maximised, sampled once a second as Task Manager does, then 60 s left alone.
function Measure-Heavy([string]$app, [string]$dir) {
    $r = Start-Ready $app 'off'
    $hwnd = [PulseBench.Win]::MainWindow($r.Pid)
    $mon = [PulseBench.Monitor]::new($r.Pid, 1000)
    $mon.Window = $hwnd
    $mon.PingWindow = $true
    $rounds = 0
    try {
        [PulseBench.Win]::Front($hwnd)
        [PulseBench.Native]::ShowWindow($hwnd, 3) | Out-Null
        Start-Sleep -Seconds 2
        $mon.Phase = 'heavy'
        $mon.Start()
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while ($clock.Elapsed.TotalSeconds -lt $HeavySeconds) {
            if (!(Get-Process -Id $r.Pid -ErrorAction SilentlyContinue)) { throw "$app exited during heavy use (round $rounds)." }
            [PulseBench.Win]::Front($hwnd)
            $rounds++
            Invoke-HeavyRound $hwnd $rounds
        }
        $mon.Phase = 'heavy-after'
        Start-Sleep -Seconds 60
    } finally {
        $samples = $mon.Stop()
        Stop-Contender $r.Pid $hwnd | Out-Null
    }
    Write-Host ("  heavy: {0} rounds in {1} s" -f $rounds, $HeavySeconds)
    [pscustomobject]@{ Samples = $samples; Rounds = $rounds }
}

# Task Manager's columns over the heavy phase, and what is still held a minute after it.
function Get-HeavyStats($samples) {
    $h = @($samples | Where-Object Phase -eq 'heavy')
    $a = @($samples | Where-Object Phase -eq 'heavy-after')
    if ($h.Count -eq 0) { return $null }
    $gpuMem = @($h | ForEach-Object { $_.GpuDedicatedMb + $_.GpuSharedMb })
    [pscustomobject]@{
        CpuAvg = Get-Avg ($h.TaskCpuPercent); CpuPeak = Get-Pct ($h.TaskCpuPercent) 100
        MemoryAvgMb = Get-Avg ($h.PrivateWsMb); MemoryPeakMb = Get-Pct ($h.PrivateWsMb) 100
        GpuAvg = Get-Avg ($h.GpuPercent); GpuPeak = Get-Pct ($h.GpuPercent) 100
        GpuMemoryPeakMb = Get-Pct $gpuMem 100; CommitPeakMb = Get-Pct ($h.CommitMb) 100
        UiP95Ms = Get-Pct ($h.UiLatencyMs) 95
        ThreadsPeak = Get-Pct ($h.Threads) 100; HandlesPeak = Get-Pct ($h.Handles) 100
        CpuSeconds = if ($h.Count -gt 1) { $h[-1].CpuSeconds - $h[0].CpuSeconds } else { [double]::NaN }
        AfterMemoryMb = if ($a.Count) { Get-Pct ($a.PrivateWsMb) 50 } else { [double]::NaN }
        AfterCommitMb = if ($a.Count) { Get-Pct ($a.CommitMb) 50 } else { [double]::NaN }
    }
}

# Graphics modules that identify the API, the backend and whose driver does the work. A driver module
# (nvwgf2umx, igd10iumd64, ...) loaded means a hardware adapter was opened; none means software or WARP.
$RendererModules = [ordered]@{
    'd3d11.dll' = 'Direct3D 11'; 'd3d12.dll' = 'Direct3D 12'; 'dxgi.dll' = 'DXGI'; 'dcomp.dll' = 'DirectComposition'
    'd2d1.dll' = 'Direct2D'; 'dwrite.dll' = 'DirectWrite'; 'vulkan-1.dll' = 'Vulkan'; 'opengl32.dll' = 'OpenGL'
    'libegl.dll' = 'ANGLE (EGL)'; 'libglesv2.dll' = 'ANGLE (GLES)'; 'libskiasharp.dll' = 'Skia (SkiaSharp)'
    'd3d10warp.dll' = 'WARP software rasteriser'; 'embeddedbrowserwebview.dll' = 'WebView2'
    'nvwgf2umx.dll' = 'NVIDIA D3D driver'; 'nvoglv64.dll' = 'NVIDIA OpenGL driver'; 'nvgpucomp64.dll' = 'NVIDIA shader compiler'
    'igd10iumd64.dll' = 'Intel D3D11 driver'; 'igd12umd64.dll' = 'Intel D3D12 driver'; 'igdumdim64.dll' = 'Intel D3D driver'
    'ig9icd64.dll' = 'Intel OpenGL driver'; 'igvk64.dll' = 'Intel Vulkan driver'; 'nvoglv32.dll' = 'NVIDIA OpenGL driver (32-bit)'
}

# Which graphics stack the running app really uses, read from the modules its process tree loaded.
function Measure-Renderer([string]$app, [string]$dir) {
    $r = Start-Ready $app 'off'
    $hwnd = [PulseBench.Win]::MainWindow($r.Pid)
    try {
        Start-Sleep -Seconds 3
        $found = [ordered]@{}
        foreach ($procId in [PulseBench.Tree]::Pids($r.Pid)) {
            $mods = try { @((Get-Process -Id $procId -ErrorAction Stop).Modules) } catch { @() }
            foreach ($m in $mods) {
                $key = $m.ModuleName.ToLowerInvariant()
                if ($RendererModules.Contains($key) -and !$found.Contains($key)) { $found[$key] = $RendererModules[$key] }
            }
        }
    } finally { Stop-Contender $r.Pid $hwnd | Out-Null }
    $names = @($found.Values)
    $hardware = @($names | Where-Object { $_ -like '*driver*' })
    $api = @($names | Where-Object { $_ -in 'Direct3D 12', 'Direct3D 11', 'Vulkan', 'OpenGL', 'ANGLE (EGL)' })
    $result = [pscustomobject]@{
        App = $app
        Apis = if ($api) { $api -join ', ' } else { 'none loaded (CPU rendering, or not measured)' }
        Adapter = if ($hardware) { $hardware -join ', ' }
            elseif ($names -contains 'WARP software rasteriser') { 'WARP (software)' }
            else { 'no GPU driver loaded' }
        Modules = $names -join ', '
    }
    $result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $dir 'renderer.json')
    Write-Host ("  renderer: {0} | adapter: {1}" -f $result.Apis, $result.Adapter)
    $result
}

function Measure-Tray([string]$app) {
    $r = Start-Ready $app 'on'
    $hwnd = [PulseBench.Win]::MainWindow($r.Pid)
    $mon = [PulseBench.Monitor]::new($r.Pid, $SampleMs)
    $mon.Start()
    try {
        Invoke-Idle $mon 'tray-before' 5
        [PulseBench.Native]::ShowWindow($hwnd, 6) | Out-Null
        Invoke-Idle $mon 'minimised-tray' 20
    } finally {
        $samples = $mon.Stop()
        Stop-Contender $r.Pid $hwnd | Out-Null
    }
    $samples
}

function Export-Samples($samples, [string]$path) {
    $samples | Select-Object T, Phase, Processes, CpuPercent, TaskCpuPercent, GpuPercent, PrivateWsMb, WorkingSetMb, CommitMb,
        GpuDedicatedMb, GpuSharedMb, GpuEnginePercent, UiLatencyMs, Threads, Handles, PageFaults, CpuSeconds, IoReadMb, IoWriteMb |
        Export-Csv -LiteralPath $path
}

function Get-PhaseStats($samples, [string[]]$phases) {
    $s = @($samples | Where-Object { $_.Phase -in $phases })
    if ($s.Count -eq 0) { return $null }
    [pscustomobject]@{
        CpuAvg = Get-Avg ($s.CpuPercent); CpuP95 = Get-Pct ($s.CpuPercent) 95
        PrivateWsMb = Get-Pct ($s.PrivateWsMb) 50; CommitMb = Get-Pct ($s.CommitMb) 50
        PeakCommitMb = Get-Pct ($s.CommitMb) 100
        GpuDedicatedMb = Get-Avg ($s.GpuDedicatedMb); GpuSharedMb = Get-Avg ($s.GpuSharedMb)
        GpuEngine = Get-Avg ($s.GpuEnginePercent)
        UiP50Ms = Get-Pct ($s.UiLatencyMs) 50; UiP95Ms = Get-Pct ($s.UiLatencyMs) 95; UiMaxMs = Get-Pct ($s.UiLatencyMs) 100
        Processes = ($s.Processes | Measure-Object -Maximum).Maximum
    }
}

# Values of one property across items; empty when there are none (strict mode safe).
function Get-Col($items, [string]$name) { @($items | Where-Object { $null -ne $_ } | ForEach-Object { $_.$name }) }

function Get-Summary([string]$app, $launch, $use, $tray) {
    $warm = @($launch | Where-Object Kind -eq 'warm')
    $all = @(); if ($use) { $all += $use.Samples }; if ($tray) { $all += $tray }
    $paced = if ($use) { @($use.Pacing) } else { @() }
    $acts = if ($use) { @($use.Actions) } else { @() }
    $scroll = @($paced | Where-Object Phase -like 'scroll*')
    $pages = @($acts | Where-Object Action -like 'page*')
    $theme = @($acts | Where-Object Action -eq 'theme')
    [ordered]@{
        App = $app
        LaunchWindowMs = Get-Pct (Get-Col $warm WindowMs) 50; LaunchContentMs = Get-Pct (Get-Col $warm PaintMs) 50
        LaunchReadyMs = Get-Pct (Get-Col $warm ReadyMs) 50; LaunchReadyP90Ms = Get-Pct (Get-Col $warm ReadyMs) 90
        FirstRunReadyMs = Get-Pct (Get-Col @($launch | Where-Object Kind -eq 'first') ReadyMs) 50
        Idle = Get-PhaseStats $all @('idle'); IdleMaximised = Get-PhaseStats $all @('idle-maximised')
        Scrolling = Get-PhaseStats $all @('scroll-data', 'scroll-fling', 'scroll-back', 'scroll-notes')
        Typing = Get-PhaseStats $all @('typing'); Switching = Get-PhaseStats $all @('navigate', 'theme')
        AfterUse = Get-PhaseStats $all @('after-use'); Taskbar = Get-PhaseStats $all @('minimised-taskbar')
        Tray = Get-PhaseStats $all @('minimised-tray')
        PeakCommitMb = Get-Pct (Get-Col $all CommitMb) 100; PeakPrivateWsMb = Get-Pct (Get-Col $all PrivateWsMb) 100
        ScrollUpdatesPerS = Get-Avg (Get-Col $scroll UpdatesPerS); ScrollGapP95Ms = Get-Pct (Get-Col $scroll GapP95Ms) 100
        ScrollStalls = ((Get-Col $scroll Stalls) | Measure-Object -Sum).Sum
        BlankFrames = ((Get-Col $paced BlankFrames) | Measure-Object -Sum).Sum
        ScrollFirstResponseMs = Get-Pct (Get-Col $scroll FirstResponseMs) 50
        TypingGapP95Ms = Get-Pct (Get-Col @($paced | Where-Object Phase -eq 'typing') GapP95Ms) 100
        PageSwitchMs = Get-Pct (Get-Col $pages SettledMs) 50; PageSwitchP95Ms = Get-Pct (Get-Col $pages SettledMs) 95
        ThemeSwitchMs = Get-Pct (Get-Col $theme SettledMs) 50
    }
}

function Measure-App([string]$app) {
    $dir = Join-Path $runDir $app
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Write-Host "== $app" -ForegroundColor Cyan
    $launch = @(); $use = $null; $tray = $null; $heavy = $null; $renderer = $null
    if ($script:benchTest -in 'All', 'Launch') { $launch = Measure-Launch $app $dir }
    if ($script:benchTest -in 'All', 'Use') { $use = Measure-Use $app $dir }
    if ($script:benchTest -in 'All', 'Minimise') { $tray = Measure-Tray $app }
    if ($script:benchTest -eq 'Heavy') { $heavy = Measure-Heavy $app $dir }
    if ($script:benchTest -in 'All', 'Renderer') { $renderer = Measure-Renderer $app $dir }
    $samples = @(); if ($use) { $samples += $use.Samples }; if ($tray) { $samples += $tray }; if ($heavy) { $samples += $heavy.Samples }
    Export-Samples $samples (Join-Path $dir 'samples.csv')
    $summary = Get-Summary $app $launch $use $tray
    if ($heavy) { $summary.Heavy = Get-HeavyStats $heavy.Samples; $summary.HeavyRounds = $heavy.Rounds }
    if ($renderer) { $summary.Renderer = $renderer }
    $summary | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $dir 'summary.json')
    $summary
}

function Measure-Manual([string]$app) {
    $dir = Join-Path $runDir $app
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $r = Start-Ready $app 'off'
    Write-Host ("$app ready in {0:N0} ms. Use it now. Keys here: i idle, s scroll, t type, n navigate, m minimised, q stop." -f $r.ReadyMs)
    $mon = [PulseBench.Monitor]::new($r.Pid, $SampleMs)
    $mon.Window = [PulseBench.Win]::MainWindow($r.Pid)
    $mon.PingWindow = $true
    $mon.Phase = 'manual'
    $mon.Start()
    $names = @{ i = 'idle'; s = 'scroll'; t = 'typing'; n = 'navigate'; m = 'minimised' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt $ManualSeconds -and (Get-Process -Id $r.Pid -ErrorAction SilentlyContinue)) {
        if ([Console]::KeyAvailable) {
            $k = [string][Console]::ReadKey($true).KeyChar
            if ($k -eq 'q') { break }
            if ($names.ContainsKey($k)) { $mon.Phase = $names[$k] }
        }
        Start-Sleep -Milliseconds 1000
        $s = $mon.Latest()
        if ($s) {
            Write-Host ("  [{0,-9}] CPU {1,5:N1}%  memory {2,6:N1} MB  commit {3,6:N1} MB  GPU {4,6:N1}+{5,6:N1} MB  UI {6,5:N1} ms" -f
                $s.Phase, $s.CpuPercent, $s.PrivateWsMb, $s.CommitMb, $s.GpuDedicatedMb, $s.GpuSharedMb, $s.UiLatencyMs)
        }
    }
    $samples = $mon.Stop()
    Stop-Contender $r.Pid $mon.Window | Out-Null
    Export-Samples $samples (Join-Path $dir 'samples.csv')
}

function Format-Value($v) {
    if ($null -eq $v -or ($v -is [double] -and [double]::IsNaN($v))) { return 'not measured' }
    if ($v -is [double]) { return '{0:N1}' -f $v }
    "$v"
}

# One table per metric, best first; lower is better unless the metric says otherwise.
function Write-Report($summaries) {
    $metrics = [ordered]@{
        'Launch: window shown (ms, median of warm runs)' = { $_.LaunchWindowMs }
        'Launch: ready and still (ms, median)' = { $_.LaunchReadyMs }
        'Launch: first run with empty data folder (ms)' = { $_.FirstRunReadyMs }
        'Idle CPU (% of machine)' = { $_.Idle.CpuAvg }
        'Idle memory, private working set (MB)' = { $_.Idle.PrivateWsMb }
        'Idle private commit (MB)' = { $_.Idle.CommitMb }
        'Idle GPU memory, dedicated + shared (MB)' = { $_.Idle.GpuDedicatedMb + $_.Idle.GpuSharedMb }
        'Maximised idle CPU (%)' = { $_.IdleMaximised.CpuAvg }
        'Scrolling CPU (%)' = { $_.Scrolling.CpuAvg }
        'Scrolling frame gap p95 (ms)' = { $_.ScrollGapP95Ms }
        'Scrolling stalls > 100 ms (count)' = { $_.ScrollStalls }
        'Blank or flashing frames (count)' = { $_.BlankFrames }
        'Scroll input to first change (ms)' = { $_.ScrollFirstResponseMs }
        'UI thread latency while scrolling p95 (ms)' = { $_.Scrolling.UiP95Ms }
        'Typing CPU (%)' = { $_.Typing.CpuAvg }
        'Page switch until still (ms, median)' = { $_.PageSwitchMs }
        'Theme switch until still (ms, median)' = { $_.ThemeSwitchMs }
        'Peak private commit (MB)' = { $_.PeakCommitMb }
        'Commit kept after use (MB)' = { $_.AfterUse.CommitMb }
        'Minimised to taskbar: memory (MB)' = { $_.Taskbar.PrivateWsMb }
        'Minimised to taskbar: commit (MB)' = { $_.Taskbar.CommitMb }
        'Minimised to tray: commit (MB)' = { $_.Tray.CommitMb }
        'Minimised to tray: CPU (%)' = { $_.Tray.CpuAvg }
        'Heavy use: CPU average (%, as Task Manager)' = { $_.Heavy.CpuAvg }
        'Heavy use: CPU peak (%, as Task Manager)' = { $_.Heavy.CpuPeak }
        'Heavy use: Memory average (MB, Task Manager column)' = { $_.Heavy.MemoryAvgMb }
        'Heavy use: Memory peak (MB, Task Manager column)' = { $_.Heavy.MemoryPeakMb }
        'Heavy use: GPU average (%, busiest engine, as Task Manager)' = { $_.Heavy.GpuAvg }
        'Heavy use: GPU peak (%)' = { $_.Heavy.GpuPeak }
        'Heavy use: GPU memory peak, dedicated + shared (MB)' = { $_.Heavy.GpuMemoryPeakMb }
        'Heavy use: private commit peak (MB)' = { $_.Heavy.CommitPeakMb }
        'Heavy use: UI thread latency p95 (ms)' = { $_.Heavy.UiP95Ms }
        'One minute after heavy use: Memory (MB, Task Manager column)' = { $_.Heavy.AfterMemoryMb }
        'One minute after heavy use: private commit (MB)' = { $_.Heavy.AfterCommitMb }
    }
    $higher = @{ 'Scrolling updates per second' = { $_.ScrollUpdatesPerS } }
    $md = [Collections.Generic.List[string]]::new()
    $md.Add("# PulseBench external benchmark, run $runId")
    $md.Add('')
    $md.Add("Machine: $env:COMPUTERNAME, $([Environment]::ProcessorCount) logical cores. Trials: $Trials warm launches per app.")
    $md.Add('Memory is read for the whole process tree. Values are measured, not estimated; "not measured" means no data.')
    $all = [ordered]@{}; foreach ($k in $metrics.Keys) { $all[$k] = @($metrics[$k], $false) }
    foreach ($k in $higher.Keys) { $all[$k] = @($higher[$k], $true) }
    foreach ($name in $all.Keys) {
        $get, $desc = $all[$name]
        # A contender that failed or skipped a test has no value: listed last as "not measured".
        $rows = foreach ($s in $summaries) {
            $value = try { $s | ForEach-Object $get } catch { $null }
            # Summaries read back from JSON hold NaN as text and whole numbers as integers.
            if ($value -is [string] -and $value -eq 'NaN') { $value = $null }
            elseif ($value -is [ValueType] -and $value -isnot [bool]) { $value = [double]$value }
            [pscustomobject]@{ App = $s.App; Value = $value }
        }
        $known = @($rows | Where-Object { $null -ne $_.Value -and !($_.Value -is [double] -and [double]::IsNaN($_.Value)) })
        if ($known.Count -eq 0) { continue }
        $sorted = @($known | Sort-Object Value -Descending:$desc) + @($rows | Where-Object { $_ -notin $known })
        $md.Add(''); $md.Add("## $name"); $md.Add(''); $md.Add('| Rank | App | Value |'); $md.Add('|---:|---|---:|')
        $i = 0
        foreach ($r in $sorted) { $i++; $md.Add("| $i | $($r.App) | $(Format-Value $r.Value) |") }
    }
    Add-HeavyOverview $md $summaries
    $rend = @(foreach ($s in $summaries) { $x = try { $s.Renderer } catch { $null }; if ($x) { $x } })
    if ($rend.Count) {
        $md.Add(''); $md.Add('## Renderer actually loaded (from process modules)'); $md.Add('')
        $md.Add('| App | Graphics API | Adapter / driver | All graphics modules |'); $md.Add('|---|---|---|---|')
        foreach ($x in $rend) { $md.Add("| $($x.App) | $($x.Apis) | $($x.Adapter) | $($x.Modules) |") }
    }
    $notes = Join-Path $root 'tools' 'notes.md'
    if (Test-Path -LiteralPath $notes) {
        $md.Add(''); $md.Add('## Observed by hand (not in the numbers)'); $md.Add('')
        foreach ($line in Get-Content -LiteralPath $notes) { $md.Add($line) }
    }
    $md | Set-Content -LiteralPath (Join-Path $runDir 'report.md')
    Write-Html $md
}

# All heavy-use resources side by side. No weights are invented: each app's rank on CPU, GPU and
# Memory averages is added, and the lowest total is the lightest overall.
function Add-HeavyOverview([Collections.Generic.List[string]]$md, $summaries) {
    $rows = @(foreach ($s in $summaries) {
        $h = try { $s.Heavy } catch { $null }
        if ($null -eq $h) { continue }
        [pscustomobject]@{
            App = $s.App; Cpu = [double]$h.CpuAvg; Gpu = [double]$h.GpuAvg; Mem = [double]$h.MemoryAvgMb
            GpuMem = [double]$h.GpuMemoryPeakMb; Commit = [double]$h.CommitPeakMb; Rank = 0
        }
    })
    if ($rows.Count -eq 0) { return }
    foreach ($col in 'Cpu', 'Gpu', 'Mem') {
        # 1 + the number of apps strictly lower, so equal values (two apps at 0 % GPU) share a rank.
        foreach ($r in $rows) { $r.Rank += 1 + @($rows | Where-Object { $_.$col -lt $r.$col }).Count }
    }
    $md.Add(''); $md.Add('## Heavy use: CPU, GPU and Memory together (sum of the three ranks, lower is lighter)'); $md.Add('')
    $md.Add('| Rank | App | CPU avg % | GPU avg % | Memory avg MB | GPU memory peak MB | Commit peak MB | Rank sum |')
    $md.Add('|---:|---|---:|---:|---:|---:|---:|---:|')
    $n = 0
    foreach ($r in @($rows | Sort-Object Rank, Mem)) {
        $n++
        $md.Add("| $n | $($r.App) | $(Format-Value $r.Cpu) | $(Format-Value $r.Gpu) | $(Format-Value $r.Mem) | " +
            "$(Format-Value $r.GpuMem) | $(Format-Value $r.Commit) | $($r.Rank) |")
    }
}

function Write-Html([Collections.Generic.List[string]]$md) {
    $body = foreach ($line in $md) {
        $enc = [Net.WebUtility]::HtmlEncode($line)
        if ($line -like '# *') { "<h1>$($enc.Substring(2))</h1>" }
        elseif ($line -like '## *') { "<h2>$($enc.Substring(3))</h2>" }
        elseif ($line -like '|---*') { '' }
        elseif ($line -like '|*') {
            $cells = $enc.Trim('|') -split '\|' | ForEach-Object { "<td>$($_.Trim())</td>" }
            '<tr>' + ($cells -join '') + '</tr>'
        }
        elseif ($line) { "<p>$enc</p>" }
    }
    $html = ($body -join "`n") -replace '(<h2>[^<]*</h2>)\s*<tr>', '$1<table><tr>' -replace '</tr>\s*(?=<h2>|$)', '</tr></table>'
    $style = 'body{font:14px Segoe UI,sans-serif;margin:24px;max-width:900px}table{border-collapse:collapse;margin:8px 0}' +
        'td{border:1px solid #ccc;padding:4px 10px}tr:first-child td{font-weight:600;background:#f3f3f3}'
    $head = "<meta charset='utf-8'><title>PulseBench $runId</title><style>$style</style>"
    "<!DOCTYPE html><html><head>$head</head><body>$html</body></html>" | Set-Content -LiteralPath (Join-Path $runDir 'report.html')
}


# One benchmark run (Bench or Heavy) into its own results/bench/<run-id>.
function Invoke-Benchmark([string]$phase, [string]$kind) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $script:benchTest = $kind
    $script:runId = Get-Date -Format 'yyyyMMdd-HHmmss'
    $script:runDir = Join-Path $root 'results' 'bench' $script:runId
    New-Item -ItemType Directory -Force -Path $script:runDir | Out-Null
    Write-Host "`n=== $phase ($($Framework.Count) contenders) ===" -ForegroundColor Cyan
    Assert-QuietMachine
    if ($Mode -eq 'Manual') {
        foreach ($app in $Framework) { Measure-Manual $app }
        Add-Phase $phase "samples: $script:runDir" $clock.Elapsed
        return
    }
    $n = 0
    $failed = [Collections.Generic.List[string]]::new()
    $summaries = foreach ($app in $Framework) {
        $n++
        Write-Host "--- $phase $n/$($Framework.Count): $app" -ForegroundColor Cyan
        try { [pscustomobject](Measure-App $app) }
        catch { Write-Warning "$app failed: $($_.Exception.Message)"; $failed.Add($app); [pscustomobject]@{ App = $app } }
        Start-Sleep -Seconds 5
    }
    Write-Report $summaries
    $result = if ($failed.Count -eq 0) { 'OK' } else { "FAILED: $($failed -join ', ')" }
    Add-Phase $phase "$result -> $(Join-Path $script:runDir 'report.md')" $clock.Elapsed
}

$script:benchTest = $Test
$windowsPhases = @('Hub', 'Bench', 'Heavy') | Where-Object { $Suite -in 'All', $_ }
if ($IsWindows -and ($windowsPhases -or $Merge.Count -gt 0)) {
    Add-Type -Path (Join-Path $root 'tools' 'Probe.cs')
}

if ($Merge.Count -gt 0) {
    if (!$IsWindows) { throw 'Merging reports needs the Windows report writer; run it on Windows.' }
    New-Item -ItemType Directory -Force -Path $runDir | Out-Null
    $byApp = [ordered]@{}
    foreach ($id in $Merge) {
        $dir = Join-Path $root 'results' 'bench' $id
        if (!(Test-Path -LiteralPath $dir)) { throw "No run $id under results/bench." }
        foreach ($f in Get-ChildItem -LiteralPath $dir -Filter summary.json -Recurse -Depth 1) {
            $s = Get-Content -LiteralPath $f.FullName -Raw | ConvertFrom-Json
            $byApp[$s.App] = $s
        }
    }
    $runId = "merged from $($Merge -join ', ')"
    Write-Report @($byApp.Values)
    Write-Host "Report ($($byApp.Count) apps): $(Join-Path $runDir 'report.md')"
    return
}

if ($Suite -in 'All', 'Unit') { Invoke-UnitTests }
if (!$IsWindows -and $windowsPhases) {
    foreach ($p in $windowsPhases) { Add-Phase $p 'SKIPPED (Windows only)' ([TimeSpan]::Zero) }
} else {
    if ($Suite -in 'All', 'Hub') {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try { Invoke-HubScenarios } catch { Add-Phase 'hub' "FAILED: $($_.Exception.Message)" $clock.Elapsed }
    }
    if ($Suite -in 'All', 'Bench') { Invoke-Benchmark 'benchmark' $Test }
    if ($Suite -in 'All', 'Heavy') { Invoke-Benchmark 'heavy use' 'Heavy' }
}

Write-Host "`n=== summary ===" -ForegroundColor Cyan
$phaseResults | Format-Table -AutoSize -Wrap | Out-String -Width 200 | Write-Host
exit [int](@($phaseResults | Where-Object Result -like 'FAILED*').Count -gt 0)

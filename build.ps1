#Requires -Version 7
<#
.SYNOPSIS
    Builds the PulseBench contenders, one at a time, with each compiler's own live output.

.DESCRIPTION
    Windows builds all 16 contenders and the hub. macOS and Linux build the shared crates, the hub
    and the Rust contenders that compile there; the two .NET contenders (AwAUI, Jalium) target
    Windows only and are skipped. Compilers draw straight to the console, so cargo shows its
    "Building [==>  ] 120/430" bar and dotnet its live project view.

    Release binaries are gathered in target/release. -Zip packs them into
    dist/PulseBench-<os>-<arch>.zip for a GitHub release.

.EXAMPLE
    ./build.ps1
.EXAMPLE
    ./build.ps1 -Only iced,slint
.EXAMPLE
    ./build.ps1 -Zip
#>
[CmdletBinding()]
param(
    # Contenders to build (default: all). Also accepts "hub".
    [string[]]$Only,
    # Parallel compile jobs; 2 keeps an 8 GB machine responsive.
    [ValidateRange(1, 64)][int]$Jobs = 2,
    # Pack the built binaries into dist/ after building.
    [switch]$Zip
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$release = Join-Path $root 'target' 'release'
$ext = if ($IsWindows) { '.exe' } else { '' }
$os = if ($IsWindows) { 'windows' } elseif ($IsMacOS) { 'macos' } else { 'linux' }

# Runs a compiler on this console, not through a pipe, so its live progress shows. Waits for that
# process only: waiting for its children too would hang on dotnet's build servers, which stay up.
function Invoke-Native([string]$exe, [string[]]$arguments, [string]$dir) {
    Write-Host "> $exe $($arguments -join ' ')" -ForegroundColor DarkGray
    $quoted = @($arguments | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } })
    $process = Start-Process -FilePath $exe -ArgumentList $quoted -WorkingDirectory $dir -NoNewWindow -PassThru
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

function Invoke-Cargo([string]$dir, [string[]]$cargoArgs = @()) {
    return Invoke-Native 'cargo' (@('build', '--release', '-j', "$Jobs") + $cargoArgs) $dir
}

# A running copy locks its binary on Windows; say so instead of failing inside the copy.
function Assert-NotRunning([string]$name) {
    $running = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
    if ($running.Count -gt 0) { throw "$name is running (pid $($running.Id -join ', ')). Close it and build again." }
}

# Contenders with their own workspace build in apps/<name>; their binary is copied to target/release.
function Build-Standalone([string]$app) {
    $code = Invoke-Cargo (Join-Path $root 'apps' $app)
    if ($code -ne 0) { return $code }
    Assert-NotRunning "pulsebench-$app"
    Copy-Item -LiteralPath (Join-Path $root 'apps' $app 'target' 'release' "pulsebench-$app$ext") -Destination $release -Force
    return 0
}

function Build-Nsh {
    $code = Invoke-Native 'nsh' @('package', '--target', $os) (Join-Path $root 'apps' 'nsh')
    if ($code -ne 0 -or !$IsWindows) { return $code }
    $target = Join-Path $release 'pulsebench-nsh'
    New-Item -ItemType Directory -Force -Path $target | Out-Null
    Copy-Item -Path (Join-Path $root 'apps' 'nsh' '.nsh' 'out' 'PulseBench Workbench (NSH)' '*') -Destination $target -Recurse -Force
    # One exe only: a second copy would double the measured install size.
    Move-Item -LiteralPath (Join-Path $target 'PulseBench Workbench (NSH).exe') -Destination (Join-Path $target 'pulsebench-nsh.exe') -Force
    return 0
}

# AwAUI and Jalium: the shared core as a static library, then a NativeAOT publish.
function Build-DotNet([string]$app, [string]$project) {
    $code = Invoke-Cargo $root @('-p', 'pulsebench-core-ffi')
    if ($code -ne 0) { return $code }
    $out = Join-Path $root 'apps' $app 'bin' 'publish'
    $code = Invoke-Native 'dotnet' @('publish', (Join-Path $root 'apps' $app $project), '-c', 'Release', '-r', 'win-x64',
        '-p:NativeAot=true', '-o', $out, '-tl:auto') $root
    if ($code -ne 0) { return $code }
    Assert-NotRunning "pulsebench-$app"
    if ($app -eq 'awaui') {
        Copy-Item -LiteralPath (Join-Path $out 'pulsebench-awaui.exe') -Destination $release -Force
    } else {
        $target = Join-Path $release "pulsebench-$app"
        New-Item -ItemType Directory -Force -Path $target | Out-Null
        Copy-Item -Path (Join-Path $out '*') -Destination $target -Recurse -Force
    }
    return 0
}

$steps = [ordered]@{
    hub        = { Invoke-Cargo $root @('-p', 'pulsebench-hub') }
    slint      = { Invoke-Cargo $root @('-p', 'pulsebench-slint') }
    iced       = { Invoke-Cargo $root @('-p', 'pulsebench-iced') }
    egui       = { Invoke-Cargo $root @('-p', 'pulsebench-egui') }
    cui        = { Invoke-Cargo $root @('-p', 'pulsebench-cui') }
    gpui       = { Build-Standalone 'gpui' }
    ferroui    = { Build-Standalone 'ferroui' }
    rustolonia = { Build-Standalone 'rustolonia' }
    nsh        = { Build-Nsh }
    zgui       = { Build-Standalone 'zgui' }
    freya      = { Build-Standalone 'freya' }
    floem      = { Build-Standalone 'floem' }
    rune       = { Build-Standalone 'rune' }
    dioxus     = { Build-Standalone 'dioxus' }
    bui        = { Build-Standalone 'bui' }
    awaui      = { Build-DotNet 'awaui' 'PulseBench.AwAUI.csproj' }
    jalium     = { Build-DotNet 'jalium' 'PulseBench.Jalium.csproj' }
}
$windowsOnly = 'awaui', 'jalium'

# Gathers the built binaries into one zip for a GitHub release.
function New-ReleaseZip {
    $arch = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLower()
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $zip = Join-Path $dist "PulseBench-$os-$arch.zip"
    $items = @(Get-ChildItem -LiteralPath $release | Where-Object {
            $_.Name -like 'pulsebench-*' -and ($_.PSIsContainer -or $_.Extension -eq $ext -or ($ext -eq '' -and !$_.Extension))
        })
    if ($items.Count -eq 0) { throw 'Nothing built to pack.' }
    Compress-Archive -Path $items.FullName -DestinationPath $zip -CompressionLevel Optimal -Force
    Write-Host ("Packed {0} items: {1} ({2:N0} MB)" -f $items.Count, $zip, ((Get-Item $zip).Length / 1MB)) -ForegroundColor Green
}

# pwsh -File passes "a,b" as one string; split it so both call styles work.
$Only = @($Only | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim().ToLower() } | Where-Object { $_ })
foreach ($name in $Only) { if ($name -notin $steps.Keys) { throw "Unknown contender: $name. Known: $($steps.Keys -join ', ')" } }
New-Item -ItemType Directory -Force -Path $release | Out-Null

$results = [Collections.Generic.List[object]]::new()
foreach ($name in $steps.Keys) {
    if ($Only.Count -gt 0 -and $name -notin $Only) { continue }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if (!$IsWindows -and $name -in $windowsOnly) {
        $results.Add([pscustomobject]@{ Build = $name; Result = 'SKIPPED (Windows only)'; Minutes = 0 })
        continue
    }
    Write-Host "`n=== $name ($($results.Count + 1)) ===" -ForegroundColor Cyan
    try { $code = @(& $steps[$name])[-1] } catch { Write-Host $_.Exception.Message -ForegroundColor Red; $code = 1 }
    $result = if ($code -eq 0) { 'OK' } else { "FAILED (exit $code)" }
    $results.Add([pscustomobject]@{ Build = $name; Result = $result; Minutes = [math]::Round($clock.Elapsed.TotalMinutes, 1) })
}

Write-Host "`n=== summary ===" -ForegroundColor Cyan
$results | Format-Table -AutoSize | Out-String | Write-Host
$failed = @($results | Where-Object Result -like 'FAILED*').Count
if ($Zip -and $failed -eq 0) { New-ReleaseZip }
exit [int]($failed -gt 0)

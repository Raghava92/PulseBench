# Builds the CUI contender with MSVC, without CMake.
#
#   pwsh apps\cui\build.ps1 -CuiRoot C:\path\to\CUI -Mode release
#
# Modes: release (optimised, the only one benchmarked), strict (/W4 /WX /sdl
# /analyze, no optimisation), asan (/fsanitize=address test build).
# Run from a "x64 Native Tools Command Prompt for VS" so cl.exe is on PATH.
# Nothing outside the workspace's target\cui folder is written.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$CuiRoot,
    [ValidateSet('release', 'strict', 'asan')][string]$Mode = 'release'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$workspace = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$cui = (Resolve-Path -LiteralPath $CuiRoot).Path
$out = Join-Path $workspace "target\cui\$Mode"
New-Item -ItemType Directory -Force -Path $out | Out-Null

if (-not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    throw 'cl.exe is not on PATH. Open an x64 Native Tools Command Prompt for VS.'
}

# The Rust static library and the system libraries it needs.
Push-Location $workspace
try {
    cargo build --release -j 2 -p pulsebench-core-ffi
    if ($LASTEXITCODE -ne 0) { throw 'cargo build of pulsebench-core-ffi failed' }
}
finally {
    Pop-Location
}
$ffiLib = Join-Path $workspace 'target\release\pulsebench_core_ffi.lib'
$ffiInclude = Join-Path $workspace 'crates\pulsebench-core-ffi\include'

# CUI's own sources: the core, the Win32 platform layer, and third_party
# units. Check this list against CUI's CMakeLists.txt when CUI is updated.
$cuiSources = @(Get-ChildItem -LiteralPath (Join-Path $cui 'src') -Filter '*.c' -File |
        ForEach-Object { $_.FullName })
$cuiSources += Join-Path $cui 'src\platform\cui_app_win32.c'

# /MD: the Rust static library is built against the dynamic CRT.
$common = @('/nologo', '/MD', '/std:c11', '/utf-8', "/I$(Join-Path $cui 'include')", "/I$ffiInclude",
    "/Fo$out\", "/Fd$out\")
$appFlags = switch ($Mode) {
    'release' { @('/O2', '/GL', '/DNDEBUG', '/W4') }
    'strict' { @('/Od', '/Zi', '/W4', '/WX', '/sdl', '/analyze') }
    'asan' { @('/Od', '/Zi', '/W4', '/fsanitize=address') }
}
# Third-party code is compiled without /WX and /analyze: findings there are
# CUI's, and are recorded rather than fixed here.
$cuiFlags = switch ($Mode) {
    'release' { @('/O2', '/GL', '/DNDEBUG', '/W3') }
    'strict' { @('/Od', '/Zi', '/W3') }
    'asan' { @('/Od', '/Zi', '/W3', '/fsanitize=address') }
}

& cl.exe @common @cuiFlags /c @cuiSources
if ($LASTEXITCODE -ne 0) { throw 'compiling CUI failed' }
& cl.exe @common @appFlags /c (Join-Path $PSScriptRoot 'src\main.c')
if ($LASTEXITCODE -ne 0) { throw 'compiling the application failed' }

$objects = @(Get-ChildItem -LiteralPath $out -Filter '*.obj' -File | ForEach-Object { $_.FullName })
$systemLibs = @(
    # CUI (from its CMakeLists.txt)
    'user32.lib', 'gdi32.lib', 'opengl32.lib', 'shell32.lib', 'imm32.lib', 'dwmapi.lib',
    'comdlg32.lib', 'ole32.lib',
    # The Rust standard library and bundled SQLite; confirm with
    #   cargo rustc -p pulsebench-core-ffi --release -- --print native-static-libs
    'kernel32.lib', 'advapi32.lib', 'ntdll.lib', 'userenv.lib', 'ws2_32.lib', 'bcrypt.lib',
    'synchronization.lib'
)
$exe = Join-Path $out 'pulsebench-cui.exe'
$linkFlags = @('/nologo', "/OUT:$exe", '/SUBSYSTEM:WINDOWS', '/ENTRY:mainCRTStartup')
if ($Mode -eq 'release') { $linkFlags += '/LTCG' } else { $linkFlags += '/DEBUG' }
& link.exe @linkFlags @objects $ffiLib @systemLibs
if ($LASTEXITCODE -ne 0) { throw 'linking failed' }

if ($Mode -eq 'release') {
    # The hub looks for target\release\pulsebench-<id>.exe.
    Copy-Item -LiteralPath $exe -Destination (Join-Path $workspace 'target\release\pulsebench-cui.exe') -Force
}
Write-Output "built $exe"

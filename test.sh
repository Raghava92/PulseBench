#!/usr/bin/env bash
# Runs the PulseBench tests that work on macOS and Linux: the unit tests of the shared crates and
# the hub, with cargo's live output. Windows uses test.ps1, which adds the hub scenarios and the
# benchmark; those read Windows processes, windows and GPU counters, so they are skipped here.
#
#   ./test.sh              test every shared crate
#   ./test.sh core hub     test selected crates (core, fluent, material, hub)
#
# Ctrl+C stops the run.
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
trap 'echo; echo "Tests stopped (Ctrl+C)."; exit 130' INT

known=(core fluent material hub)
if [[ $# -gt 0 ]]; then crates=("$@"); else crates=("${known[@]}"); fi
packages=()
for crate in "${crates[@]}"; do
    if [[ " ${known[*]} " != *" $crate "* ]]; then
        echo "Unknown crate: $crate. Known: ${known[*]}"
        exit 2
    fi
    packages+=(-p "pulsebench-$crate")
done

printf '\033[36m=== unit tests ===\033[0m\n'
echo "> cargo test -j 2 ${packages[*]}"
start=$SECONDS
if (cd "$root" && cargo test -j 2 "${packages[@]}"); then
    unit=OK
else
    unit="FAILED (exit $?)"
fi

printf '\n\033[36m=== summary ===\033[0m\n'
printf '%-12s %-26s %s\n' Phase Result Minutes
printf '%-12s %-26s %s\n' "unit tests" "$unit" "$(((SECONDS - start) / 60))"
for phase in hub benchmark "heavy use"; do
    printf '%-12s %-26s %s\n' "$phase" "SKIPPED (Windows only)" 0
done
if [[ "$unit" != OK ]]; then
    exit 1
fi

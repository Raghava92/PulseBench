#!/usr/bin/env bash
# Builds the PulseBench contenders on macOS and Linux, one at a time, with each compiler's own live
# output (cargo's "Building [==>  ] 120/430" bar). Windows uses build.ps1.
#
#   ./build.sh               build everything that builds here
#   ./build.sh iced slint    build selected contenders
#   JOBS=4 ./build.sh        more parallel compile jobs (default 2)
#
# AwAUI and Jalium target Windows only and are skipped. Ctrl+C stops the build.
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
release="$root/target/release"
jobs="${JOBS:-2}"
case "$(uname -s)" in Darwin) os=macos ;; *) os=linux ;; esac

all=(hub slint iced egui cui gpui ferroui rustolonia nsh zgui freya floem rune dioxus bui awaui jalium)
windows_only=" awaui jalium "
workspace=" hub slint iced egui cui "

trap 'echo; echo "Build stopped (Ctrl+C)."; exit 130' INT

cargo_build() { # dir [cargo args...]
    local dir="$1"
    shift
    echo "> cargo build --release -j $jobs $*"
    (cd "$dir" && cargo build --release -j "$jobs" "$@")
}

build_one() { # name
    local name="$1"
    if [[ "$workspace" == *" $name "* ]]; then
        cargo_build "$root" -p "pulsebench-$name"
    elif [[ "$name" == nsh ]]; then
        echo "> nsh package --target $os"
        (cd "$root/apps/nsh" && nsh package --target "$os")
    else
        cargo_build "$root/apps/$name" &&
            cp "$root/apps/$name/target/release/pulsebench-$name" "$release/"
    fi
}

if [[ $# -gt 0 ]]; then
    selected=("$@")
    for name in "${selected[@]}"; do
        if [[ " ${all[*]} " != *" $name "* ]]; then
            echo "Unknown contender: $name. Known: ${all[*]}"
            exit 2
        fi
    done
else
    selected=("${all[@]}")
fi
mkdir -p "$release"

summary=()
failed=0
n=0
for name in "${selected[@]}"; do
    n=$((n + 1))
    if [[ "$windows_only" == *" $name "* ]]; then
        summary+=("$name|SKIPPED (Windows only)|0")
        continue
    fi
    printf '\n\033[36m=== %s (%d/%d) ===\033[0m\n' "$name" "$n" "${#selected[@]}"
    start=$SECONDS
    # A failed contender is recorded and the run goes on to the next one.
    if build_one "$name"; then
        result=OK
    else
        result="FAILED (exit $?)"
        failed=$((failed + 1))
    fi
    summary+=("$name|$result|$(((SECONDS - start) / 60))")
done

printf '\n\033[36m=== summary ===\033[0m\n'
printf '%-12s %-24s %s\n' Build Result Minutes
for row in "${summary[@]}"; do
    IFS='|' read -r b r m <<<"$row"
    printf '%-12s %-24s %s\n' "$b" "$r" "$m"
done
if [[ $failed -gt 0 ]]; then
    exit 1
fi

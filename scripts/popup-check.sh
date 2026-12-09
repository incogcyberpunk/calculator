#!/usr/bin/env bash
# Checks --popup against Hyprland, with throwaway XDG directories:
#   1. --popup shows a layer surface; --popup again hides it, and again shows it,
#   2. plain `calculator` turns the popup into the ordinary window,
#   3. text typed before survives window -> popup -> window.
# Leaves a screenshot of the popup in target/popup-check.png.
#
# Keys are only typed into the ordinary window, after hyprctl confirms it has
# focus: Hyprland does not report focus for layer surfaces.
set -euo pipefail

bin=${1:-"$(dirname "$0")/../target/release/calculator"}
class=dev.incog.calculator
tmp=$(mktemp -d)
export XDG_STATE_HOME=$tmp/state XDG_CONFIG_HOME=$tmp/config
file=$XDG_STATE_HOME/calculator/history

layer() {
    hyprctl layers -j | python3 -c '
import json, sys
for mon in json.load(sys.stdin).values():
    for level in mon["levels"].values():
        for l in level:
            if l["namespace"] == "calculator":
                print(l["x"], l["y"], l["w"], l["h"])
                sys.exit(0)
sys.exit(1)'
}
window() { hyprctl clients -j | grep -q "\"class\": \"$class\""; }
focused() { hyprctl activewindow -j | grep -q "\"class\": \"$class\""; }
wait_focus() {
    for _ in $(seq 40); do focused && return 0; sleep 0.1; done
    echo "calculator never got focus; not sending keys" >&2
    exit 1
}
check() { if eval "$2"; then echo "  $1: ok"; else echo "  FAIL: $1"; exit 1; fi; }
timed() {
    local t0=$EPOCHREALTIME
    "$bin" "$@"
    awk -v a="$t0" -v b="$EPOCHREALTIME" 'BEGIN {printf "%.1f ms", (b - a) * 1000}'
}

if pgrep -x calculator-app >/dev/null; then
    echo "a calculator is already running; quit it first (Ctrl+Q)" >&2
    exit 1
fi
trap 'pkill -x calculator-app 2>/dev/null || true; rm -rf "$tmp"' EXIT

echo "start as a popup:"
"$bin" --popup 2>"$tmp/log" &
sleep 1
check "layer surface shown" "layer >/dev/null"
check "no ordinary window" "! window"
read -r x y w h < <(layer)
echo "  at $x,$y size ${w}x$h"
grim -g "$x,$y ${w}x$h" "$(dirname "$0")/../target/popup-check.png" && echo "  screenshot: target/popup-check.png"

echo "--popup again toggles:"
echo "  hide took $(timed --popup)"; sleep 0.4
check "hidden" "! layer >/dev/null"
echo "  show took $(timed --popup)"; sleep 0.4
check "shown again" "layer >/dev/null"

echo "plain launch turns it into the window; typed text survives two rebuilds:"
"$bin"; sleep 0.8
check "window shown" "window"
check "layer gone" "! layer >/dev/null"
wait_focus
wtype -d 12 "6*7"
sleep 0.2
"$bin" --popup; sleep 0.8
check "popup again" "layer >/dev/null && ! window"
"$bin"; sleep 0.8
check "window again" "window"
wait_focus
wtype -k Return
sleep 2
grep -v '^#' "$file" | cut -f2- | sed 's/^/  history: /'
check "expression kept" "grep -q $'6×7\t42' '$file'"
grep -vE '^$|Gdk-WARNING' "$tmp/log" | sed 's/^/  stderr: /' || true
echo "ok"

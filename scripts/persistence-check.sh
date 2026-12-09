#!/usr/bin/env bash
# End-to-end check of saved history and settings, using throwaway
# XDG_STATE_HOME and XDG_CONFIG_HOME directories so your real files are
# untouched:
#   1. calculations typed into the window are written to the history file,
#   2. they come back after Ctrl+Q and a fresh start,
#   3. SIGTERM (logout, `kill`) saves too,
#   4. a settings file is read at start: history-limit = 2 keeps two entries.
# Leaves a screenshot of the reloaded tape in target/history-check.png.
#
# Needs Hyprland (hyprctl), wtype and grim. Keys are sent only after hyprctl
# confirms the calculator has keyboard focus.
set -euo pipefail

bin=${1:-"$(dirname "$0")/../target/release/calculator"}
class=dev.incog.calculator
state=$(mktemp -d)
export XDG_STATE_HOME=$state
export XDG_CONFIG_HOME=$state/config
file=$state/calculator/history

focused() { hyprctl activewindow -j | grep -q "\"class\": \"$class\""; }
wait_focus() {
    for _ in $(seq 40); do focused && return 0; sleep 0.1; done
    echo "calculator never got focus; not sending keys" >&2
    exit 1
}
# One wtype call per line: each call uploads a fresh keymap, and the key right
# after an upload is sometimes dropped, so the delay gives it time to settle.
type_line() { wait_focus; wtype -d 12 "$1" -k Return; sleep 0.2; }
start() { "$bin" 2>>"$state/stderr" & pid=$!; sleep 0.8; wait_focus; }
stopped() { for _ in $(seq 20); do kill -0 "$pid" 2>/dev/null || return 0; sleep 0.1; done; return 1; }

if pgrep -x calculator-app >/dev/null; then
    echo "a calculator is already running; quit it first (Ctrl+Q)" >&2
    exit 1
fi
trap 'kill $pid 2>/dev/null || true; rm -rf "$state"' EXIT

echo "type three calculations, then Ctrl+Q:"
start
type_line "12*7"
type_line "2^10"
type_line "0.1+0.2"
wait_focus
wtype -M ctrl -k q -m ctrl
stopped || { echo "  FAIL: Ctrl+Q did not quit"; exit 1; }
grep -v '^#' "$file" | cut -f2- | sed 's/^/  /'
[[ $(grep -vc '^#' "$file") == 3 ]] || { echo "  FAIL: expected 3 entries"; exit 1; }

echo "start again; the tape is back:"
start
read -r x y w h < <(hyprctl clients -j | python3 -c '
import json, sys
for c in json.load(sys.stdin):
    if c["class"] == sys.argv[1]:
        print(*c["at"], *c["size"])
        break
' "$class")
sleep 0.3
grim -g "$x,$y ${w}x$h" "$(dirname "$0")/../target/history-check.png" && echo "  screenshot: target/history-check.png"

echo "one more calculation, then SIGTERM:"
type_line "sin(30)"
kill -TERM "$pid"
stopped || { echo "  FAIL: SIGTERM did not stop it"; exit 1; }
grep -v '^#' "$file" | tail -1 | cut -f2- | sed 's/^/  /'
[[ $(grep -vc '^#' "$file") == 4 ]] || { echo "  FAIL: expected 4 entries"; exit 1; }

echo "settings file with history-limit = 2:"
mkdir -p "$XDG_CONFIG_HOME/calculator"
printf 'reduce-motion = true\nhistory-limit = 2\n' > "$XDG_CONFIG_HOME/calculator/settings"
start
type_line "6*7"
wait_focus
wtype -M ctrl -k q -m ctrl
stopped || { echo "  FAIL: Ctrl+Q did not quit"; exit 1; }
grep -v '^#' "$file" | cut -f2- | sed 's/^/  /'
[[ $(grep -vc '^#' "$file") == 2 ]] || { echo "  FAIL: expected 2 entries"; exit 1; }
grep -q 'reduce-motion = true' "$XDG_CONFIG_HOME/calculator/settings" || { echo "  FAIL: settings rewritten"; exit 1; }

echo "programmer mode from the keyboard (Ctrl+M, Alt+H), remembered on quit:"
printf 'history-limit = 200\n' > "$XDG_CONFIG_HOME/calculator/settings"
start
wait_focus
wtype -M ctrl -k m -m ctrl
sleep 0.2
wtype -M alt -k h -m alt
sleep 0.2
type_line "ff and 3c"
type_line "dead<<10"
wait_focus
wtype -M ctrl -k q -m ctrl
stopped || { echo "  FAIL: Ctrl+Q did not quit"; exit 1; }
grep -v '^#' "$file" | tail -2 | cut -f2- | sed 's/^/  /'
tail -1 "$file" | grep -q $'prog\thex\tdead<<10\tDEAD 0000' || { echo "  FAIL: programmer entry"; exit 1; }
grep -q 'mode = prog' "$state/calculator/state" && grep -q 'base = hex' "$state/calculator/state" \
    || { echo "  FAIL: mode and base not remembered"; cat "$state/calculator/state"; exit 1; }
echo "  state: $(grep -E '^(mode|base|word-bits|signed)' "$state/calculator/state" | tr '\n' ' ')"
echo "ok"

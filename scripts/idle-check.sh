#!/usr/bin/env bash
# Checks that the calculator does nothing while you do nothing:
#   1. after typing and a few results, the process uses no CPU,
#   2. with reduce motion on, no animation runs at all.
# Uses throwaway XDG directories. Needs Hyprland (hyprctl) and wtype; keys
# are sent only after hyprctl confirms the calculator has focus.
set -euo pipefail

bin=${1:-"$(dirname "$0")/../target/release/calculator"}
class=dev.incog.calculator
tmp=$(mktemp -d)
export XDG_STATE_HOME=$tmp/state XDG_CONFIG_HOME=$tmp/config CALCULATOR_TRACE=1
log=$tmp/log

focused() { hyprctl activewindow -j | grep -q "\"class\": \"$class\""; }
wait_focus() {
    for _ in $(seq 40); do focused && return 0; sleep 0.1; done
    echo "calculator never got focus; not sending keys" >&2
    exit 1
}
type_line() { wait_focus; wtype -d 12 "$1" -k Return; sleep 0.2; }
app_pid() { pgrep -x calculator-app; }
# Wait for the process to exit, so the next launch does not hand off to it.
gone() { for _ in $(seq 50); do kill -0 "$1" 2>/dev/null || return 0; sleep 0.1; done; return 1; }
# utime + stime in clock ticks (1/100 s)
ticks() { awk '{print $14 + $15}' "/proc/$1/stat"; }

if pgrep -x calculator-app >/dev/null; then
    echo "a calculator is already running; quit it first (Ctrl+Q)" >&2
    exit 1
fi
trap 'pkill -x calculator-app 2>/dev/null || true; rm -rf "$tmp"' EXIT

run() {
    "$bin" 2>"$log" &
    sleep 0.8
    wait_focus
    type_line "12*7"
    wait_focus
    wtype -k Return        # repeat: the odometer
    sleep 0.2
    type_line "1/0"        # error: the shake
    wait_focus
    wtype -k Escape        # an error keeps its input for fixing; clear it
    sleep 0.2
    type_line "sin(30)"
}

echo "CPU while idle, animations on:"
run
pid=$(app_pid)
# The history is saved 1.5 s after the last calculation; start after that.
sleep 2
before=$(ticks "$pid")
sleep 5
after=$(ticks "$pid")
echo "  $((after - before)) ticks of CPU in 5 s idle (1 tick = 10 ms)"
echo "  animations run: $(grep -c '^anim ' "$log")"
grep '^anim ' "$log" | sed 's/^/    /'
kill -TERM "$pid"; gone "$pid"
[[ $((after - before)) -le 1 ]] || { echo "  FAIL: busy while idle"; exit 1; }

echo "reduce motion on:"
mkdir -p "$XDG_CONFIG_HOME/calculator"
echo 'reduce-motion = true' > "$XDG_CONFIG_HOME/calculator/settings"
run
n=$(grep -c '^anim ' "$log" || true)
echo "  animations run: $n"
pid=$(app_pid)
kill -TERM "$pid"; gone "$pid"
[[ $n == 0 ]] || { echo "  FAIL"; exit 1; }
echo "ok"

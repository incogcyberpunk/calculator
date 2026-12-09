#!/usr/bin/env bash
# Checks the hide-on-close lifecycle against a real compositor:
#   1. reopening a running instance is fast,
#   2. closing the window leaves the process running,
#   3. a hidden window ends the process after the idle time.
#
# Needs Hyprland (hyprctl) and wtype. Keys are only sent after hyprctl confirms
# the calculator has keyboard focus, so nothing lands in another window.
set -euo pipefail

bin=${1:-"$(dirname "$0")/../target/release/calculator"}
class=dev.incog.calculator
idle=4

focused() { hyprctl activewindow -j | grep -q "\"class\": \"$class\""; }
mapped() { hyprctl clients -j | grep -q "\"class\": \"$class\""; }

# Escape until the window is gone. wtype's virtual keyboard sometimes loses
# the first key sent right after the window maps, so confirm and retry.
press_escape() {
    for _ in $(seq 30); do
        if focused; then
            wtype -k Escape
            sleep 0.3
            mapped || return 0
        else
            sleep 0.1
        fi
    done
    echo "could not close the window with Escape" >&2
    return 1
}

if pgrep -x calculator-app >/dev/null; then
    echo "a calculator is already running; quit it first (Ctrl+Q)" >&2
    exit 1
fi

CALCULATOR_IDLE_SECS=$idle "$bin" 2>/tmp/calculator-check.log &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
sleep 1

echo "relaunch while shown (launcher asks the running window over D-Bus):"
for _ in 1 2 3 4 5; do
    t0=$EPOCHREALTIME
    "$bin"
    t1=$EPOCHREALTIME
    awk -v a="$t0" -v b="$t1" 'BEGIN {printf "  %.1f ms\n", (b - a) * 1000}'
done

echo "reopen, measured inside the running process:"
for _ in 1 2 3 4 5; do
    "$bin" --measure-reopen | sed 's/^/  /'
    sleep 0.3
done

echo "close with Escape:"
press_escape
if kill -0 $pid 2>/dev/null; then echo "  hidden, process still running: ok"; else echo "  FAIL: exited on close"; exit 1; fi

echo "relaunch while hidden:"
t0=$EPOCHREALTIME
"$bin"
t1=$EPOCHREALTIME
awk -v a="$t0" -v b="$t1" 'BEGIN {printf "  second process done in %.1f ms\n", (b - a) * 1000}'
sleep 0.5
if mapped; then echo "  window back: ok"; else echo "  FAIL: window did not come back"; exit 1; fi
press_escape
echo "wait ${idle}s hidden:"
sleep $((idle + 2))
if kill -0 $pid 2>/dev/null; then echo "  FAIL: still running"; exit 1; else echo "  exited after the idle time: ok"; fi
trap - EXIT

echo "Ctrl+Q quits at once:"
"$bin" 2>>/tmp/calculator-check.log &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
sleep 1
for _ in $(seq 30); do
    focused && break
    sleep 0.1
done
focused || { echo "  calculator never got focus; not sending keys" >&2; exit 1; }
wtype -M ctrl -k q -m ctrl
sleep 0.5
if kill -0 $pid 2>/dev/null; then echo "  FAIL: still running"; exit 1; else echo "  exited: ok"; fi
trap - EXIT
grep -v '^$' /tmp/calculator-check.log | sed 's/^/  stderr: /' || true

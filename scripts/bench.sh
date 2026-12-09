#!/usr/bin/env bash
# Cold-start benchmark. Runs the release binary N times with --measure, which
# opens a window, reports main() to first painted frame, VmRSS and CPU time
# used so far, then exits. Also times each whole process from outside.
#
#   scripts/bench.sh [runs] [binary]
#
# Wall time moves a lot when other programs are busy; CPU time barely does,
# so compare builds by CPU time and quote wall time from a quiet machine.
#
# Renderers are interleaved (cairo, gl, cairo, gl, ...) when BENCH_RENDERERS
# lists more than one, so slow drift on the machine hits both equally.
set -euo pipefail

runs=${1:-10}
bin=${2:-"$(dirname "$0")/../target/release/calculator"}
read -ra renderers <<<"${BENCH_RENDERERS:-cairo}"

[[ -x $bin ]] || { echo "build first: cargo build --release" >&2; exit 1; }

median() { sort -n | awk '{a[NR]=$1} END {if (NR%2) print a[(NR+1)/2]; else printf "%.1f\n", (a[NR/2]+a[NR/2+1])/2}'; }

declare -A frame rss cpu wall
for ((i = 0; i < runs; i++)); do
    for r in "${renderers[@]}"; do
        t0=$EPOCHREALTIME
        out=$(GSK_RENDERER=$r "$bin" --measure 2>/dev/null)
        t1=$EPOCHREALTIME
        frame[$r]+="$(sed -E 's/first frame ([0-9.]+) ms.*/\1/' <<<"$out") "
        rss[$r]+="$(sed -E 's/.*rss ([0-9.]+) MB.*/\1/' <<<"$out") "
        cpu[$r]+="$(sed -E 's/.*cpu ([0-9]+) ms.*/\1/' <<<"$out") "
        wall[$r]+="$(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.1f", (b - a) * 1000}') "
    done
done

col() { tr ' ' '\n' <<<"$1" | grep . | median; }
printf '%-8s %18s %10s %10s %20s\n' renderer "first frame (ms)" "cpu (ms)" "rss (MB)" "process wall (ms)"
for r in "${renderers[@]}"; do
    printf '%-8s %18s %10s %10s %20s\n' "$r" "$(col "${frame[$r]}")" "$(col "${cpu[$r]}")" \
        "$(col "${rss[$r]}")" "$(col "${wall[$r]}")"
done
echo "medians of $runs runs; load average $(cut -d' ' -f1 /proc/loadavg)"

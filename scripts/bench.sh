#!/usr/bin/env bash
# Cold-start benchmark. Runs the release binary N times with --measure, which
# opens a window, reports main()->first painted frame and VmRSS, then exits.
# Also times each whole process from outside (start to exit).
#
#   scripts/bench.sh [runs] [binary]
#
# Renderers are interleaved (cairo, gl, cairo, gl, ...) when BENCH_RENDERERS
# lists more than one, so slow drift on the machine hits both equally.
set -euo pipefail

runs=${1:-10}
bin=${2:-"$(dirname "$0")/../target/release/calculator"}
renderers=(${BENCH_RENDERERS:-cairo})

[[ -x $bin ]] || { echo "build first: cargo build --release" >&2; exit 1; }

median() { sort -n | awk '{a[NR]=$1} END {if (NR%2) print a[(NR+1)/2]; else printf "%.1f\n", (a[NR/2]+a[NR/2+1])/2}'; }

declare -A frame rss wall
for ((i = 0; i < runs; i++)); do
    for r in "${renderers[@]}"; do
        t0=$EPOCHREALTIME
        out=$(GSK_RENDERER=$r "$bin" --measure)
        t1=$EPOCHREALTIME
        f=$(sed -E 's/first frame ([0-9.]+) ms.*/\1/' <<<"$out")
        m=$(sed -E 's/.*rss ([0-9.]+) MB.*/\1/' <<<"$out")
        w=$(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.1f", (b - a) * 1000}')
        frame[$r]+="$f "
        rss[$r]+="$m "
        wall[$r]+="$w "
    done
done

printf '%-8s %18s %14s %20s\n' renderer "first frame (ms)" "rss (MB)" "process wall (ms)"
for r in "${renderers[@]}"; do
    printf '%-8s %18s %14s %20s\n' "$r" \
        "$(tr ' ' '\n' <<<"${frame[$r]}" | grep . | median)" \
        "$(tr ' ' '\n' <<<"${rss[$r]}" | grep . | median)" \
        "$(tr ' ' '\n' <<<"${wall[$r]}" | grep . | median)"
done
echo "medians of $runs runs"

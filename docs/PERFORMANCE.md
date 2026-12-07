# Performance

Measured on an i5-1235U with Iris Xe graphics under Hyprland, on AC power with
the `performance` governor. `scripts/bench.sh` runs the release binary with
`--measure`, which reports the time from the start of `main` to the first
painted frame and the resident memory (VmRSS) at that moment. It also times the
whole process from outside. Every figure is the median of 10 runs, with
renderers interleaved.

## Baseline: empty 440×620 window (task 1)

| Renderer | First frame | RSS | Process start to exit |
|---|---|---|---|
| cairo | 58.2 ms | 45.6 MB | 94.0 ms |
| gl | 106.7 ms | 77.5 MB | 146.7 ms |

The cairo result matches nepali-patro's finding: for a small window, creating a
GL context costs more than GPU drawing saves, and it adds about 32 MB. The app
sets `GSK_RENDERER=cairo` unless you set the variable yourself.

The very first run after a build was about 120 ms because GTK's libraries were
not yet in the page cache. Later runs are the numbers above.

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

## Full scientific UI (task 4)

| | First frame | CPU to first frame | RSS |
|---|---|---|---|
| Empty window (task 1 build) | 74.5 ms | | 45.6 MB |
| Full UI | 164.8 ms | 200 ms | 58.7 MB |

Both rows were measured while a browser kept the load average above 3, so the
wall times are higher than on a quiet machine; the empty window measured 58 ms
quiet. CPU time is the better comparison between builds because competing
programs barely change it. It is higher than wall time because GTK and
fontconfig work on more than one thread.

Building the widgets takes under 3 ms. Almost all of the added time goes to
resolving styles and loading fonts during the first layout. Interleaved A/B
runs with stylesheet variants, CPU time to first frame:

| Stylesheet | CPU | Wall |
|---|---|---|
| Nine font sizes (first draft) | 310 ms | 259 ms |
| Four font sizes (shipped) | 230 ms | 174 ms |
| No font rules at all | 190 ms | 135 ms |
| No stylesheet | 170 ms | 125 ms |

Each distinct font size and weight makes Pango load and shape a new font
instance, so the stylesheet now uses four sizes: 13 px for header controls,
15 px for the tape and function keys, 21 px for the input, digits and
operators, and 46 px for the result. Merging the remaining weights saved
another 10 ms or less, within noise, so the weights stayed.

Tested and rejected:

- Removing the icons (`edit-clear-symbolic`, `open-menu-symbolic`): no change.
- Removing the window controls or the custom titlebar: within noise.
- A fontconfig configuration listing only Adwaita Sans: slower (120 ms
  against 86 ms), because it has no usable cache and has to build one.
- Forcing the simple input method module: no change.
- Dropping `color-mix()` or replacing CSS variables with literal colours: no
  change.

The keypad accounts for most of the rest. Without it the first frame came in
84 ms earlier, because 35 buttons each need their label laid out.

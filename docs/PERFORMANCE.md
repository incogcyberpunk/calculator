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

## Reopening (task 5)

Closing the window hides it and the process stays, so launching again only has
to show the window. `scripts/lifecycle-check.sh` measures this against
Hyprland:

| | Time |
|---|---|
| `calculator` while the window is open or hidden, start to exit | 3.7–5.9 ms |
| Inside the running process, request to first painted frame | 5.4–7.8 ms |
| RSS while hidden | 58.6 MB |
| RSS while shown | 59.0 MB |

The window keeps almost all of its memory while hidden. The process returns it
by exiting after 10 minutes hidden; Ctrl+Q exits at once.

### Why there are two binaries

The first version handed a second launch to the running instance through
GApplication, which took 28–45 ms. Almost none of that was D-Bus: an empty C
program that only links GTK takes 26.9 ms to start and exit, against 2.5 ms
for one that links GIO alone. GTK pulls in 113 shared libraries, ICU's 33 MB
data library among them, and runs their constructors before `main`.

So `calculator` is a small launcher that links GIO and the math engine but not
GTK. With no arguments it calls `org.freedesktop.Application.Activate` on
`dev.incog.calculator`; if nobody owns that name it replaces itself with
`calculator-app`, the GTK program, which sits next to it. `--eval` and
`--help` are answered by the launcher without starting GTK. Every other flag
goes to `calculator-app`.

`CALCULATOR_TRACE=1 calculator` prints where a launch spent its time, and in
`calculator-app` it logs each lifecycle step.

## Animation (task 9)

Every animation is a frame-clock tick callback that removes itself when it
ends. `CALCULATOR_TRACE=1` prints each one with its frame count and the gaps
between frames; the screenshot run checks that none is left running.
`scripts/idle-check.sh` types a few calculations through Hyprland and then
measures the process's CPU time while nothing happens:

| | Result |
|---|---|
| CPU over 5 s idle, after typing, results, a repeat and an error | 0 ticks (under 10 ms) |
| Animations that run with reduce motion on | 0 |
| Frame gaps during typing, after the first two results | 16.7 ms (60 fps) |
| Frame gaps during the first two results after a start | some 33 ms |
| Commit handler, Enter to animation start | 4.6–5.6 ms |

The first results after a start pay for glyphs and styles that are not cached
yet, which costs a frame or two. Later ones run at the display's 60 Hz.
Cairo and GL dropped the same frames in a comparison run (worst gap 50–67 ms
for both, all in the first frame of an animation), so the app stays on cairo
for its faster start and smaller footprint.

### The blinking caret

The first idle measurement found the window repainting 60 times a second for
10 seconds after every key press, about 3% CPU. GTK 4 fades the text caret in
and out on the frame clock rather than toggling it. The app turns blinking off
for its own process (`gtk-cursor-blink`), and the solid caret costs nothing.
Idle frames dropped from 60 per second to none.

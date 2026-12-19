# calculator

A scientific and programmer calculator for Linux, in GTK 4 and Rust. It
reopens in about 4 ms, uses no CPU while you are not touching it, and gets
out of the way when you are done.

<table>
<tr>
<td><img src="docs/review/03-result.png" width="300" alt="Scientific mode with a tape of past results"></td>
<td><img src="docs/review/14-prog-result.png" width="300" alt="Programmer mode showing a value in hex, decimal, octal and binary"></td>
</tr>
</table>

## What it does

Arithmetic is exact. `0.1+0.2` is `0.3`, `0.1+0.2-0.3` is `0`, and `1/3×3` is
`1`, because `+ − × ÷` and `%` work in 28-digit decimal. Functions such as
`sin` and `log` use floating point and are shown to 15 digits. Numbers past
about 7.9×10²⁸ switch to floating point.

You can type whole expressions. The result previews as you type, and errors
wait until you press Enter. The rules follow GNOME Calculator: `2π` is `2×π`,
`1/2π` is `1/(2π)`, `-2^2` is `−4`, `2^3^2` is `512`, `50+10%` is `55` and
`50×10%` is `5`. Pressing `=` again repeats the last operation, and typing an
operator right after a result continues from it.

Past calculations scroll up above the input like a paper tape. Click a row to
insert its result, or press Up and Down to bring back its expression. The last
200 are saved; the number is a setting. Ctrl+L clears the tape and keeps the
history.

The whole history, grouped by day and searchable, sits beside the calculator
when the window is at least 760 pixels wide, as it is in a tile. The clock
button in the header opens the same list as a popover at any width. Ctrl+H
hides or shows the side panel, or opens the popover in a narrower window.

Programmer mode (Ctrl+M) works on 8, 16, 32 or 64-bit integers, signed or
unsigned. It shows the value in hex, decimal, octal and binary at once, or as a
grid of bits you can click. It has AND, OR, XOR, NOT, shifts and mod, and keys
for digits the current base does not have are disabled. The keys turn peach
in this mode and blue in scientific mode.

Results land with a small spring, a repeated `=` rolls the changed digits like
an odometer, errors shake once, and new tape rows glide up. Everything stops
when the window is still. Turn on Reduce motion in settings, or turn off
animations for your desktop, and changes show at once.

## Install

You need GTK 4.16 or newer and Rust 1.92 or newer to build. gtk4-layer-shell
is optional and only needed for `--popup`.

```bash
sudo pacman -S --needed gtk4 gtk4-layer-shell rust
git clone <this repository> ~/Projects/calculator
~/Projects/calculator/install.sh
```

`install.sh` builds a release binary and installs three files:
`~/.local/bin/calculator`, `~/.local/bin/calculator-app` and
`~/.local/share/applications/dev.incog.calculator.desktop`. Running it again
replaces the same three files. Without gtk4-layer-shell it builds without
`--popup`; `./install.sh --no-popup` does that on purpose.

## Use it

`calculator` opens the window, or brings back the one already running.
Closing it only hides it, so the next launch is instant. After 10 minutes
hidden the process saves and exits; Ctrl+Q exits at once.

`calculator --popup` opens it as a popup in the top-right corner, under the
bar, and running it again closes it. That makes it a good fit for a waybar
click or a keybind. A plain `calculator` turns the popup back into the window
and keeps what you typed. On X11 and on GNOME, which have no layer shell,
`--popup` toggles the ordinary window instead.

`calculator --eval "sin(30)+2π"` prints the result and exits without opening
a window. Add `--angle rad` for radians.

| Key | | Key | |
|---|---|---|---|
| `Enter` `=` | evaluate, or repeat | `Esc` | clear the line, then close |
| `Backspace` | delete; takes `sin(` whole | `Ctrl+Backspace` | clear the line |
| `Up` `Down` | earlier expressions | `Ctrl+C` | copy the result |
| `Ctrl+M` | scientific / programmer | `Ctrl+D` | degrees / radians |
| `Alt+H` `D` `O` `B` | base, in programmer mode | `Ctrl+B` | bit grid |
| `Ctrl+L` | clear the tape, keep the history | `Ctrl+H` | history panel or popover |
| `Ctrl+,` | settings | `Ctrl+W` / `Ctrl+Q` | hide / quit |

Typing on the keyboard briefly presses the matching key on screen.

## Hyprland and waybar

Hyprland tiles the calculator like any other window. To float it instead, add
this to `~/.config/hypr/conf/windowrule.lua`:

```lua
-- Float the calculator and centre it
hl.window_rule({
	name = "calculator-float",
	match = {
		class = "dev.incog.calculator",
	},
	float = true,
	center = true,
	rounding = 15,
	border_color = "#89b4fa",
})
```

A keybind in `~/.config/hypr/conf/keybindings/appKeybinds.lua`; pick any free
key:

```lua
hl.bind("SUPER + K", hl.dsp.exec_cmd("~/.local/bin/calculator --popup"))
```

A waybar module in `~/.config/waybar/modules.json`, added to one of your
`modules-*` lists as `"custom/calculator"`:

```json
"custom/calculator": {
    "format": "󰃬",
    "tooltip": false,
    "on-click": "~/.local/bin/calculator --popup",
    "on-click-right": "~/.local/bin/calculator"
}
```

## Fast, and measured

Measured on an i5-1235U under Hyprland. The method and the full numbers are
in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

| | |
|---|---|
| Cold start to first frame | 120 to 165 ms |
| Launch while running (window or `--popup`) | 3 to 6 ms |
| Memory while open or hidden | about 59 MB |
| CPU while idle | none measured over 5 s |

`calculator` is a small launcher that loads GIO but not GTK. When the app is
already running it asks it over D-Bus to show itself and exits; otherwise it
starts `calculator-app`. GTK draws with its cairo renderer, which started
faster and used 32 MB less than GL for this window. The text caret does not
blink, because GTK's caret animation repaints the window 60 times a second.

## Files

| Path | What |
|---|---|
| `~/.local/state/calculator/history` | the tape, tab-separated, oldest first |
| `~/.local/state/calculator/state` | mode, base and word size, saved on exit |
| `~/.config/calculator/settings` | reduce motion, starting angle unit, history limit |

All three are plain text. Writes replace a file in one step, so a crash
leaves the old one intact. A file that cannot be read or written never stops
the calculator; it carries on from memory and says why on stderr.

## Limits

- Copied results stay on the clipboard only while the app runs, unless a
  clipboard manager such as cliphist keeps them.
- The popup sits in the top-right corner and cannot be dragged.
- Programmer mode is integers only. Switching to it drops a fraction, and a
  value too wide for the word size wraps; both show a notice.
- The first result or two after a cold start can drop a frame or two of
  animation while fonts are cached.
- The DEG/RAD button changes the angle unit for the current run only. Every
  start uses the unit from settings, degrees unless you change it.

## Development

```bash
cargo test                       # engine, session, store and motion: 76 tests
scripts/bench.sh                 # cold start, CPU and memory
scripts/lifecycle-check.sh       # hide, reopen and idle exit, against Hyprland
scripts/persistence-check.sh     # history, settings and state across restarts
scripts/popup-check.sh           # --popup toggling and window/popup handover
scripts/idle-check.sh            # no CPU while idle, no animation with reduce motion
calculator --screenshot docs/review
```

The check scripts use throwaway XDG directories, so they never touch your own
history or settings. They type with wtype only after hyprctl reports that the
calculator has focus. `CALCULATOR_TRACE=1` logs launches, the lifecycle and
every animation's frame timing.

## License

[GNU General Public License v3.0](LICENSE).

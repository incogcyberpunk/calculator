#!/usr/bin/env bash
# Build and install for the current user:
#   ~/.local/bin/calculator           the launcher you run
#   ~/.local/bin/calculator-app       the GTK app it starts
#   ~/.local/share/applications/dev.incog.calculator.desktop
#
# Running it again rebuilds and replaces the same three files, nothing else.
# A calculator that is already running keeps the old version until it quits
# (Ctrl+Q, or 10 minutes hidden).
#
#   ./install.sh               build with popup support
#   ./install.sh --no-popup    build without gtk4-layer-shell
set -euo pipefail

cd "$(dirname "$0")"
bin=${XDG_BIN_HOME:-$HOME/.local/bin}
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications

features=()
if [[ ${1:-} == --no-popup ]]; then
    features=(--no-default-features)
elif ! pkg-config --exists gtk4-layer-shell-0; then
    echo "gtk4-layer-shell not found; building without --popup" >&2
    features=(--no-default-features)
fi

cargo build --release --locked "${features[@]}"

install -Dm755 target/release/calculator "$bin/calculator"
install -Dm755 target/release/calculator-app "$bin/calculator-app"

# Launchers do not search PATH reliably, so the entry names the binary in full.
mkdir -p "$apps"
sed "s|^Exec=calculator|Exec=$bin/calculator|" data/dev.incog.calculator.desktop > "$apps/dev.incog.calculator.desktop"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$apps" || true
fi

echo "installed $bin/calculator, $bin/calculator-app and $apps/dev.incog.calculator.desktop"
case ":$PATH:" in
    *":$bin:"* | *":$bin/:"*) ;;
    *) echo "note: $bin is not on your PATH" >&2 ;;
esac

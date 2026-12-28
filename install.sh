#!/usr/bin/env bash
# marta installer. One command: sudo ./install.sh
# Writes the floor image, installs the marta CLI, runs the first-run wizard.
set -euo pipefail

PREFIX=${PREFIX:-/opt/marta}
FLOOR=$PREFIX/floor.raw
SIZE=${SIZE:-8G}
REPO=$(cd "$(dirname "$0")" && pwd)

say() { printf '\033[1;36m== %s\033[0m\n' "$*"; }

[ "$(id -u)" = 0 ] || { echo "run as root: sudo ./install.sh"; exit 1; }

say "1/5 floor image"
mkdir -p "$PREFIX"
if [ ! -f "$FLOOR" ]; then
  bash "$REPO/build-floor.sh" "$FLOOR" "$SIZE"
else
  echo "floor already at $FLOOR, keeping it"
fi

say "2/5 marta CLI"
if command -v cargo >/dev/null 2>&1; then
  (cd "$REPO/tx" && cargo build --release)
  install -m755 "$REPO/tx/target/release/marta" /usr/local/bin/marta
else
  echo "cargo missing; install rustup then re-run" >&2; exit 1
fi

say "3/5 model"
if command -v ollama >/dev/null 2>&1; then
  ollama pull qwen2.5:7b-instruct-q4_K_M || true
else
  echo "ollama missing; install it then: ollama pull qwen2.5:7b-instruct-q4_K_M"
fi

say "4/5 first-run wizard"
marta wizard || true

say "5/5 done"
echo "marta installed. Speak to it: marta"
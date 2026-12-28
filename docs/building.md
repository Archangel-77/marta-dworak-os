# Building and releasing

The image builders target a **Debian 13 (trixie) WSL2 root** (or equivalent
Debian host) with the host kernel matching the floor's kernel package.

## Host packages

```bash
sudo apt-get update
sudo apt-get install -y debootstrap qemu-system-x86 qemu-utils ovmf \
  grub2-common grub-efi-amd64-bin grub-pc-bin dosfstools mtools xorriso \
  squashfs-tools busybox-static cpio
```

Rust is expected at `/root/.cargo/bin`; `build-floor.sh` runs `cargo build
--release` if the release binaries are missing. The default graphical layer
needs `gcc` and `libgtk-4-dev` (`pkg-config gtk4`) on the build host, and
installs KDE Plasma 6, KWin Wayland, SDDM, and the GTK4 shell into the floor
automatically. Use `MARTA_GUI=off` for a text-only floor; see [gui.md](gui.md).
The local microphone/TTS layer is opt-in with `MARTA_VOICE=1` plus local
`MARTA_WHISPER_BIN`/`MARTA_STT_MODEL`/`MARTA_PIPER_BIN`/`MARTA_TTS_MODEL`
paths (and optional OmniVoice Polish-accented-English variables); see
[voice.md](voice.md). Basic networking (NetworkManager, Plasma applet,
systemd-resolved, Wi-Fi firmware/tools) is enabled by default; use
`MARTA_NETWORK=off` to omit it; see [network.md](network.md).
Graphical builds also install Thunderbird, official Google Chrome (downloaded
from Google or supplied via `MARTA_CHROME_DEB`, optional
`MARTA_CHROME_SHA256`), Haruna/yt-dlp/ffmpeg/mpv, and the full LibreOffice
suite with KDE integration, Polish language support, dictionaries, and fonts;
use `MARTA_APPS=off` to skip them; see [apps.md](apps.md). The daily-driver
extras (PipeWire, PowerDevil/UPower, Bluetooth, CUPS, KDE daily apps, nftables
firewall, unattended upgrades, restic backup, fwupd, locales, Orca, offline
help) are enabled by default and can be skipped with `MARTA_EXTRAS=off`; see
[daily-driver.md](daily-driver.md).

## Normal build

```bash
./build-floor.sh   # floor.raw -> /opt/marta/floor.raw
./build-iso.sh     # /opt/marta/marta.iso
./build-usb.sh     # /opt/marta/marta-usb.img (+ copy instructions)
./check-os.sh      # QEMU BIOS + UEFI checks (overlay; source untouched)
./release.sh vX.Y.Z  # assemble dist/, SHA256SUMS, release notes
```

`Makefile` wraps these as `make test|harness|floor|iso|usb|check|release`.

## Air-gapped / offline build

1. Pre-install the host packages and Rust toolchain.
2. On a connected machine, fetch the Debian packages (`apt-get --download-only`
   or `apt-cacher-ng`) and model blobs; copy the apt cache into the build host
   and point `debootstrap`/apt at it (`file://` mirror or `MARTA_OLLAMA_MODELS`
   containing the reduced model store).
3. Build floor/ISO/USB offline. The reduced model is copied from
   `/usr/share/ollama/.ollama/models` (or `$MARTA_OLLAMA_MODELS`). Set
   `MARTA_FULL_MODEL=1` while running `build-floor.sh` to bundle the 7B tag
   (`library/qwen2.5/7b-instruct-q4_K_M`) when it exists on the host; otherwise
   the image ships the reduced model only and falls back automatically.
4. For the optional full model on an offline target: copy the GGUF to USB and
   run `MARTA_MODEL_SHA256=<hex> marta model import /path/model.gguf`.

## Performance baseline

`./scripts/benchmark.sh --save-baseline docs/performance-baseline.txt` records
local metrics; `--check docs/performance-baseline.txt` fails on regressions
beyond `MARTA_BENCH_FACTOR` (default 3) + `MARTA_BENCH_SLACK_MS` (default 250).
CI runs the same check against the committed baseline and uploads the report.

## CI and release workflow

- `.github/workflows/ci.yml`: format, clippy, tests, no-model harness, release
  build, shell syntax/shellcheck; optional manual QEMU TCG smoke test with a
  prebuilt floor URL.
- `.github/workflows/release.yml`: tag `v*` runs on a self-hosted runner
  labelled `marta-builder` (the Debian/WSL build host), runs
  `./release.sh <tag> --build`, and publishes ISO/USB/checksums/changelog.

Set `MARTA_GPG_KEY` on the builder to produce a detached armored GPG
signature for `SHA256SUMS`.

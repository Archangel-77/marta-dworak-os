# Building and releasing

The image builders target a **Debian 13 (trixie) WSL2 root** (or equivalent
Debian host) with the host kernel matching the floor's kernel package.

## Host packages

```bash
sudo apt-get update
sudo apt-get install -y debootstrap qemu-system-x86 qemu-utils ovmf \
  grub2-common grub-efi-amd64-bin grub-pc-bin dosfstools mtools xorriso \
  squashfs-tools busybox-static cpio pigz zstd \
  cryptsetup-bin dmsetup exfatprogs ntfs-3g
```

`cryptsetup-bin`/`dmsetup`/`blkid` are needed by `build-iso.sh` to include
LUKS tooling in the installer initrd (encrypted-root installs, SEC1).
`exfatprogs` and `ntfs-3g` provide the host `mkfs.exfat`/`mkfs.ntfs` tools that
`check-os.sh` uses to build the virtual USB filesystem images for the W10 VM
checks. `swtpm` and OVMF are needed for the TPM/Secure Boot QEMU tests.

The local model runtime and reduced model are copied from the build host:
install Ollama (`/usr/local/bin/ollama` plus `/usr/local/lib/ollama`) and pull
`qwen2.5:0.5b` into `/root/.ollama/models` or `/usr/share/ollama/.ollama/models`
(or point `MARTA_OLLAMA_MODELS` at an existing store). Without it the floor
still boots, but `ollama.service`, the daemon model checks, and
`check-os.sh` model assertions fail.

Rust is expected at `/root/.cargo/bin` (or on `PATH`); `build-floor.sh` always
runs `cargo build --release` and fails the build if it fails. The default graphical layer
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

### Rebuild speedups

- **Apt package/list cache:** `build-floor.sh` bind-mounts persistent caches
  from `/var/cache/marta-apt/archives` and `/var/cache/marta-apt/lists`
  (override with `MARTA_APT_CACHE`) so packages are not re-downloaded on every
  rebuild. Google Chrome is cached at
  `/var/cache/marta-apt/google-chrome-stable_current_amd64.deb` (override with
  `MARTA_CHROME_CACHE` or `MARTA_CHROME_DEB`).
- **Fast/parallel floor compression:** `build-iso.sh` uses `pigz -3 -p <nproc>`
  when installed (otherwise `gzip -6`) and reuses `/opt/marta/floor.raw.gz` via a
  hardlink when it is newer than `floor.raw` (override with
  `MARTA_FLOOR_GZ_CACHE`). ISO staging lives under `/var/tmp`, not tmpfs.
- **Incremental Rust binaries:** the Cargo cache in `tx/target` is reused;
  only changed crates are recompiled.

## WSL2 GPU test profile

`scripts/marta-wsl` runs the language layer on WSL2 with the Windows GPU
(NVIDIA CUDA through `/dev/dxg` and `/usr/lib/wsl/lib`) without booting the
OS image. It starts Ollama if needed, uses an isolated state root
(`~/.local/state/marta-wsl` by default), and runs a `marta-daemon` plus the
`marta` CLI against it:

```bash
./scripts/marta-wsl status     # GPU, Ollama, loaded model, daemon, mode/model
./scripts/marta-wsl            # start the stack and open interactive `marta`
./scripts/marta-wsl say "write the word hello into note.txt"
./scripts/marta-wsl cli status # any marta subcommand
./scripts/marta-wsl shell      # bash with the test env exported
./scripts/marta-wsl gui        # GTK4 Marta shell window (WSLg)
./scripts/marta-wsl env        # eval "$(./scripts/marta-wsl env)" for manual runs
./scripts/marta-wsl stop       # stop daemon and the Ollama server it started
./scripts/marta-wsl reset --yes
```

If the checkout did not preserve the executable bit, run
`chmod +x scripts/marta-wsl` first (or invoke it with `bash`).

The default profile uses the reduced tier (`qwen2.5:0.5b`, pulled
automatically if missing); `--full` switches to `mode=normal` and uses
`qwen2.5:7b-instruct-q4_K_M` when present (`--pull` downloads it), otherwise
the binaries fall back to the reduced model. Requires Ollama installed on the
WSL host (`curl -fsSL https://ollama.com/install.sh | sh`) and the Windows
NVIDIA driver; `nvidia-smi` inside WSL confirms the GPU. Only this userspace
language stack sees the WSL GPU — the full OS image in QEMU/KVM has no GPU
passthrough and runs models on CPU.

## Secure Boot default

Builds default to `MARTA_SB_MODE=auto`, using the Debian Microsoft-signed
shim, Debian-signed GRUB, and Debian-signed kernel so UEFI Secure Boot works
with factory Microsoft keys and no enrollment. Build hosts need
`shim-signed` and `grub-efi-amd64-signed` (installed automatically by
`build-floor.sh`); use `MARTA_SB_MODE=off` for an unsigned image or the custom
`uki|shim|both` modes for custom keys. See [SECURE_BOOT.md](SECURE_BOOT.md).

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
`benchmark.sh` also reports `boot_ms` (from `systemd-analyze`), RSS for
Plasma/Chrome/Thunderbird/LibreOffice/Haruna when present, and optional
`voice_speak_ms` with `MARTA_BENCH_VOICE=1`; `_rss_kb` metrics are checked with
the same regression factor (slack 0). Update `docs/performance-baseline.txt`
from a Plasma VM run when changing the desktop stack. `benchmark.sh` matches
both `google-chrome`/`chrome` and `libreoffice.bin`/`soffice.bin` process comm
names. The 2026-12-30 W13 QEMU/KVM Plasma VM run metrics (boot ~13.3 s,
Plasma/KWin/Chrome/Thunderbird/LibreOffice/Haruna RSS) are recorded in
`todo.md`; the committed host-smoke baseline was intentionally left unchanged
because desktop RSS/boot values are VM- and hardware-specific.

## CI workflows and release verification

- `.github/workflows/ci.yml` runs Rust fmt/clippy/tests, GUI compile, shell
  syntax/shellcheck, benchmark smoke, and audit; it also has scheduled/manual
  self-hosted `qemu-build-smoke` (floor build + `check-os.sh`) and an optional
  artifact QEMU smoke.
- `.github/workflows/arch-ci.yml` runs `build-floor-machine.sh` + QEMU boot
  checks for ARM64/RISC-V (QEMU TCG on hosted `ubuntu-latest`, with
  `qemu-user-static`/binfmt for the cross-build); the W12 evidence in `todo.md`
  records the validated TCG build/boot timings and the no-EFI-GRUB caveat.
  A local copy of `build-floor-machine.sh` on an amd64 Debian host still
  needs `qemu-user-static` + registered `qemu-aarch64`/`qemu-riscv64` binfmt
  handlers.
- `.github/workflows/release.yml` builds on the `marta-builder` runner, signs
  when `MARTA_GPG_KEY` is configured, publishes `manifest.json`, `SBOM.json`,
  `THIRD_PARTY.md`, optional `*.asc`, and verifies the release directory. See
  [release-signing.md](release-signing.md) for key custody and offline update
  verification.

## CI and release workflow

- `.github/workflows/ci.yml`: format, clippy, tests, no-model harness, release
  build, shell syntax/shellcheck; optional manual QEMU TCG smoke test with a
  prebuilt floor URL.
- `.github/workflows/release.yml`: tag `v*` runs on a self-hosted runner
  labelled `marta-builder` (the Debian/WSL build host), runs
  `./release.sh <tag> --build`, and publishes ISO/USB/checksums/changelog.

Set `MARTA_GPG_KEY` on the builder to produce a detached armored GPG
signature for `SHA256SUMS`.

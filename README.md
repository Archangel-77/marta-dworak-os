# Marta Dworak

> *For the love of my life:*
>
> "Thank you for showing me how to walk again, on the path to the mountain..."

**Status:** built — the floor boots (BIOS + UEFI in QEMU), the transaction layer and `marta` CLI run, and `build-iso.sh` / `build-usb.sh` wrap the floor. `check-os.sh`: **79 passed / 0 failed** on the current rebuild, **66/66** with Secure Boot enabled (OVMF). LUKS2 root/home encryption with TPM 2.0 PCR 7 auto-unlock and automatic Secure Boot are validated in QEMU/KVM + swtpm. CI runs `cargo fmt --check`, `clippy -D warnings`, `cargo test`, the no-model harness, benchmark check, GTK4 shell build and ARM64/RISC-V image builds. Physical-hardware checklist: [HARDWARE_TEST.md](HARDWARE_TEST.md). Release: [v0.1.0](https://github.com/Archangel-77/marta-dworak-os/releases/tag/v0.1.0).

## Overview

A language-first operating system, named for my love of my life. Its core
interface is language: the default boot autologins through SDDM into KDE
Plasma 6 Wayland (KWin, HDR-capable) and starts a full-screen black/red GTK4
chat shell in the `marta` user session, where every change still goes through
the language transaction core. Plasma and System Settings remain underneath
for easy customization, while the serial/ttyS0 console and `marta` CLI remain
the text recovery path. The model speaks as her — see
[PERSONA.md](PERSONA.md). See [SPEC.md](SPEC.md) for the design.

## Tech Stack

- **Transaction layer:** Rust crate in `tx/` (resolver, persist, mode, gate, journal, variance) with an fsync'd JSONL journal, preconditions and rollback
- **System floor:** Debian 13, systemd units and targets, GRUB for BIOS and UEFI, Secure Boot through Debian-signed shim, GRUB and kernel
- **Storage and encryption:** GPT disk images, LUKS2 root/home with TPM 2.0 PCR 7 auto-unlock and recovery key
- **Desktop and shell:** KDE Plasma 6 Wayland with SDDM autologin, full-screen GTK4 chat shell, serial/ttyS0 recovery console and the `marta` CLI
- **Local model:** Ollama with a reduced `qwen2.5:0.5b` tier and an optional full `qwen2.5:7b-instruct-q4_K_M` tier; the floor boots with no model present
- **Build and validation:** Bash scripts (`build-floor.sh`, `build-iso.sh`, `build-usb.sh`, `check-os.sh`), QEMU/KVM with swtpm, GitHub Actions (`cargo fmt --check`, `clippy -D warnings`, `cargo test`, no-model harness, benchmark check, GTK4 shell build, ARM64/RISC-V image builds)

## Quick Start

Inside WSL2 Debian or any Debian 13 with root:

```bash
git clone https://github.com/Archangel-77/marta-dworak-os.git
cd marta-dworak-os

bash build-floor.sh                      # build /opt/marta/floor.raw and boot it in QEMU
cd tx && cargo test && cd ..             # transaction layer, CLI and model-flow tests
bash check-os.sh /opt/marta/floor.raw    # 79 QEMU checks, BIOS + UEFI
bash build-iso.sh                        # wrap the floor into /opt/marta/marta.iso
```

From the running system:

```bash
marta status                  # person, mode, model, queue, journal
marta log                     # transaction journal
marta revert                  # undo the last transaction
marta why                     # explain the last decision
```

The sections below cover the floor, installer ISO, USB image, crate tests and the full CLI reference.
## Layout

| Path | What |
|---|---|
| [SPEC.md](SPEC.md) | The specification — four layers, three invariants, decisions |
| [tx/](tx/) | The Rust crate: transaction layer, resolver, persist, mode, gate, journal, variance |
| [build-floor.sh](build-floor.sh) | Rebuilds the floor image from nothing |
| [build-iso.sh](build-iso.sh) | Wraps the floor image into a bootable installer ISO |
| [build-usb.sh](build-usb.sh) | Builds a GPT/FAT32 bootable USB installer image from the ISO |
| [install.sh](install.sh) | One-command installer: floor + CLI + model + wizard |
| [INSTALL.md](INSTALL.md) | Install and bare-metal USB instructions |
| [PERSONA.md](PERSONA.md) | The Marta Dworak covenant persona; inside the OS read it with `marta persona` or the GUI **Persona** button (installed at `/usr/share/marta/PERSONA.md`) |
| [docs/gui.md](docs/gui.md) | Graphical interface: Plasma 6 Wayland + SDDM + GTK4 shell, HDR, text fallback |
| [docs/odra.md](docs/odra.md) | Wrocław's Odra river tribute, inspired by Osoba Odra |
| [docs/voice.md](docs/voice.md) | Local push-to-talk microphone, whisper.cpp/Piper setup, `MARTA_VOICE=1` build flag |
| [docs/network.md](docs/network.md) | NetworkManager wired DHCP/Wi-Fi, systemd-resolved DNS, QEMU network checks |
| [docs/apps.md](docs/apps.md) | Desktop apps: Thunderbird, official Google Chrome, Haruna/yt-dlp/mpv/ffmpeg, LibreOffice |
| [docs/daily-driver.md](docs/daily-driver.md) | PipeWire audio, power/Bluetooth/printing, KDE daily apps, firewall, updates, backup, firmware, help |
| [HARDWARE_TEST.md](HARDWARE_TEST.md) | Physical-machine validation checklist |
| [LICENSE](LICENSE) | MIT license |

## Build the floor

Inside WSL2 Debian (or any Debian 13 with root):

```bash
bash build-floor.sh
```

Produces `/opt/marta/floor.raw` and boots it in QEMU. The image is a GPT disk
with GRUB installed for BIOS and UEFI, so it boots directly on bare metal and
when written by the installer ISO. The floor reaches `multi-user.target` with
SDDM autologin into Plasma Wayland and the Marta GTK4 shell (falling back to
the text console if the GUI layer is unavailable), a passwordless recovery
shell on ttyS0, and boots with no model present (invariant I2). Build with
`MARTA_GUI=off` for a text-only tty1 floor.

The floor includes the `ollama` runtime service and the reduced-tier model
`qwen2.5:0.5b` (auto-selected on CPU-only hardware). On accelerator hardware,
if `qwen2.5:7b-instruct-q4_K_M` is absent the system falls back to the bundled
reduced model and announces it; pull the full model when online with
`marta model full` (or place it in `/root/.ollama`). Without any available
model, `marta-daemon` stays active and queues utterances for replay.

## Build the installer ISO

```bash
apt-get install -y xorriso grub-pc-bin grub-efi-amd64-bin mtools cryptsetup-bin dmsetup util-linux
bash build-iso.sh
```

Writes `/opt/marta/marta.iso`. The installer writes the bootable GPT floor
image (GRUB for BIOS and UEFI) to the target disk; answering `y` to the LUKS
prompt (or passing `marta.encrypt=1`) encrypts the root/home partition with
TPM 2.0 PCR 7 auto-unlock and a printed recovery key, see
[docs/encryption.md](docs/encryption.md).

GPU layer: the floor includes Mesa Vulkan (`mesa-vulkan-drivers`, `libvulkan1`,
`vulkan-tools`) and GPU firmware for Intel/AMD (and NVIDIA GSP when available),
plus ollama's Vulkan runner, so Intel/AMD GPUs can accelerate the model via
Vulkan. Build with `MARTA_GPU_LAYER=off` to omit it, or `MARTA_CUDA=cuda_v12`
to bundle the NVIDIA CUDA runner (driver still required on the target).

## Build a USB stick image

```bash
bash build-usb.sh                    # /opt/marta/marta.iso -> /opt/marta/marta-usb.img
sudo dd if=/opt/marta/marta-usb.img of=/dev/sdX bs=4M status=progress conv=fsync
```

The USB image is GPT with a FAT32 ESP carrying GRUB (BIOS and UEFI), the
kernel, and the installer initrd. When booted from USB, the installer skips the
removable boot stick, lists internal disks >= 8 GiB as numbered entries, asks
you to choose a disk and type `YES` to confirm erasing it; pass
`marta.target=/dev/sdX` on the kernel command line to choose an exact target
unattended, or `marta.yes=1` to choose the first eligible disk without prompts
(add `marta.encrypt=1` for an encrypted unattended install).
Platform-specific USB writing is in
[INSTALL.md](INSTALL.md#writing-usb-on-windows-linux-macos).

## Build and test the crate

```bash
cd tx
cargo test                 # unit + CLI + model-flow tests
cargo run --bin harness    # no-model transaction harness
cargo run --bin daemon     # live: utterance -> transaction -> journal
```

The daemon uses local `ollama` (reduced `qwen2.5:0.5b` is bundled in the floor;
full `qwen2.5:7b-instruct-q4_K_M` is optional via `marta model full`).

## The marta CLI

See [docs/commands.md](docs/commands.md) for the full reference. Common
commands:

```bash
marta status                  # person, mode, model, queue, journal
marta mode cautious           # set/reduce vocabulary tier
marta model status            # model/backend/GPU diagnostics
marta bind set disk fast      # persistent binding
marta assert add exists:note.txt
marta log / history / explain
marta verify / export / import / prune
marta revert                  # undo last transaction
marta why / why-model         # explain last decision / model selection
marta upgrade <image>         # switch floor image, keep previous
```

## The three invariants

- **I1** — the model produces intent, never effect. Only the transaction layer touches the machine.
- **I2** — every state is reachable without the model.
- **I3** — the journal is the truth; if it disagrees with the system, the system reverts.

## Validation and license

- Automated QEMU checks: `bash check-os.sh /opt/marta/floor.raw` (BIOS + UEFI).
- Physical-machine checklist: [HARDWARE_TEST.md](HARDWARE_TEST.md); on-device
  report: `marta-doctor`; compatibility matrix:
  [docs/hardware-compatibility.md](docs/hardware-compatibility.md); reports:
  [docs/hardware-reports/](docs/hardware-reports/).
- Architecture and commands: [docs/architecture.md](docs/architecture.md),
  [docs/commands.md](docs/commands.md), demo:
  [docs/demo-session.md](docs/demo-session.md).
- Building/releasing/offline: [docs/building.md](docs/building.md),
  [INSTALL.md](INSTALL.md); Secure Boot signing: [docs/SECURE_BOOT.md](docs/SECURE_BOOT.md);
  TPM-bound LUKS state: [docs/encryption.md](docs/encryption.md).
- Contributing/security: [CONTRIBUTING.md](CONTRIBUTING.md),
  [SECURITY.md](SECURITY.md), [CHANGELOG.md](CHANGELOG.md); encryption and
  front-end boundaries: [docs/encryption.md](docs/encryption.md),
  [docs/plugin-boundary.md](docs/plugin-boundary.md); local telemetry:
  `scripts/benchmark.sh`; optional local push-to-talk voice:
  [docs/voice.md](docs/voice.md) and `scripts/voice-optin.sh`.
- License: [MIT](LICENSE).
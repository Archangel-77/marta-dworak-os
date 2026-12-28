# Marta Dworak

A language-only operating system, named for my love of my life. The only
interface is language; there is no shell, no desktop, no settings panel. The
model speaks as her — see [PERSONA.md](PERSONA.md). See [SPEC.md](SPEC.md) for
the design.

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
| [PERSONA.md](PERSONA.md) | The Marta Dworak covenant persona for the model |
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
a passwordless recovery shell on ttyS0/tty1, and boots with no model present
(invariant I2).

The floor includes the `ollama` runtime service and the reduced-tier model
`qwen2.5:0.5b` (auto-selected on CPU-only hardware). On accelerator hardware,
if `qwen2.5:7b-instruct-q4_K_M` is absent the system falls back to the bundled
reduced model and announces it; pull the full model when online with
`marta model full` (or place it in `/root/.ollama`). Without any available
model, `marta-daemon` stays active and queues utterances for replay.

## Build the installer ISO

```bash
apt-get install -y xorriso grub-pc-bin grub-efi-amd64-bin mtools
bash build-iso.sh
```

Writes `/opt/marta/marta.iso`. The installer writes the bootable GPT floor
image (GRUB for BIOS and UEFI) to the target disk.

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
removable boot stick and writes the floor to the first internal disk; pass
`marta.target=/dev/sdX` on the kernel command line to choose a different target.

## Build and test the crate

```bash
cd tx
cargo test          # 19 tests
cargo run --bin harness   # no-model transaction harness, 9 checks
cargo run --bin daemon    # live: utterance -> transaction -> journal
```

The daemon needs a local `ollama` serving `qwen2.5:7b-instruct-q4_K_M`.

## The marta CLI

```bash
cargo build --release --bin marta
./target/release/marta help     # all subcommands
./target/release/marta mode     # show/set mode tier
./target/release/marta revert   # undo last transaction
./target/release/marta log      # journal tail
./target/release/marta upgrade  # apply new floor image, keep previous
./target/release/marta why      # explain last decision
```

## The three invariants

- **I1** — the model produces intent, never effect. Only the transaction layer touches the machine.
- **I2** — every state is reachable without the model.
- **I3** — the journal is the truth; if it disagrees with the system, the system reverts.

## Validation and license

- Automated QEMU checks: `bash check-os.sh /opt/marta/floor.raw` (BIOS + UEFI).
- Physical-machine checklist: [HARDWARE_TEST.md](HARDWARE_TEST.md); on-device
  report: `marta-doctor`.
- License: [MIT](LICENSE).
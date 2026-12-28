# Hardware compatibility matrix

Only configurations actually exercised are listed as verified. Physical
x86-64 validation is tracked in [todo.md](../todo.md) item 1.1; add results
from reports in [docs/hardware-reports](hardware-reports/).

## Minimums

- **CPU:** x86-64 with BIOS or UEFI firmware (Secure Boot off for unsigned
  GRUB).
- **RAM:** 2 GiB minimum for reduced CPU mode; 8 GiB recommended for full 7B
  model (6+ GiB usable; memory limits in `ollama.service`).
- **Disk:** internal target disk at least 8 GiB (installer refuses smaller).
  The rebuilt full floor uses about 5.3 GiB of 7.9 GiB (71%); 16 GiB is
  recommended when adding full 7B models or local STT/TTS/OmniVoice models.
- **Boot media:** USB stick or DVD/ISO; USB image needs a device at least as
  large as `marta-usb.img`.

## Verified in QEMU (not a substitute for physical validation)

| Platform | Firmware | Storage | Network | Model/GPU | Result |
| --- | --- | --- | --- | --- | --- |
| QEMU x86-64 (KVM) | SeaBIOS | virtio-blk | none | CPU, qwen2.5:0.5b | Verified: floor boot, ISO/USB install, `check-os.sh` |
| QEMU x86-64 (KVM) | OVMF UEFI | virtio-blk | none | CPU, qwen2.5:0.5b | Verified: login + BIOS/UEFI boot paths |
| QEMU x86-64 (TCG) | SeaBIOS/OVMF | virtio-blk | none | CPU | Supported with extended timeouts (`MARTA_QEMU_TCG=1`) |

## Pending physical validation (mark after HARDWARE_TEST.md)

| Vendor/chipset | Firmware | Storage | GPU | Status |
| --- | --- | --- | --- | --- |
| Intel laptop/desktop (SATA/NVMe) | UEFI, SB off | SATA/NVMe | Intel iGPU (Vulkan) | Not yet tested on hardware |
| AMD desktop/laptop (SATA/NVMe) | UEFI, SB off | SATA/NVMe | AMD GPU (Vulkan) | Not yet tested on hardware |
| Legacy BIOS desktop | BIOS | SATA | none/CPU | Not yet tested on hardware |
| NVIDIA GPU | UEFI, SB off | NVMe | NVIDIA proprietary + optional CUDA | Not yet tested; see GPU notes |

## Known gaps

- Secure Boot: unsigned GRUB; disable Secure Boot or follow
  [SECURE_BOOT.md](SECURE_BOOT.md).
- NVIDIA requires a proprietary driver installed by the user; the image ships
  Vulkan/firmware and an optional CUDA runner only (`MARTA_CUDA=cuda_v12`).
- ARM64/RISC-V builders exist (`build-floor-machine.sh`) but are not yet
  validated (roadmap 6.4).
- Wi-Fi firmware/drivers vary; wired networking is the conservative default.
  NetworkManager, Plasma applet, systemd-resolved, and common non-free-firmware
  Wi-Fi packages are wired in the build; post-rebuild QEMU validation is tracked
  as item N5 in `todo.md`.

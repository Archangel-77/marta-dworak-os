# Bare-metal hardware test

This is the physical-machine validation checklist. QEMU BIOS/UEFI tests are
automated by `check-os.sh`; this checklist covers the real-hardware step.

## Requirements

- x86-64 PC with a disk of **at least 8 GB** you can erase.
- USB stick of **at least 2 GB**.
- **Secure Boot disabled** (the bundled GRUB EFI binary is unsigned).
- Optional network connection for pulling the full model.

## 1. Write the USB image

Use raw/DD mode (Rufus "DD image mode", balenaEtcher, Win32DiskImager, or dd):

```bash
sudo dd if=marta-usb.img of=/dev/sdX bs=4M status=progress conv=fsync
```

The image is `/opt/marta/marta-usb.img` (or [marta-usb.img](marta-usb.img)).

## 2. Install

1. Boot the PC from the USB stick (BIOS or UEFI).
2. The installer writes the floor image to the first internal disk and powers off.
3. Remove the USB stick and boot the internal disk.

Expected: GRUB menu -> Debian boot -> passwordless console on tty1 and serial
ttyS0 (`root` with no password).

## 3. Run the on-device doctor

```bash
marta-doctor | tee /tmp/marta-doctor.txt
```

Expected: `0 fail`. Warnings are informational (for example `marta model full`
optional, or full model fallback).

Check:

```bash
systemctl is-active marta-daemon.service ollama.service marta-watchdog.timer getty@tty1.service serial-getty@ttyS0.service
marta mode
marta model list
vulkaninfo --summary 2>/dev/null || true
```

For Intel/AMD GPU acceleration via Vulkan, `marta-doctor` and `vulkaninfo`
should list a Vulkan device. For NVIDIA, install the matching NVIDIA driver
(or use the optional `MARTA_CUDA=cuda_v12` build) and run `marta model full`.

All five services should report `active`.

## 4. Exercise the OS

```bash
echo "write the word hello into note.txt" | marta
cat /var/lib/marta/note.txt
marta log
marta why
marta revert
```

On CPU-only hardware the reduced model (`qwen2.5:0.5b`) is used automatically.
On accelerator hardware, if `qwen2.5:7b-instruct-q4_K_M` is not present the
system announces reduced fallback and uses the bundled reduced model. To pull
the full model when online:

```bash
marta model full
marta model list
```

Reboot and confirm the journal persists and services return active.

## 5. Record

Attach `/tmp/marta-doctor.txt` and the output of:

```bash
uname -a
lspci -nn 2>/dev/null || true
lsblk 2>/dev/null || true
```

Report hardware model, firmware mode (BIOS/UEFI), storage controller, GPU, and
any `FAIL`/`WARN` lines.

# Bare-metal hardware test

This is the physical-machine validation checklist. QEMU BIOS/UEFI tests are
automated by `check-os.sh`; this checklist covers the real-hardware step.

## Requirements

- x86-64 PC with a disk of **at least 8 GB** you can erase.
- USB stick of **at least 2 GB**.
- **Secure Boot disabled** (the bundled GRUB EFI binary is unsigned).
- Optional network connection for pulling the full model.

## 1. Write the USB image

Verify `SHA256SUMS`, then use raw/DD mode (Rufus "DD image mode", balenaEtcher,
Win32DiskImager, or dd). Platform-specific commands are in
[INSTALL.md](INSTALL.md#writing-usb-on-windows-linux-macos):

```bash
sudo dd if=marta-usb.img of=/dev/sdX bs=4M status=progress conv=fsync
```

The image is `/opt/marta/marta-usb.img` (or [marta-usb.img](marta-usb.img)).

## 2. Install

1. Boot the PC from the USB stick (BIOS or UEFI).
2. The installer lists eligible internal disks (>= 8 GiB, boot USB excluded).
   With one disk it proceeds; with several it asks on the console for the
   device path (or pass `marta.target=/dev/...`/`marta.yes=1`). It logs the
   chosen target, writes the floor image, and powers off.
3. Remove the USB stick and boot the internal disk.

Expected: GRUB menu -> Debian boot -> `marta-console` language session on
tty1 and passwordless console on serial ttyS0 (`root` with no password).
Ctrl-D on tty1 should return to a root login prompt.

## 3. Run the on-device doctor

```bash
marta-doctor | tee /tmp/marta-doctor.txt
```

Expected: `0 fail`. Warnings are informational (for example `marta model full`
optional, or full model fallback). On UEFI look for
`PASS  secure-boot: Secure Boot is off (expected for unsigned GRUB)` (or a
`WARN` if Secure Boot is on — disable it or see
[docs/SECURE_BOOT.md](docs/SECURE_BOOT.md)).

Check:

```bash
systemctl is-active marta-daemon.service ollama.service marta-watchdog.timer marta-console.service serial-getty@ttyS0.service
marta status
marta mode
marta model status
marta why-model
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
any `FAIL`/`WARN` lines. Save a redacted report in
`docs/hardware-reports/` using
[docs/hardware-reports/TEMPLATE.md](docs/hardware-reports/TEMPLATE.md); once a
report passes, update
[docs/hardware-compatibility.md](docs/hardware-compatibility.md). Recovery
notes: serial ttyS0 and tty1 root login, installer partial-write shell, and
reinstall-from-media steps are in [INSTALL.md](INSTALL.md#recovery).

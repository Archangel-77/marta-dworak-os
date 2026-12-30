# marta install

One command on a Debian/Ubuntu machine:

```bash
sudo ./install.sh
```

It writes the floor image to `/opt/marta/floor.raw`, installs the `marta`
CLI to `/usr/local/bin`, pulls the model, and runs the first-run wizard.

## Bare metal

Build a bootable image for a physical machine:

```bash
sudo ARCH=amd64 ./build-floor-machine.sh
```

This writes `/opt/marta/floor-amd64.raw`: a GPT disk image with a BIOS boot
partition, an EFI System Partition, and an ext2 root, with GRUB installed for
both BIOS and UEFI boot.

Write it to USB:

```bash
sudo dd if=/opt/marta/floor-amd64.raw of=/dev/sdX bs=4M status=progress conv=fsync
```

Boot the machine from that USB (BIOS or UEFI). The floor boots to a tty1
console; a serial console at 115200 baud works too.

## Installer USB

To boot the installer from a USB stick instead, build the USB image from the ISO:

```bash
sudo ./build-usb.sh
sudo dd if=/opt/marta/marta-usb.img of=/dev/sdX bs=4M status=progress conv=fsync
```

The installer skips the removable USB stick it booted from. It lists eligible
whole internal disks (>= 8 GiB) as numbered entries with device, size, and
model, then asks for a number or `/dev/sdX` path and requires typing `YES` to
confirm before erasing anything. This confirmation is required even with a
single disk. For unattended runs, pass `marta.target=/dev/sdX` on the GRUB
kernel line (selects that exact disk, no prompts) or `marta.yes=1` (chooses the
first eligible internal disk, no prompts) — avoid `marta.yes=1` on multi-disk
machines. Add the line by pressing `e` in GRUB. If writing fails, the installer
does not power off: it reports that the target may be partial and drops to a
recovery shell so you can retry.

The interactive installer also asks `Encrypt the root filesystem with LUKS2?
[y/N]`; answer `y` (or add `marta.encrypt=1` to the kernel line for unattended
installs) to encrypt the root/home partition. It then asks twice for a
passphrase (minimum 8 characters) and prints a recovery key once to the console
— record it offline. With a TPM 2.0 present it enrolls PCR 7 auto-unlock; if the
TPM is missing/changed, the boot initramfs falls back to the passphrase or
recovery key prompt on the serial console. See
[docs/encryption.md](docs/encryption.md).

### Writing USB on Windows, Linux, macOS

Verify the download first (Linux/macOS: `sha256sum -c SHA256SUMS`; Windows:
`certutil -hashfile marta-usb.img SHA256` and compare to `SHA256SUMS`).

- **Linux:** `sudo dd if=marta-usb.img of=/dev/sdX bs=4M status=progress conv=fsync`
  (`lsblk` to find the whole device, not a partition).
- **macOS:** `diskutil list`, then `sudo dd if=marta-usb.img of=/dev/rdiskN bs=4m`
  (`diskutil unmountDisk /dev/diskN` first).
- **Windows:** use Rufus in **DD image mode** (or Win32DiskImager/balenaEtcher)
  and select the whole USB device, not a partition. Do not use ISO mode for
  the raw USB image.

## Recovery

- Serial console at 115200 baud and tty1 both offer passwordless `root` login.
- Exiting the tty1 language session (Ctrl-D or Ctrl-C) returns to a root login
  prompt; `serial-getty@ttyS0` stays available even if tty1 is occupied.
- If an install is interrupted, boot the USB/ISO again and reinstall; the
  installer detects target disks fresh on each boot. If GRUB is damaged, use
  the installer media's GRUB shell (`linux`/`initrd`/`boot` from the ESP) or
  reinstall the floor.

## First run

The wizard asks three questions (name, model, mode) and writes
`/opt/marta/first-run.done`. Re-run any time with `marta wizard`.

Further reading: [docs/commands.md](docs/commands.md),
[docs/hardware-compatibility.md](docs/hardware-compatibility.md),
[docs/SECURE_BOOT.md](docs/SECURE_BOOT.md), [docs/building.md](docs/building.md).
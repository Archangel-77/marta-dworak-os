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

The installer skips the removable USB stick it booted from and installs to the
first internal disk. Add `marta.target=/dev/sdX` on the GRUB kernel line to pick
a specific target.

## First run

The wizard asks three questions (name, model, mode) and writes
`/opt/marta/first-run.done`. Re-run any time with `marta wizard`.
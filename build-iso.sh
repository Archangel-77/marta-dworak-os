#!/usr/bin/env bash
# build-iso.sh — wrap the raw floor image into a bootable ISO (El Torito).
# Run inside WSL2 Debian with xorriso installed.
set -euo pipefail

IMG=${1:-/opt/marta/floor.raw}
OUT=${2:-/opt/marta/marta.iso}
KVER=$(cat /opt/marta/floor/boot/kver 2>/dev/null || echo 6.12.117+deb13-amd64)

command -v xorriso >/dev/null || { echo "install xorriso"; exit 1; }
[ -f "$IMG" ] || { echo "missing $IMG"; exit 1; }

MBR=/usr/lib/ISO9660/isohdpfx.bin
[ -f "$MBR" ] || MBR=$(find /usr -name isohdpfx.bin 2>/dev/null | head -1)

mkdir -p /tmp/marta-iso/boot
cp /opt/marta/floor/boot/vmlinuz /tmp/marta-iso/boot/vmlinuz
cp /opt/marta/floor/boot/initrd.img-$KVER /tmp/marta-iso/boot/initrd.img
# El Torito no-emul-boot loads the kernel as the boot image; pass root= and
# console= on the kernel command line via a boot entry.
mkdir -p /tmp/marta-iso/boot/grub
cp /usr/lib/grub/i386-pc/boot_hybrid.img /tmp/marta-iso/boot/grub.img
cat > /tmp/marta-iso/boot/grub/grub.cfg <<EOF
set timeout=0
set default=0
menuentry "Marta Dworak" {
  linux /boot/vmlinuz root=/dev/vda rw console=ttyS0 console=tty1 panic=-1
  initrd /boot/initrd.img
}
EOF
# The floor rootfs is the raw image; attach it as a virtio drive at boot so
# root=/dev/vda resolves. For QEMU test, pass -drive for floor.raw.

# grub-mkrescue builds a correct El Torito ISO in one step.
command -v grub-mkrescue >/dev/null || { echo "install grub-pc-bin xorriso"; exit 1; }
grub-mkrescue -o "$OUT" /tmp/marta-iso 2>/dev/null

echo "ISO at $OUT — write to USB: sudo dd if=$OUT of=/dev/sdX bs=4M status=progress conv=fsync"
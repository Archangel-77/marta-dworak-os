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

if [ -n "$MBR" ]; then
  xorriso -as mkisofs \
    -b boot/vmlinuz -c boot/boot.cat \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    -isohybrid-mbr "$MBR" \
    -o "$OUT" /tmp/marta-iso
else
  # No MBR template: plain El Torito, no isohybrid.
  xorriso -as mkisofs \
    -b boot/vmlinuz -c boot/boot.cat \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    -o "$OUT" /tmp/marta-iso
fi

echo "ISO at $OUT — write to USB: sudo dd if=$OUT of=/dev/sdX bs=4M status=progress conv=fsync"
#!/usr/bin/env bash
# build-usb.sh — build a GPT/FAT32 bootable USB stick image from the installer ISO.
# Usage: sudo ./build-usb.sh [ISO] [OUT]
# Defaults: /opt/marta/marta.iso -> /opt/marta/marta-usb.img
set -euo pipefail

ISO=${1:-/opt/marta/marta.iso}
OUT=${2:-/opt/marta/marta-usb.img}
WORK=/var/tmp/marta-usb
MNT=/mnt/marta-usb
LOOP=""
MOUNTED=""

cleanup() {
  if [ -n "$MOUNTED" ]; then umount "$MNT" 2>/dev/null || true; fi
  if [ -n "$LOOP" ]; then losetup -d "$LOOP" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT

for c in xorriso sfdisk losetup mkfs.vfat grub-install; do
  command -v "$c" >/dev/null || { echo "missing $c — install xorriso grub-pc-bin grub-efi-amd64-bin grub2-common dosfstools"; exit 1; }
done
[ -f "$ISO" ] || { echo "missing $ISO"; exit 1; }

rm -rf "$WORK"
mkdir -p "$WORK/boot" "$WORK/marta"
xorriso -osirrox on -indev "$ISO" -extract /boot/vmlinuz "$WORK/boot/vmlinuz" >/dev/null 2>&1
xorriso -osirrox on -indev "$ISO" -extract /boot/initrd-inst.img "$WORK/boot/initrd-inst.img" >/dev/null 2>&1
xorriso -osirrox on -indev "$ISO" -extract /marta/floor.raw.gz "$WORK/marta/floor.raw.gz" >/dev/null 2>&1
xorriso -osirrox on -indev "$ISO" -extract /boot/grub/themes "$WORK/boot/grub/themes" >/dev/null 2>&1 || true
xorriso -osirrox on -indev "$ISO" -extract /EFI "$WORK/EFI" >/dev/null 2>&1 || true
[ -s "$WORK/boot/vmlinuz" ] && [ -s "$WORK/boot/initrd-inst.img" ] && [ -s "$WORK/marta/floor.raw.gz" ] || { echo "ISO lacks /boot or /marta payload"; exit 1; }

NEED_KB=$(du -sk "$WORK/boot" "$WORK/marta" "$WORK/EFI" 2>/dev/null | awk '{s+=$1} END {print s}')
ESP_MB=$(( (NEED_KB + 1023) / 1024 + 128 ))
TOTAL_MB=$(( ESP_MB + 8 ))

rm -f "$OUT"
truncate -s "${TOTAL_MB}M" "$OUT"
sfdisk --quiet "$OUT" <<EOF
label: gpt
start=2048, size=2048, type=21686148-6449-6E6F-744E-656564454649
start=4096, size=$(( ESP_MB * 2048 )), type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
EOF
LOOP=$(losetup -f --show -P "$OUT")
ESP_DEV="${LOOP}p2"
for _ in $(seq 1 40); do
  [ -b "$ESP_DEV" ] && break
  partx -a "$LOOP" >/dev/null 2>&1 || true
  sleep 0.25
done
if [ ! -b "$ESP_DEV" ]; then
  blockdev --rereadpt "$LOOP" >/dev/null 2>&1 || true
  sleep 1
fi
sync
[ -b "$ESP_DEV" ] || { echo "partition device $ESP_DEV did not appear"; exit 1; }
mkfs.vfat -F 32 -n MARTAUSB "$ESP_DEV" >/dev/null
mkdir -p "$MNT"
mount "$ESP_DEV" "$MNT"
MOUNTED=1

mkdir -p "$MNT/boot/grub" "$MNT/marta"
cp "$WORK/boot/vmlinuz" "$MNT/boot/vmlinuz"
cp "$WORK/boot/initrd-inst.img" "$MNT/boot/initrd-inst.img"
cp "$WORK/marta/floor.raw.gz" "$MNT/marta/floor.raw.gz"
sha256sum "$MNT/marta/floor.raw.gz" | awk '{print $1}' > "$MNT/marta/floor.raw.sha256"
mkdir -p "$MNT/boot/grub/themes/marta"
for f in theme.txt background.png unicode.pf2; do
  [ -f "$WORK/boot/grub/themes/marta/$f" ] && cp "$WORK/boot/grub/themes/marta/$f" "$MNT/boot/grub/themes/marta/$f"
done
cat > "$MNT/boot/grub/grub.cfg" <<'EOF'
insmod all_video
insmod gfxterm
set gfxmode=auto
set color_normal=white/black
set menu_color_normal=white/black
set menu_color_highlight=white/#931522
if terminal_output gfxterm; then
  if [ -f /boot/grub/themes/marta/theme.txt ]; then set theme=/boot/grub/themes/marta/theme.txt; fi
else
  terminal_output console
fi
set default=0
set timeout=3
menuentry "Marta Dworak — guided install to disk (erases selected disk)" {
  linux /boot/vmlinuz rw console=ttyS0 console=tty1 panic=-1
  initrd /boot/initrd-inst.img
}
EOF
# BIOS and UEFI GRUB both read the FAT32 boot partition directly.
grub-install --target=i386-pc \
  --boot-directory="$MNT/boot" \
  --modules="part_gpt fat search search_fs_uuid linux normal configfile echo" \
  "$LOOP"
grub-install --target=x86_64-efi \
  --efi-directory="$MNT" \
  --boot-directory="$MNT/boot" \
  --removable --no-nvram \
  --modules="part_gpt fat search search_fs_uuid linux normal configfile echo"
if [ -d "$WORK/EFI/marta" ] || [ -d "$WORK/EFI/debian" ]; then
  rm -rf "$MNT/EFI"
  cp -a "$WORK/EFI" "$MNT/EFI"
  echo "Secure Boot USB layout copied from ISO"
else
  mkdir -p "$MNT/EFI/BOOT"
  cp "$MNT/boot/grub/grub.cfg" "$MNT/EFI/BOOT/grub.cfg"
fi
sync
umount "$MNT"
MOUNTED=""
losetup -d "$LOOP"
LOOP=""

# grub-install on i386-pc can leave the protective MBR size at 0x00FFFFFF;
# write the real last-sector value so the kernel accepts the GPT.
TOTAL_SECTORS=$(( TOTAL_MB * 2048 ))
PROT=$(( TOTAL_SECTORS - 1 ))
P0=$(( PROT & 255 ))
P1=$(( (PROT >> 8) & 255 ))
P2=$(( (PROT >> 16) & 255 ))
P3=$(( (PROT >> 24) & 255 ))
printf "\\$(printf '%03o' "$P0")\\$(printf '%03o' "$P1")\\$(printf '%03o' "$P2")\\$(printf '%03o' "$P3")" \
  | dd of="$OUT" bs=1 seek=458 count=4 conv=notrunc status=none

echo "USB image at $OUT ($(du -h "$OUT" | awk '{print $1}'))"
echo "Write to a USB stick (replace sdX): sudo dd if=$OUT of=/dev/sdX bs=4M status=progress conv=fsync"

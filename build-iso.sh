#!/usr/bin/env bash
# build-iso.sh — bootable installer ISO for Marta Dworak.
# Carries kernel, initrd, the floor image, and an installer script so the
# ISO works on bare metal: boot it, choose "Install to disk", done.
set -euo pipefail

IMG=${1:-/opt/marta/floor.raw}
OUT=${2:-/opt/marta/marta.iso}
REPO_DIR=$(cd "$(dirname "$0")" && pwd)
source "$REPO_DIR/scripts/sb-lib.sh"
sb_require
KVER=$(cat /opt/marta/floor/boot/kver 2>/dev/null || ls /lib/modules/ | grep -E 'deb13-amd64$' | sort -V | tail -1)

command -v xorriso >/dev/null || { echo "install xorriso"; exit 1; }
command -v grub-mkrescue >/dev/null || { echo "install grub-pc-bin xorriso"; exit 1; }
command -v mformat >/dev/null || { echo "install mtools"; exit 1; }
[ -f "$IMG" ] || { echo "missing $IMG"; exit 1; }

rm -rf /tmp/marta-iso /tmp/marta-init
mkdir -p /tmp/marta-iso/boot/grub /tmp/marta-iso/marta
mkdir -p /tmp/marta-init/dev /tmp/marta-init/proc /tmp/marta-init/sys /tmp/marta-init/mnt/boot /tmp/marta-init/bin /tmp/marta-init/lib/modules

cp /opt/marta/floor/boot/vmlinuz /tmp/marta-iso/boot/vmlinuz
# Keep the gzipped floor outside the initrd so GRUB's BIOS initrd limit is not hit.
gzip -9 -c "$IMG" > /tmp/marta-iso/marta/floor.raw.gz
sha256sum /tmp/marta-iso/marta/floor.raw.gz | awk '{print $1}' > /tmp/marta-iso/marta/floor.raw.sha256

# Installer initrd: static busybox + disk modules + a tiny init that writes the floor to disk.
# The stock Debian initrd ignores marta.inst=1, so the install entry boots
# this one instead.
cp /bin/busybox /tmp/marta-init/busybox
for app in sh mount ls head zcat gzip sha256sum dd sync sleep cat mknod modprobe insmod lsmod; do
  ln -sf /busybox /tmp/marta-init/bin/$app
done
cp -a "/lib/modules/$KVER" /tmp/marta-init/lib/modules/
cat > /tmp/marta-init/init <<'EOS'
#!/busybox sh
export PATH=/bin
mount -t proc proc /proc || echo "proc mount failed"
mount -t sysfs sysfs /sys || echo "sys mount failed"
mount -t devtmpfs dev /dev || echo "dev mount failed"
[ -e /dev/console ] || mknod /dev/console c 5 1
exec 1>/dev/console 2>&1
echo "Marta Dworak installer"
echo "Thank you for showing me how to walk again, on the path to the mountain..."
for m in virtio_blk ahci ata_piix ata_generic libata scsi_mod sd_mod nvme usb_storage xhci_pci ehci_pci sr_mod cdrom isofs vfat fat nls_ascii nls_cp437 nls_iso8859_1 nls_utf8; do
  modprobe -q "$m" 2>/dev/null || true
done
sleep 5
SRC=""
SRC_DEV=""
mount -t iso9660 -o ro /dev/sr0 /mnt/boot 2>/dev/null || true
if [ -f /mnt/boot/marta/floor.raw.gz ]; then SRC=/mnt/boot/marta/floor.raw.gz; SRC_DEV=/dev/sr0; fi
if [ -z "$SRC" ]; then
  for dev in /dev/sd*[0-9] /dev/vd*[0-9] /dev/nvme*[0-9]; do
    [ -b "$dev" ] || continue
    if mount -t vfat -o ro,iocharset=iso8859-1 "$dev" /mnt/boot 2>/dev/null; then
      if [ -f /mnt/boot/marta/floor.raw.gz ]; then SRC=/mnt/boot/marta/floor.raw.gz; SRC_DEV="$dev"; break; fi
      umount /mnt/boot 2>/dev/null || true
    fi
  done
fi
if [ -z "$SRC" ]; then
  echo "no installer payload found - halting"
  echo b > /proc/sysrq-trigger
  sleep 99999
fi
SRC_DISK=""
if [ -n "$SRC_DEV" ]; then
  part="${SRC_DEV##*/}"
  for d in /sys/block/*; do
    name="${d##*/}"
    if [ "$name" = "$part" ] || [ -e "$d/$part" ]; then SRC_DISK="/dev/$name"; break; fi
  done
fi
TARGET=""
YES=0
for x in $(cat /proc/cmdline); do
  case "$x" in
    marta.target=*) TARGET="${x#marta.target=}" ;;
    marta.yes=1) YES=1 ;;
  esac
done
CANDIDATES=""
COUNT=0
for d in /sys/block/*; do
  name="${d##*/}"
  case "$name" in loop*|ram*|zram*|sr*|fd*|dm-*|md*|nbd*) continue ;; esac
  if [ -n "$SRC_DISK" ] && [ "/dev/$name" = "$SRC_DISK" ]; then continue; fi
  [ -r "$d/removable" ] || continue
  [ "$(cat "$d/removable" 2>/dev/null)" = "0" ] || continue
  [ -b "/dev/$name" ] || continue
  sz=$(cat "$d/size" 2>/dev/null || echo 0)
  [ "$sz" -ge 16777216 ] 2>/dev/null || continue
  CANDIDATES="$CANDIDATES /dev/$name"
  COUNT=$((COUNT + 1))
done
DISK=""
if [ -n "$TARGET" ]; then
  case " $CANDIDATES " in
    *" $TARGET "*) DISK="$TARGET" ;;
    *) echo "marta.target=$TARGET is not a valid internal disk >= 8 GiB - halting"; sleep 99999 ;;
  esac
elif [ "$COUNT" -eq 1 ]; then
  for d in $CANDIDATES; do DISK="$d"; break; done
elif [ "$COUNT" -gt 1 ] && [ "$YES" = "1" ]; then
  for d in $CANDIDATES; do DISK="$d"; break; done
  echo "marta.yes=1: choosing first eligible internal disk"
elif [ "$COUNT" -gt 1 ]; then
  echo "Multiple target disks found:"
  for d in $CANDIDATES; do
    name="${d##*/}"
    sz=$(cat "/sys/block/$name/size" 2>/dev/null || echo 0)
    model=$(cat "/sys/block/$name/device/model" 2>/dev/null || echo unknown)
    echo "  $d  $((sz / 2 / 1024)) MiB  $model"
  done
  printf "Type the device path to install to (erases it): "
  read DISK
  case " $CANDIDATES " in
    *" $DISK "*) ;;
    *) echo "invalid target '$DISK' - halting"; sleep 99999 ;;
  esac
fi
if [ -z "$DISK" ]; then
  echo "no disk >= 8 GiB found - halting"
  sleep 99999
fi
if [ ! -s "$SRC" ]; then
  echo "installer payload missing or empty ($SRC) - halting"
  sleep 99999
fi
if ! dd if="$SRC" of="$DISK" bs=512 count=1 conv=notrunc 2>/dev/null; then
  echo "target $DISK is not writable - halting"
  sleep 99999
fi
SUM_FILE="${SRC%/*}/floor.raw.sha256"
if [ -f "$SUM_FILE" ]; then
  echo "verifying installer payload checksum ..."
  want=$(cat "$SUM_FILE")
  set -- $(sha256sum "$SRC")
  got="$1"
  if [ "$got" != "$want" ]; then
    echo "payload checksum mismatch (got $got want $want) - nothing written; dropping to shell"
    exec /bin/sh
  fi
else
  echo "warning: no payload checksum manifest beside $SRC"
fi
echo "installing from $SRC to $DISK (erases target) ..."
if ! zcat "$SRC" | dd of="$DISK" bs=4M conv=fsync; then
  echo "dd FAILED - target may be partially written; dropping to shell"
  exec /bin/sh
fi
sync
echo "done. Remove the ISO and reboot."
sleep 5
echo o > /proc/sysrq-trigger
sleep 99999
EOS
sed -i "s/\r$//" /tmp/marta-init/init
chmod +x /tmp/marta-init/init
(cd /tmp/marta-init && find . | cpio -o -H newc 2>/dev/null | zstd -19 -T0 -c > /tmp/marta-iso/boot/initrd-inst.img)

cat > /tmp/marta-iso/boot/grub/grub.cfg <<'EOF'
set timeout=5
set default=0
menuentry "Marta Dworak — install to disk" {
  linux /boot/vmlinuz rw console=ttyS0 console=tty1 panic=-1
  initrd /boot/initrd-inst.img
}
EOF

grub-mkrescue -o "$OUT" /tmp/marta-iso
if [ "$(sb_mode)" != "off" ]; then
  SB_WORK=/var/tmp/marta-sb
  rm -rf "$SB_WORK"
  mkdir -p "$SB_WORK"
  xorriso -osirrox on -indev "$OUT" -extract /efi/boot/bootx64.efi "$SB_WORK/grub.efi" >/dev/null 2>&1 || \
    xorriso -osirrox on -indev "$OUT" -extract /EFI/BOOT/BOOTX64.EFI "$SB_WORK/grub.efi" >/dev/null 2>&1
  [ -s "$SB_WORK/grub.efi" ] || { echo "cannot extract unsigned GRUB EFI from ISO for signing" >&2; exit 1; }
  sb_prepare_efi "$SB_WORK/efi" /tmp/marta-iso/boot/vmlinuz /tmp/marta-iso/boot/initrd-inst.img \
    "rw console=ttyS0 console=tty1 panic=-1" "$SB_WORK/grub.efi"
  cp -a /tmp/marta-iso "$SB_WORK/tree"
  mkdir -p "$SB_WORK/tree/boot/grub/i386-pc"
  grub-mkimage -O i386-pc -o "$SB_WORK/core.img" -p /boot/grub \
    biosdisk iso9660 part_gpt part_msdos fat ext2 normal configfile linux search search_fs_uuid search_fs_file echo
  cat /usr/lib/grub/i386-pc/cdboot.img "$SB_WORK/core.img" > "$SB_WORK/tree/boot/grub/i386-pc/eltorito.img"
  cp -a "$SB_WORK/efi/EFI" "$SB_WORK/tree/EFI"
  NEED_MB=$(du -sm "$SB_WORK/efi" | awk '{print $1}')
  EFI_MB=$((NEED_MB + 8))
  truncate -s "${EFI_MB}M" "$SB_WORK/efi.img"
  mkfs.vfat -F 32 -n MARTAEFI "$SB_WORK/efi.img" >/dev/null
  mmd -i "$SB_WORK/efi.img" ::/EFI ::/EFI/BOOT ::/EFI/marta
  mcopy -i "$SB_WORK/efi.img" "$SB_WORK/efi/EFI/BOOT/"* ::/EFI/BOOT/
  for f in "$SB_WORK/efi/EFI/marta/"*; do
    [ -f "$f" ] && mcopy -i "$SB_WORK/efi.img" "$f" ::/EFI/marta/
  done
  cp "$SB_WORK/efi.img" "$SB_WORK/tree/efi.img"
  xorriso -as mkisofs -r -J -joliet-long -l -V MARTA -o "$SB_WORK/out.iso" \
    -isohybrid-mbr /usr/lib/grub/i386-pc/boot_hybrid.img \
    -b boot/grub/i386-pc/eltorito.img -no-emul-boot -boot-load-size 4 -boot-info-table --grub2-boot-info \
    -eltorito-alt-boot -e efi.img -no-emul-boot -isohybrid-gpt-basdat \
    "$SB_WORK/tree" >/dev/null
  mv -f "$SB_WORK/out.iso" "$OUT"
  rm -rf "$SB_WORK"
  echo "Secure Boot installer ISO layout: mode=$(sb_mode)"
fi
echo "ISO at $OUT — write to USB: sudo dd if=$OUT of=/dev/sdX bs=4M status=progress conv=fsync"

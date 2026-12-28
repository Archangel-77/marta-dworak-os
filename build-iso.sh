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

STAGE=/var/tmp/marta-iso
INIT=/var/tmp/marta-init
GZ_CACHE=${MARTA_FLOOR_GZ_CACHE:-/opt/marta/floor.raw.gz}
cleanup() { rm -rf "$STAGE" "$INIT"; }
trap cleanup EXIT
rm -rf "$STAGE" "$INIT"
mkdir -p "$STAGE/boot/grub" "$STAGE/marta"
mkdir -p "$INIT/dev" "$INIT/proc" "$INIT/sys" "$INIT/mnt/boot" "$INIT/bin" "$INIT/lib/modules"

cp /opt/marta/floor/boot/vmlinuz "$STAGE/boot/vmlinuz"
# Keep the gzipped floor outside the initrd so GRUB's BIOS initrd limit is not hit.
# Reuse a cached compressed floor when it is newer than the raw image; use fast
# compression (level 1) or parallel pigz when available.
if [ -f "$GZ_CACHE" ] && [ "$GZ_CACHE" -nt "$IMG" ]; then
  ln -f "$GZ_CACHE" "$STAGE/marta/floor.raw.gz" 2>/dev/null || cp -f --reflink=auto "$GZ_CACHE" "$STAGE/marta/floor.raw.gz"
  echo "using cached compressed floor: $GZ_CACHE"
else
  mkdir -p "$(dirname "$GZ_CACHE")"
  TMP_GZ="$GZ_CACHE.tmp.$$"
  if command -v pigz >/dev/null 2>&1; then
    pigz -3 -p "$(nproc 2>/dev/null || echo 4)" -c "$IMG" > "$TMP_GZ"
  else
    gzip -n -6 -c "$IMG" > "$TMP_GZ"
  fi
  mv -f "$TMP_GZ" "$GZ_CACHE"
  ln -f "$GZ_CACHE" "$STAGE/marta/floor.raw.gz" 2>/dev/null || cp -f --reflink=auto "$GZ_CACHE" "$STAGE/marta/floor.raw.gz"
fi
sha256sum "$STAGE/marta/floor.raw.gz" | awk '{print $1}' > "$STAGE/marta/floor.raw.sha256"

# Installer initrd: static busybox + disk modules + a tiny init that writes the floor to disk.
# The stock Debian initrd ignores marta.inst=1, so the install entry boots
# this one instead.
cp /bin/busybox $INIT/busybox
for app in sh mount ls head zcat gzip sha256sum dd sync sleep cat mknod modprobe insmod lsmod; do
  ln -sf /busybox $INIT/bin/$app
done
cp -a "/lib/modules/$KVER" $INIT/lib/modules/
cat > $INIT/init <<'EOS'
#!/busybox sh
export PATH=/bin
mount -t proc proc /proc || echo "proc mount failed"
mount -t sysfs sysfs /sys || echo "sys mount failed"
mount -t devtmpfs dev /dev || echo "dev mount failed"
[ -e /dev/console ] || mknod /dev/console c 5 1
exec 1>/dev/console 2>&1
echo "Marta Dworak installer"
echo "Thank you for showing me how to walk again, on the path to the mountain..."
# Storage + display + input/USB HID so the console keyboard works on bare metal
# (xHCI/EHCI/OHCI/UHCI controllers, USB HID keyboards/mice, PS/2 fallbacks).
for m in virtio_blk virtio_pci ahci ata_piix ata_generic libata scsi_mod sd_mod nvme usb_storage usb-storage uas xhci_hcd xhci-hcd xhci_pci xhci-pci ehci_hcd ehci-hcd ehci_pci ehci-pci ohci_hcd ohci-hcd ohci_pci ohci-pci uhci_hcd uhci-hcd usbcore usb_common usbhid hid hid_generic hid-generic sr_mod cdrom isofs vfat fat nls_ascii nls_cp437 nls_iso8859_1 nls_utf8; do
  modprobe -q "$m" 2>/dev/null || true
done
if grep -q 'marta.debug=1' /proc/cmdline 2>/dev/null && [ -w /dev/ttyS0 ]; then
  echo "== marta installer debug: loaded modules ==" > /dev/ttyS0
  cat /proc/modules > /dev/ttyS0 2>/dev/null || true
  echo "== input devices ==" > /dev/ttyS0
  ls -l /sys/class/input > /dev/ttyS0 2>/dev/null || true
fi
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
if [ "$COUNT" -eq 0 ]; then
  echo "no internal disk >= 8 GiB found - connect a SATA/NVMe/SSD disk (USB/removable disks are skipped)"
  echo "Halting - power off and attach an internal disk, or use marta.target=/dev/sdX."
  sleep 99999
fi
if [ -n "$TARGET" ]; then
  case " $CANDIDATES " in
    *" $TARGET "*) DISK="$TARGET" ;;
    *) echo "marta.target=$TARGET is not a valid internal disk >= 8 GiB - halting"; sleep 99999 ;;
  esac
elif [ "$YES" = "1" ]; then
  for d in $CANDIDATES; do DISK="$d"; break; done
  echo "marta.yes=1: unattended mode, choosing first eligible internal disk"
else
  echo "Eligible internal disks (>= 8 GiB; USB/removable and installer media are skipped):"
  idx=0
  for d in $CANDIDATES; do
    idx=$((idx + 1))
    name="${d##*/}"
    sz=$(cat "/sys/block/$name/size" 2>/dev/null || echo 0)
    model=$(cat "/sys/block/$name/device/model" 2>/dev/null || echo unknown)
    serial=$(cat "/sys/block/$name/device/serial" 2>/dev/null || cat "/sys/block/$name/serial" 2>/dev/null || cat "/sys/block/$name/device/wwid" 2>/dev/null || true)
    echo "  [$idx] $d  $((sz / 2 / 1024)) MiB  $model${serial:+  serial=$serial}"
  done
  echo "The installer replaces the ENTIRE selected disk (partition table + 8 GiB Marta image)."
  echo "The Windows disk is untouched only if you select the other disk."
  while [ -z "$DISK" ]; do
    printf "Select disk by number or device path (or q to abort): "
    read choice
    case "$choice" in
      q|Q|quit|exit) echo "Aborted; nothing written."; sleep 99999 ;;
      ''|*[!0-9]*) choice_path="$choice" ;;
      *) choice_path=""; idx=0; for d in $CANDIDATES; do idx=$((idx + 1)); [ "$idx" = "$choice" ] && choice_path="$d"; done ;;
    esac
    case " $CANDIDATES " in
      *" $choice_path "*) DISK="$choice_path" ;;
      *) echo "Invalid choice '$choice' - enter a listed number or path." ;;
    esac
  done
fi
if [ -z "$DISK" ]; then
  echo "no disk >= 8 GiB found - halting"
  sleep 99999
fi
name="${DISK##*/}"
sz=$(cat "/sys/block/$name/size" 2>/dev/null || echo 0)
model=$(cat "/sys/block/$name/device/model" 2>/dev/null || echo unknown)
serial=$(cat "/sys/block/$name/device/serial" 2>/dev/null || cat "/sys/block/$name/serial" 2>/dev/null || cat "/sys/block/$name/device/wwid" 2>/dev/null || true)
echo "Selected target: $DISK  $((sz / 2 / 1024)) MiB  $model${serial:+  serial=$serial}"
echo "WARNING: ALL DATA on $DISK will be erased and replaced by Marta Dworak OS."
if [ -z "$TARGET" ] && [ "$YES" != "1" ]; then
  printf "Type YES to confirm installation (anything else aborts): "
  read confirm
  if [ "$confirm" != "YES" ]; then
    echo "Installation aborted; nothing written."
    sleep 99999
  fi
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
sed -i "s/\r$//" $INIT/init
chmod +x $INIT/init
(cd $INIT && find . | cpio -o -H newc 2>/dev/null | zstd -19 -T0 -c > $STAGE/boot/initrd-inst.img)

mkdir -p "$STAGE/boot/grub/themes/marta"
if [ -f "$REPO_DIR/branding/grub-theme/theme.txt" ]; then
  cp "$REPO_DIR/branding/grub-theme/theme.txt" "$STAGE/boot/grub/themes/marta/theme.txt"
  cp "$REPO_DIR/branding/marta-wallpaper.png" "$STAGE/boot/grub/themes/marta/background.png"
  if [ -f /usr/share/grub/unicode.pf2 ]; then cp /usr/share/grub/unicode.pf2 "$STAGE/boot/grub/themes/marta/unicode.pf2"; fi
fi
cat > $STAGE/boot/grub/grub.cfg <<'EOF'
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
set timeout=5
set default=0
menuentry "Marta Dworak — guided install to disk (erases selected disk)" {
  linux /boot/vmlinuz rw console=ttyS0 console=tty1 panic=-1
  initrd /boot/initrd-inst.img
}
EOF

grub-mkrescue -o "$OUT" $STAGE
if [ "$(sb_mode)" != "off" ]; then
  SB_WORK=/var/tmp/marta-sb
  rm -rf "$SB_WORK"
  mkdir -p "$SB_WORK"
  if [ "$(sb_mode)" = "auto" ]; then
    sb_prepare_debian_efi "$SB_WORK/efi" "$STAGE/boot/vmlinuz" "$STAGE/boot/initrd-inst.img" \
      "rw console=ttyS0 console=tty1 panic=-1"
  else
    xorriso -osirrox on -indev "$OUT" -extract /efi/boot/bootx64.efi "$SB_WORK/grub.efi" >/dev/null 2>&1 || \
      xorriso -osirrox on -indev "$OUT" -extract /EFI/BOOT/BOOTX64.EFI "$SB_WORK/grub.efi" >/dev/null 2>&1
    [ -s "$SB_WORK/grub.efi" ] || { echo "cannot extract unsigned GRUB EFI from ISO for signing" >&2; exit 1; }
    sb_prepare_efi "$SB_WORK/efi" $STAGE/boot/vmlinuz $STAGE/boot/initrd-inst.img \
      "rw console=ttyS0 console=tty1 panic=-1" "$SB_WORK/grub.efi"
  fi
  cp -a $STAGE "$SB_WORK/tree"
  mkdir -p "$SB_WORK/tree/boot/grub/i386-pc"
  grub-mkimage -O i386-pc -o "$SB_WORK/core.img" -p /boot/grub \
    biosdisk iso9660 part_gpt part_msdos fat ext2 normal configfile linux search search_fs_uuid search_fs_file echo
  cat /usr/lib/grub/i386-pc/cdboot.img "$SB_WORK/core.img" > "$SB_WORK/tree/boot/grub/i386-pc/eltorito.img"
  cp -a "$SB_WORK/efi/EFI" "$SB_WORK/tree/EFI"
  NEED_MB=$(du -sm "$SB_WORK/efi" | awk '{print $1}')
  EFI_MB=$((NEED_MB + 8))
  truncate -s "${EFI_MB}M" "$SB_WORK/efi.img"
  mkfs.vfat -F 32 -n MARTAEFI "$SB_WORK/efi.img" >/dev/null
  if [ "$(sb_mode)" = "auto" ]; then
    mmd -i "$SB_WORK/efi.img" ::/EFI ::/EFI/BOOT ::/EFI/debian
    mcopy -i "$SB_WORK/efi.img" "$SB_WORK/efi/EFI/BOOT/"* ::/EFI/BOOT/
    mcopy -i "$SB_WORK/efi.img" "$SB_WORK/efi/EFI/debian/"* ::/EFI/debian/
  else
    mmd -i "$SB_WORK/efi.img" ::/EFI ::/EFI/BOOT ::/EFI/marta
    mcopy -i "$SB_WORK/efi.img" "$SB_WORK/efi/EFI/BOOT/"* ::/EFI/BOOT/
    for f in "$SB_WORK/efi/EFI/marta/"*; do
      [ -f "$f" ] && mcopy -i "$SB_WORK/efi.img" "$f" ::/EFI/marta/
    done
  fi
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

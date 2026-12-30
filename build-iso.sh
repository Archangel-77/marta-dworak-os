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
command -v cryptsetup >/dev/null || { echo "install cryptsetup-bin"; exit 1; }
command -v dmsetup >/dev/null || { echo "install dmsetup"; exit 1; }
command -v blkid >/dev/null || { echo "install util-linux/blkid"; exit 1; }
[ -f "$IMG" ] || { echo "missing $IMG"; exit 1; }

STAGE=/var/tmp/marta-iso
INIT=/var/tmp/marta-init
GZ_CACHE=${MARTA_FLOOR_GZ_CACHE:-/opt/marta/floor.raw.gz}
cleanup() { rm -rf "$STAGE" "$INIT"; }
trap cleanup EXIT
rm -rf "$STAGE" "$INIT"
mkdir -p "$STAGE/boot/grub" "$STAGE/marta"
mkdir -p "$INIT/dev" "$INIT/proc" "$INIT/sys" "$INIT/mnt/boot" "$INIT/bin" "$INIT/lib/modules" "$INIT/tmp" "$INIT/run"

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
for app in $(/bin/busybox --list); do
  ln -sf /busybox "$INIT/bin/$app"
done
cp -a "/lib/modules/$KVER" $INIT/lib/modules/
copy_installer_bin() {
  bin_src=$(command -v "$1") || { echo "build-iso: missing host binary $1" >&2; exit 1; }
  name=$(basename "$bin_src")
  rm -f "$INIT/bin/$name"
  cp -L "$bin_src" "$INIT/bin/$name"
  ldd "$bin_src" | awk '/=> \// {print $3} $1 ~ /^\// {print $1}' | while read -r lib; do
    [ -n "$lib" ] || continue
    [ -e "$INIT$lib" ] && continue
    mkdir -p "$INIT$(dirname "$lib")"
    cp -L "$lib" "$INIT$lib"
  done
}
copy_installer_bin cryptsetup
copy_installer_bin dmsetup
copy_installer_bin blkid
cat > $INIT/init <<'EOS'
#!/busybox sh
export PATH=/bin
mount -t proc proc /proc || echo "proc mount failed"
mount -t sysfs sysfs /sys || echo "sys mount failed"
mount -t devtmpfs dev /dev || echo "dev mount failed"
[ -e /dev/console ] || mknod /dev/console c 5 1
mkdir -p /tmp /run
exec 1>/dev/console 2>&1
echo "Marta Dworak installer"
echo "Thank you for showing me how to walk again, on the path to the mountain..."
# Storage + display + input/USB HID so the console keyboard works on bare metal
# (xHCI/EHCI/OHCI/UHCI controllers, USB HID keyboards/mice, PS/2 fallbacks).
for m in virtio_blk virtio_pci ahci ata_piix ata_generic libata scsi_mod sd_mod nvme usb_storage usb-storage uas xhci_hcd xhci-hcd xhci_pci xhci-pci ehci_hcd ehci-hcd ehci_pci ehci-pci ohci_hcd ohci-hcd ohci_pci ohci-pci uhci_hcd uhci-hcd usbcore usb_common usbhid hid hid_generic hid-generic sr_mod cdrom isofs vfat fat nls_ascii nls_cp437 nls_iso8859_1 nls_utf8 crc32c_generic ext2 ext4 dm_mod dm_crypt loop xts aesni_intel tpm tpm_tis tpm_tis_core tpm_crb tpm_vtpm_proxy; do
  modprobe -q "$m" 2>/dev/null || true
done
[ -e /dev/mapper/control ] || { mkdir -p /dev/mapper; mknod /dev/mapper/control c 10 236 2>/dev/null || true; }
[ -e /dev/loop-control ] || mknod /dev/loop-control c 10 237 2>/dev/null || true
i=0
while [ $i -lt 8 ]; do
  [ -e /dev/loop$i ] || mknod /dev/loop$i b 7 $i 2>/dev/null || true
  i=$((i + 1))
done
part_of() {
  disk=$1; n=$2; name=${disk##*/}
  case "$name" in *[0-9]) echo "${disk}p${n}" ;; *) echo "${disk}${n}" ;; esac
}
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
ENCRYPT=""
for x in $(cat /proc/cmdline); do
  case "$x" in
    marta.target=*) TARGET="${x#marta.target=}" ;;
    marta.yes=1) YES=1 ;;
    marta.encrypt=1) ENCRYPT=1 ;;
    marta.encrypt=0) ENCRYPT=0 ;;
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
if [ -z "$ENCRYPT" ]; then
  if [ "$YES" = "1" ]; then
    ENCRYPT=0
  else
    printf "Encrypt the root filesystem with LUKS2? [y/N]: "
    read enc
    case "$enc" in
      y|Y|yes|YES) ENCRYPT=1 ;;
      *) ENCRYPT=0 ;;
    esac
  fi
fi
PASS=""
if [ "$ENCRYPT" = "1" ]; then
  while :; do
    stty -echo 2>/dev/null || true
    printf "Enter LUKS root passphrase (min 8 characters): "
    read p1
    printf "\nRe-enter passphrase: "
    read p2
    printf "\n"
    stty echo 2>/dev/null || true
    if [ "$p1" != "$p2" ]; then
      echo "Passphrases do not match - try again."
      continue
    fi
    if [ ${#p1} -lt 8 ]; then
      echo "Passphrase must be at least 8 characters - try again."
      continue
    fi
    PASS=$p1
    break
  done
fi
if [ "$ENCRYPT" != "1" ]; then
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
fi

# ---- Encrypted install (SEC1): LUKS2 root with detached header on ESP ----
echo "Encrypted install: writing base image ..."
if ! zcat "$SRC" | dd of="$DISK" bs=4M conv=fsync; then
  echo "dd FAILED - target may be partially written; dropping to shell"
  exec /bin/sh
fi
sync
sleep 1
P1=$(part_of "$DISK" 1)
P2=$(part_of "$DISK" 2)
P3=$(part_of "$DISK" 3)
blockdev --rereadpt "$DISK" 2>/dev/null || partprobe "$DISK" 2>/dev/null || true
i=0
while [ $i -lt 20 ] && [ ! -b "$P2" ]; do sleep 1; i=$((i + 1)); done
if [ ! -b "$P2" ] || [ ! -b "$P3" ]; then
  echo "partition devices $P2/$P3 did not appear after writing the image; dropping to shell"
  exec /bin/sh
fi
mkdir -p /tmp
KEY=/tmp/marta-root.key
printf '%s' "$PASS" > "$KEY"
chmod 600 "$KEY"
PASS=""
mkdir -p /mnt/esp /target /tmp/bootfiles
mount -t vfat -o rw "$P2" /mnt/esp || { echo "cannot mount ESP $P2; dropping to shell"; exec /bin/sh; }
HDR=/mnt/esp/marta-root.luks
rm -f "$HDR"
echo "Encrypting root partition $P3 in place (LUKS2, detached header on ESP) ..."
if ! cryptsetup reencrypt --encrypt --type luks2 --header "$HDR" --key-file "$KEY" \
    --batch-mode --reduce-device-size 0 --luks2-metadata-size 16k --luks2-keyslots-size 2M "$P3"; then
  echo "cryptsetup reencrypt failed; removing detached header"
  rm -f "$HDR"
  umount /mnt/esp 2>/dev/null || true
  exec /bin/sh
fi
echo "Opening encrypted root ..."
if ! cryptsetup open --type luks --header "$HDR" --key-file "$KEY" "$P3" marta-root; then
  echo "cryptsetup open failed; dropping to shell"
  exec /bin/sh
fi
DMDEV=""
for d in /sys/block/dm-*; do
  [ -r "$d/dm/name" ] || continue
  if [ "$(cat "$d/dm/name" 2>/dev/null)" = "marta-root" ]; then DMDEV=${d##*/}; break; fi
done
if [ -n "$DMDEV" ]; then
  majmin=$(cat "/sys/class/block/$DMDEV/dev" 2>/dev/null)
  if [ ! -b "/dev/$DMDEV" ] && [ -n "$majmin" ]; then
    maj=${majmin%%:*}
    min=${majmin##*:}
    mknod "/dev/$DMDEV" b "$maj" "$min" 2>/dev/null || true
  fi
  mkdir -p /dev/mapper
  ln -sf "../$DMDEV" /dev/mapper/marta-root
fi
if [ ! -b /dev/mapper/marta-root ]; then
  echo "mapped device /dev/mapper/marta-root is missing (DMDEV='$DMDEV'); dropping to shell"
  exec /bin/sh
fi
if ! mount -t ext2 /dev/mapper/marta-root /target; then
  echo "cannot mount encrypted root; dropping to shell"
  exec /bin/sh
fi
cp /target/boot/vmlinuz /tmp/bootfiles/vmlinuz || { echo "missing /boot/vmlinuz"; exec /bin/sh; }
cp /target/boot/config-* /tmp/bootfiles/ 2>/dev/null || true
KVER=$(cat /target/boot/kver 2>/dev/null || true)
if [ -z "$KVER" ]; then
  KVER=$(ls /target/lib/modules 2>/dev/null | grep -E 'deb13-amd64$' | sort -V | tail -1)
fi
if [ -z "$KVER" ]; then
  echo "cannot determine kernel version; dropping to shell"
  exec /bin/sh
fi
if [ -d /target/boot/grub/themes ]; then
  cp -a /target/boot/grub/themes /tmp/bootfiles/themes 2>/dev/null || true
fi
PARTUUID3=$(blkid -s PARTUUID -o value "$P3")
ESP_UUID=$(blkid -s UUID -o value "$P2")
if [ -z "$PARTUUID3" ] || [ -z "$ESP_UUID" ]; then
  echo "cannot read partition identifiers (PARTUUID='$PARTUUID3' ESP_UUID='$ESP_UUID'); dropping to shell"
  exec /bin/sh
fi
cat > /target/etc/crypttab <<EOF
# <target name> <source device> <key file> <options>
marta-root PARTUUID=$PARTUUID3 none luks,header=/boot/marta-root.luks,discard,noauto
EOF
cat > /target/etc/fstab <<EOF
/dev/mapper/marta-root / ext2 errors=remount-ro 0 1
UUID=$ESP_UUID /boot vfat umask=0077,nofail 0 2
EOF
umount /mnt/esp
mount -t vfat -o rw "$P2" /target/boot || { echo "cannot mount ESP at /boot; dropping to shell"; exec /bin/sh; }
cp /tmp/bootfiles/vmlinuz /target/boot/vmlinuz
cp /tmp/bootfiles/config-* /target/boot/ 2>/dev/null || true
[ -f /tmp/bootfiles/kver ] && cp /tmp/bootfiles/kver /target/boot/kver
mkdir -p /target/boot/grub
if [ -d /tmp/bootfiles/themes ] && [ ! -d /target/boot/grub/themes ]; then
  cp -a /tmp/bootfiles/themes /target/boot/grub/themes
fi
mount --bind /dev /target/dev 2>/dev/null || mount -o bind /dev /target/dev
mount -t proc proc /target/proc
mount -t sysfs sys /target/sys
mkdir -p /target/run /target/tmp
mount -t tmpfs tmpfs /target/run 2>/dev/null || true
cp "$KEY" /target/tmp/marta-root.key
chmod 600 /target/tmp/marta-root.key
HLOOP=$(chroot /target /sbin/losetup -f --show /boot/marta-root.luks 2>/tmp/losetup.err)
if [ -z "$HLOOP" ]; then
  echo "cannot attach detached header loop device: $(cat /tmp/losetup.err 2>/dev/null); dropping to shell"
  exec /bin/sh
fi
echo "Enrolling TPM2/recovery keys in $HLOOP ..."
if chroot /target /usr/bin/systemd-cryptenroll --unlock-key-file=/tmp/marta-root.key --recovery-key "$HLOOP" > /tmp/recovery.out 2>&1; then
  cat /tmp/recovery.out
  KEYLINE=$(grep -E '^[[:space:]]*[a-z0-9]+-[a-z0-9]+-' /tmp/recovery.out | head -n1 | tr -d ' \r')
  if [ -n "$KEYLINE" ]; then echo "Marta recovery key: $KEYLINE"; fi
else
  echo "WARNING: recovery key enrollment failed:"
  cat /tmp/recovery.out 2>/dev/null
fi
if [ -e /dev/tpmrm0 ] || [ -e /dev/tpm0 ]; then
  if chroot /target /usr/bin/systemd-cryptenroll --unlock-key-file=/tmp/marta-root.key --tpm2-device=auto --tpm2-pcrs=7 "$HLOOP" </dev/null > /tmp/tpm.out 2>&1; then
    echo "TPM2 enrollment: ok (PCR 7)"
  else
    echo "TPM2 enrollment: failed (continuing with passphrase/recovery)"
    cat /tmp/tpm.out 2>/dev/null
  fi
else
  echo "TPM2 enrollment: no TPM device detected; passphrase/recovery only"
fi
chroot /target /sbin/losetup -d "$HLOOP" 2>/dev/null || true
echo "Generating encrypted-root initramfs ..."
if ! chroot /target /usr/bin/env PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin /usr/sbin/update-initramfs -u -k "$KVER" > /tmp/initramfs.out 2>&1; then
  echo "update-initramfs FAILED:"
  cat /tmp/initramfs.out 2>/dev/null
  exec /bin/sh
fi
if [ ! -s "/target/boot/initrd.img-$KVER" ]; then
  echo "update-initramfs did not produce /boot/initrd.img-$KVER; dropping to shell"
  exec /bin/sh
fi
CRYPT_OPTS="target=marta-root,source=PARTUUID=$PARTUUID3,key=none,header=/cryptroot/marta-root.luks,luks"
CMDLINE="root=/dev/mapper/marta-root rw cryptopts=$CRYPT_OPTS console=tty0 console=ttyS0,115200n8"
cat > /target/boot/grub/grub.cfg <<EOF
insmod all_video
insmod gfxterm
set gfxmode=auto
set color_normal=white/black
set menu_color_normal=white/black
set menu_color_highlight=white/#931522
if terminal_output gfxterm; then
  if [ -f /grub/themes/marta/theme.txt ]; then
    set theme=/grub/themes/marta/theme.txt
  fi
else
  terminal_output console
fi
set default=0
set timeout=2
search --no-floppy --fs-uuid --set=root $ESP_UUID
menuentry "Marta Dworak — encrypted root" {
  linux /vmlinuz $CMDLINE
  initrd /initrd.img-$KVER
}
EOF
cat > /tmp/efi-grub.cfg <<EOF
set timeout=2
search --no-floppy --fs-uuid --set=root $ESP_UUID
menuentry "Marta Dworak — encrypted root" {
  linux /vmlinuz $CMDLINE
  initrd /initrd.img-$KVER
}
EOF
if [ -f /target/boot/EFI/debian/grub.cfg ]; then
  cp /tmp/efi-grub.cfg /target/boot/EFI/debian/grub.cfg
else
  chroot /target /usr/bin/env PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin /usr/sbin/grub-install --target=x86_64-efi --efi-directory=/boot --boot-directory=/boot --removable --no-nvram --modules="part_gpt fat ext2 search search_fs_uuid search_fs_file chain linux normal configfile echo" > /tmp/grub-efi.out 2>&1 || {
    echo "WARNING: UEFI grub-install failed:"
    cat /tmp/grub-efi.out 2>/dev/null
  }
  mkdir -p /target/boot/EFI/BOOT
  cp /tmp/efi-grub.cfg /target/boot/EFI/BOOT/grub.cfg
fi
echo "Installing BIOS GRUB on $DISK (prefix on ESP) ..."
if ! chroot /target /usr/bin/env PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin /usr/sbin/grub-install --target=i386-pc --boot-directory=/boot \
    --modules="part_gpt fat ext2 search search_fs_uuid linux normal configfile echo" "$DISK" > /tmp/grub-bios.out 2>&1; then
  echo "WARNING: BIOS grub-install failed:"
  cat /tmp/grub-bios.out 2>/dev/null
else
  echo "BIOS GRUB installed on $DISK"
fi
rm -f /target/tmp/marta-root.key "$KEY" /tmp/recovery.out /tmp/tpm.out /tmp/initramfs.out /tmp/grub-efi.out /tmp/grub-bios.out /tmp/losetup.err /tmp/efi-grub.cfg
rm -rf /tmp/bootfiles
sync
umount /target/run 2>/dev/null || true
umount /target/sys 2>/dev/null || true
umount /target/proc 2>/dev/null || true
umount /target/dev 2>/dev/null || true
umount /target/boot 2>/dev/null || true
umount /target 2>/dev/null || true
cryptsetup close marta-root 2>/dev/null || true
sync
echo "done (encrypted). Remove the ISO and reboot."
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

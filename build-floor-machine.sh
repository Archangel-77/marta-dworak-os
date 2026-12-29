#!/usr/bin/env bash
# build-floor-machine.sh — per-machine floor image for amd64, arm64, or riscv64.
# Cross builds need qemu-user-static + binfmt_misc and a Debian trixie host with
# debootstrap. Output: /opt/marta/floor-<arch>.raw (override with MARTA_IMG).
set -euo pipefail

ARCH_IN=${ARCH:-amd64}
case "$ARCH_IN" in
  amd64|x86_64)
    ARCH=amd64; DEB_ARCH=amd64
    QEMU_BIN=qemu-system-x86_64; QEMU_MACHINE=""
    EFI_TARGET=""; QEMU_USER=""; BINFMT=""; KPKG="linux-image-amd64"; SERIAL=ttyS0
    ;;
  arm64|aarch64)
    ARCH=arm64; DEB_ARCH=arm64
    QEMU_BIN=qemu-system-aarch64; QEMU_MACHINE="-M virt -cpu cortex-a72"
    EFI_TARGET="arm64-efi"; QEMU_USER=qemu-aarch64-static; BINFMT=qemu-aarch64
    KPKG="linux-image-arm64"; SERIAL=ttyAMA0
    ;;
  riscv64|riscv)
    ARCH=riscv64; DEB_ARCH=riscv64
    QEMU_BIN=qemu-system-riscv64; QEMU_MACHINE="-M virt"
    EFI_TARGET="riscv64-efi"; QEMU_USER=qemu-riscv64-static; BINFMT=qemu-riscv64
    KPKG="linux-image-riscv64"; SERIAL=ttyS0
    ;;
  *)
    echo "build-floor-machine: unsupported ARCH=$ARCH_IN (use amd64|arm64|riscv64)" >&2
    exit 2
    ;;
esac

FLOOR=${MARTA_FLOOR:-/opt/marta/floor-$ARCH}
IMG=${MARTA_IMG:-/opt/marta/floor-$ARCH.raw}

if [ "$ARCH" != "amd64" ]; then
  command -v "$QEMU_USER" >/dev/null 2>&1 || { echo "cross build needs $QEMU_USER (install qemu-user-static)" >&2; exit 1; }
  [ -e "/proc/sys/fs/binfmt_misc/$BINFMT" ] || { echo "binfmt_misc '$BINFMT' not registered (run: update-binfmts --enable $BINFMT)" >&2; exit 1; }
  if [ ! -d "$FLOOR/etc" ]; then
    mkdir -p "$FLOOR"
    debootstrap --variant=minbase --arch="$DEB_ARCH" --foreign trixie "$FLOOR" http://deb.debian.org/debian
    install -m 755 "$(command -v "$QEMU_USER")" "$FLOOR/usr/bin/$QEMU_USER"
    chroot "$FLOOR" "/debootstrap/debootstrap" --second-stage
  fi
elif [ ! -d "$FLOOR/etc" ]; then
  mkdir -p "$FLOOR"
  debootstrap --variant=minbase trixie "$FLOOR" http://deb.debian.org/debian
fi

# Install systemd/kernel/initramfs inside the target rootfs.
mount --bind /dev "$FLOOR/dev"
mount -t proc proc "$FLOOR/proc"
mount -t sysfs sys "$FLOOR/sys"
cp /etc/resolv.conf "$FLOOR/etc/resolv.conf"
cleanup_pre() {
  umount "$FLOOR/sys" 2>/dev/null || true
  umount "$FLOOR/proc" 2>/dev/null || true
  umount "$FLOOR/dev" 2>/dev/null || true
  rm -f "$FLOOR/etc/resolv.conf"
}
trap cleanup_pre EXIT
chroot "$FLOOR" /bin/bash -c "
  set -e
  sed -i 's/ main\$/ main contrib non-free-firmware/' /etc/apt/sources.list 2>/dev/null || true
  DEBIAN_FRONTEND=noninteractive apt-get update -qq >/dev/null
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq systemd systemd-sysv initramfs-tools kmod e2fsprogs dosfstools $KPKG >/dev/null
  ln -sf /lib/systemd/systemd /sbin/init
  printf 'ext2\\nahci\\nnvme\\nsd_mod\\nusb_storage\\nvirtio_blk\\nvirtio_pci\\n' > /etc/initramfs-tools/modules
  KIMG=\$(ls /boot/vmlinuz-* /boot/vmlinux-* 2>/dev/null | head -1)
  KVER=\$(printf '%s' \"\$KIMG\" | sed -E 's#.*/vmlinu[xz]-##')
  [ -n \"\$KVER\" ] || { echo 'no target kernel installed for $KPKG' >&2; exit 1; }
  ln -sf \"\$(basename \"\$KIMG\")\" /boot/vmlinuz
  update-initramfs -c -k \"\$KVER\"
  sed -i 's/^root:\\*:/root::/' /etc/shadow
  echo \"\$KVER\" > /boot/kver
"
KVER=$(cat "$FLOOR/boot/kver")
cleanup_pre
trap - EXIT

# Build raw image and copy the target rootfs without host kernel leakage.
rm -f "$IMG"
truncate -s 8G "$IMG"
sfdisk --quiet "$IMG" <<'EOF'
label: gpt
start=2048, size=2048, type=21686148-6449-6E6F-744E-656564454649
start=4096, size=131072, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
type=0FC63DAF-8483-4772-8E79-3D69D8477DE4
EOF
LOOP=$(losetup -f --show -P "$IMG")
ESP_DEV="${LOOP}p2"
ROOT_DEV="${LOOP}p3"
mkfs.vfat -F 32 -n MARTAEFI "$ESP_DEV" >/dev/null
mkfs.ext2 -q -F -L marta-root "$ROOT_DEV"
ROOT_UUID=$(blkid -s UUID -o value "$ROOT_DEV")
mkdir -p /mnt/floor /mnt/floor-esp
mount "$ROOT_DEV" /mnt/floor
mount "$ESP_DEV" /mnt/floor-esp
cleanup_img() {
  umount /mnt/floor-esp 2>/dev/null || true
  umount /mnt/floor 2>/dev/null || true
  [ -n "${LOOP:-}" ] && losetup -d "$LOOP" 2>/dev/null || true
}
trap cleanup_img EXIT
tar -C "$FLOOR" -cf - . | tar -C /mnt/floor -xpf -

mkdir -p /mnt/floor/boot/grub
cat > /mnt/floor/boot/grub/grub.cfg <<EOF
set default=0
set timeout=2
menuentry "Marta Dworak" {
  search --no-floppy --fs-uuid --set=root $ROOT_UUID
  linux /boot/vmlinuz root=UUID=$ROOT_UUID rw console=$SERIAL,115200n8 console=tty0
  initrd /boot/initrd.img-$KVER
}
EOF

if [ "$ARCH" = "amd64" ]; then
  apt-get install -y -qq grub-pc-bin grub-efi-amd64-bin grub2-common >/dev/null
  grub-install --target=i386-pc --boot-directory=/mnt/floor/boot \
    --modules="part_gpt ext2 search search_fs_uuid linux normal configfile echo" "$LOOP"
fi
if [ -n "$EFI_TARGET" ]; then
  if [ ! -d "/usr/lib/grub/$EFI_TARGET" ]; then
    apt-get install -y -qq "grub-efi-$ARCH-bin" >/dev/null 2>&1 || true
  fi
  if [ -d "/usr/lib/grub/$EFI_TARGET" ]; then
    grub-install --target="$EFI_TARGET" --efi-directory=/mnt/floor-esp \
      --boot-directory=/mnt/floor/boot --removable --no-nvram \
      --modules="part_gpt fat ext2 search search_fs_uuid linux normal configfile echo"
    mkdir -p /mnt/floor-esp/EFI/BOOT
    cp /mnt/floor/boot/grub/grub.cfg /mnt/floor-esp/EFI/BOOT/grub.cfg
  else
    echo "WARN: GRUB target $EFI_TARGET not installed on host; floor built without EFI bootloader" >&2
  fi
fi
sync
cleanup_img
trap - EXIT
echo "FLOOR-$ARCH BUILT at $IMG (kernel $KVER)"
echo "Boot with: $QEMU_BIN $QEMU_MACHINE -drive file=$IMG,if=virtio,format=raw -boot c -nographic -m 2G -smp 2"

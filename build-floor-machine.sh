#!/usr/bin/env bash
# build-floor-machine.sh â€” per-machine floor image, tuned to one board.
# Use for ARM64 / RISC-V, or any x86-64 box whose controllers the generic
# image does not cover. ARCH selects the debootstrap arch and kernel package.
#
#   ARCH=arm64  ./build-floor-machine.sh
#   ARCH=riscv  ./build-floor-machine.sh
#   ARCH=amd64  ./build-floor-machine.sh   (same as build-floor.sh, board-tuned)
set -euo pipefail

ARCH=${ARCH:-amd64}
FLOOR=/opt/marta/floor-$ARCH
IMG=/opt/marta/floor-$ARCH.raw
KERNEL_ARCH=$([ "$ARCH" = amd64 ] && echo amd64 || echo "$ARCH")
GRUB_PKGS=""
EFI_TARGET=""
case "$ARCH" in
  amd64) GRUB_PKGS="grub-pc-bin grub-efi-amd64-bin"; EFI_TARGET="x86_64-efi" ;;
  arm64) GRUB_PKGS="grub-efi-arm64-bin"; EFI_TARGET="arm64-efi" ;;
  riscv|riscv64) GRUB_PKGS="grub-efi-riscv64-bin"; EFI_TARGET="riscv64-efi" ;;
esac

# 1. Rootfs for this arch
if [ ! -d "$FLOOR/etc" ]; then
  mkdir -p "$FLOOR"
  debootstrap --variant=minbase --arch="$ARCH" trixie "$FLOOR" http://deb.debian.org/debian
fi

# 2. Kernel + modules for this arch
apt-get install -y -qq linux-image-$ARCH initramfs-tools kmod $GRUB_PKGS grub2-common dosfstools >/dev/null
KVER=${KVER:-$(ls /lib/modules/ | grep -E "deb13-$KERNEL_ARCH\$" | sort -V | tail -1)}
cp "/boot/vmlinuz-$KVER" "$FLOOR/boot/vmlinuz"
cp "/boot/config-$KVER" "$FLOOR/boot/config-$KVER"
mkdir -p "$FLOOR/lib/modules"
cp -a "/lib/modules/$KVER" "$FLOOR/lib/modules/"
echo "$KVER" > "$FLOOR/boot/kver"

# 3. Image: GPT (BIOS boot + EFI System + ext2 root), bootable on bare metal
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
cp -a "$FLOOR/." /mnt/floor/

# 4. Init + recovery + board drivers
mount --bind /dev /mnt/floor/dev
mount -t proc proc /mnt/floor/proc
mount -t sysfs sys /mnt/floor/sys
cp /etc/resolv.conf /mnt/floor/etc/resolv.conf
chroot /mnt/floor /bin/bash -c "
  DEBIAN_FRONTEND=noninteractive apt-get update -qq >/dev/null
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq systemd systemd-sysv initramfs-tools kmod >/dev/null
  ln -sf /lib/systemd/systemd /sbin/init
  printf 'ext2\nahci\nnvme\nsd_mod\nusb_storage\n' > /etc/initramfs-tools/modules
  update-initramfs -c -k $KVER
  sed -i 's/^root:\*:/root::/' /etc/shadow
"
# Recovery shell (I2): stock getty@tty1 and serial-getty@ttyS0 are passwordless
# because root's password is empty. Do not add competing gettys on those ttys.
rm -rf /mnt/floor/var/lib/apt/lists/* /mnt/floor/var/cache/apt/* /mnt/floor/etc/resolv.conf
rm -f "$FLOOR"/boot/initrd.img-*
cp "/mnt/floor/boot/initrd.img-$KVER" "$FLOOR/boot/"
mkdir -p /mnt/floor/boot/grub
cat > /mnt/floor/boot/grub/grub.cfg <<EOF
set default=0
set timeout=1
menuentry "Marta Dworak" {
  search --no-floppy --fs-uuid --set=root $ROOT_UUID
  linux /boot/vmlinuz root=UUID=$ROOT_UUID rw console=ttyS0,115200n8 console=tty0
  initrd /boot/initrd.img-$KVER
}
EOF
if [ "$ARCH" = amd64 ]; then
  grub-install --target=i386-pc \
    --boot-directory=/mnt/floor/boot \
    --modules="part_gpt ext2 search search_fs_uuid linux normal configfile echo" \
    "$LOOP"
fi
if [ -n "$EFI_TARGET" ] && [ -d "/usr/lib/grub/$EFI_TARGET" ]; then
  grub-install --target="$EFI_TARGET" \
    --efi-directory=/mnt/floor-esp \
    --boot-directory=/mnt/floor/boot \
    --removable --no-nvram \
    --modules="part_gpt fat ext2 search search_fs_uuid linux normal configfile echo"
  mkdir -p /mnt/floor-esp/EFI/BOOT
  cp /mnt/floor/boot/grub/grub.cfg /mnt/floor-esp/EFI/BOOT/grub.cfg
fi
umount /mnt/floor/sys /mnt/floor/proc /mnt/floor/dev
umount /mnt/floor-esp
sync
umount /mnt/floor
losetup -d "$LOOP"
sync

case "$ARCH" in
  amd64) QEMU_BIN=qemu-system-x86_64 ;;
  arm64) QEMU_BIN=qemu-system-aarch64 ;;
  riscv|riscv64) QEMU_BIN=qemu-system-riscv64 ;;
  *) QEMU_BIN=qemu-system-$ARCH ;;
esac
echo "FLOOR-$ARCH BUILT at $IMG"
echo "Boot with: $QEMU_BIN -drive file=$IMG,if=virtio,format=raw -boot c -nographic -m 2G -smp 4"

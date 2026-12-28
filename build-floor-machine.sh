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
KVER=${KVER:-6.12.117+deb13-$ARCH}

# 1. Rootfs for this arch
if [ ! -d "$FLOOR/etc" ]; then
  mkdir -p "$FLOOR"
  debootstrap --variant=minbase --arch="$ARCH" trixie "$FLOOR" http://deb.debian.org/debian
fi

# 2. Kernel + modules for this arch
apt-get install -y -qq linux-image-$ARCH initramfs-tools kmod >/dev/null
cp "/lib/modules/$KVER/vmlinuz" "$FLOOR/boot/vmlinuz" 2>/dev/null || true
echo "$KVER" > "$FLOOR/boot/kver"

# 3. Image
truncate -s 8G "$IMG"
mkfs.ext2 -q -F "$IMG"
mount -o loop "$IMG" /mnt/floor
cp -a "$FLOOR/." /mnt/floor/
rm -rf /mnt/floor/var/lib/apt/lists/* /mnt/floor/var/cache/apt/*

# 4. Init + recovery + board drivers
mount --bind /dev /mnt/floor/dev
mount -t proc proc /mnt/floor/proc
mount -t sysfs sys /mnt/floor/sys
chroot /mnt/floor /bin/bash -c "
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq systemd systemd-sysv initramfs-tools kmod >/dev/null
  ln -sf /lib/systemd/systemd /sbin/init
  printf 'ext2\nahci\nnvme\nsd_mod\nusb_storage\n' > /etc/initramfs-tools/modules
  update-initramfs -c -k $KVER
  sed -i 's/^root:\*:/' /etc/shadow
"
# Recovery on serial and real console (I2 on bare metal).
for t in marta-rescue marta-rescue-console; do
  cat > /mnt/floor/etc/systemd/system/$t.service <<EOF
[Unit]
Description=marta recovery shell ($t)
DefaultDependencies=no
After=local-fs.target

[Service]
ExecStart=-/sbin/getty 115200 ttyS0
StandardInput=tty
StandardOutput=tty

[Install]
WantedBy=sysinit.target
EOF
  ln -sf /etc/systemd/system/$t.service /mnt/floor/etc/systemd/system/sysinit.target.wants/$t.service
done
umount /mnt/floor/sys /mnt/floor/proc /mnt/floor/dev
sync
umount /mnt/floor
sync

echo "FLOOR-$ARCH BUILT at $IMG"
echo "Boot with: qemu-system-$ARCH -kernel $FLOOR/boot/vmlinuz -initrd $FLOOR/boot/initrd.img-$KVER -append 'console=ttyS0 root=/dev/vda rw' -drive file=$IMG,if=virtio,format=raw -nographic"
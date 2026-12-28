#!/usr/bin/env bash
# build-floor.sh â€” rebuild the marta floor image from nothing.
# Run inside WSL2 Debian (or any Debian 13 with root). Idempotent.
set -euo pipefail

FLOOR=/opt/marta/floor
IMG=/opt/marta/floor.raw
KVER=6.12.117+deb13-amd64

# 1. Rootfs
if [ ! -d "$FLOOR/etc" ]; then
  mkdir -p "$FLOOR"
  debootstrap --variant=minbase trixie "$FLOOR" http://deb.debian.org/debian
fi

# 2. Kernel + modules
apt-get install -y -qq linux-image-amd64 initramfs-tools kmod >/dev/null
cp "/lib/modules/$KVER/vmlinuz" "$FLOOR/boot/vmlinuz" 2>/dev/null || true
echo "$KVER" > "$FLOOR/boot/kver"

# 3. Image (raw, not qcow2 â€” mkfs cannot see qcow2's virtual size)
truncate -s 8G "$IMG"
mkfs.ext2 -q -F "$IMG"
mount -o loop "$IMG" /mnt/floor
cp -a "$FLOOR/." /mnt/floor/
rm -rf /mnt/floor/var/lib/apt/lists/* /mnt/floor/var/cache/apt/*

# 4. Init + recovery shell
# Bare-metal drivers: the same image must boot on real hardware, not just QEMU.
# virtio for QEMU; ahci/nvme/sd_mod for real disks; e1000/igc for real NICs.
mount --bind /dev /mnt/floor/dev
mount -t proc proc /mnt/floor/proc
mount -t sysfs sys /mnt/floor/sys
chroot /mnt/floor /bin/bash -c "
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq systemd systemd-sysv initramfs-tools kmod >/dev/null
  ln -sf /lib/systemd/systemd /sbin/init
  printf 'virtio\nvirtio_blk\nvirtio_pci\next2\nahci\nnvme\nsd_mod\nusb_storage\ne1000\nigc\n' > /etc/initramfs-tools/modules
  update-initramfs -c -k $KVER
  sed -i 's/^root:\*:/' /etc/shadow
"
# Recovery shell on both the serial port and the real console, so I2 holds
# on bare metal where ttyS0 may not exist.
cat > /mnt/floor/etc/systemd/system/marta-rescue.service <<'EOF'
[Unit]
Description=marta recovery shell (no password, no network)
DefaultDependencies=no
After=local-fs.target

[Service]
ExecStart=-/sbin/getty 115200 ttyS0
StandardInput=tty
StandardOutput=tty

[Install]
WantedBy=sysinit.target
EOF
cat > /mnt/floor/etc/systemd/system/marta-rescue-console.service <<'EOF'
[Unit]
Description=marta recovery shell on the real console (bare metal)
DefaultDependencies=no
After=local-fs.target

[Service]
ExecStart=-/sbin/getty 115200 tty1
StandardInput=tty
StandardOutput=tty

[Install]
WantedBy=sysinit.target
EOF
ln -sf /etc/systemd/system/marta-rescue.service /mnt/floor/etc/systemd/system/sysinit.target.wants/marta-rescue.service
ln -sf /etc/systemd/system/marta-rescue-console.service /mnt/floor/etc/systemd/system/sysinit.target.wants/marta-rescue-console.service

# 4b. Ship the marta CLI and daemon into the floor, run the daemon at boot.
if [ -x /mnt/c/Users/gamin/linux-ai/tx/target/release/marta ]; then
  install -m755 /mnt/c/Users/gamin/linux-ai/tx/target/release/marta /mnt/floor/usr/local/bin/marta
  install -m755 /mnt/c/Users/gamin/linux-ai/tx/target/release/daemon /mnt/floor/usr/local/bin/marta-daemon
  cat > /mnt/floor/etc/systemd/system/marta-daemon.service <<'EOF'
[Unit]
Description=marta control plane (utterance -> transaction -> journal)
After=local-fs.target

[Service]
ExecStart=/usr/local/bin/marta-daemon
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF
  ln -sf /etc/systemd/system/marta-daemon.service /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-daemon.service
fi
umount /mnt/floor/sys /mnt/floor/proc /mnt/floor/dev
sync
umount /mnt/floor
sync

# 5. Boot it
qemu-system-x86_64 \
  -kernel "$FLOOR/boot/vmlinuz" \
  -initrd "$FLOOR/boot/initrd.img-$KVER" \
  -append "console=ttyS0 root=/dev/vda rw panic=-1" \
  -drive file="$IMG",if=virtio,format=raw \
  -nographic -no-reboot -m 2G -smp 4
echo "FLOOR BUILT â€” Ctrl-A X to exit QEMU"
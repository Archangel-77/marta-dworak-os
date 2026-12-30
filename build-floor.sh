#!/usr/bin/env bash
# build-floor.sh â€” rebuild the marta floor image from nothing.
# Run inside WSL2 Debian (or any Debian 13 with root). Idempotent.
set -euo pipefail

FLOOR=/opt/marta/floor
IMG=/opt/marta/floor.raw
REPO_DIR=$(cd "$(dirname "$0")" && pwd)
GUI_MODE="${MARTA_GUI:-plasma}"
VOICE_MODE="${MARTA_VOICE:-0}"
NET_MODE="${MARTA_NETWORK:-on}"
APPS_MODE="${MARTA_APPS:-on}"
EXTRAS_MODE="${MARTA_EXTRAS:-on}"
source "$REPO_DIR/scripts/sb-lib.sh"
sb_require

# 1. Rootfs
if [ ! -d "$FLOOR/etc" ]; then
  mkdir -p "$FLOOR"
  debootstrap --variant=minbase trixie "$FLOOR" http://deb.debian.org/debian
fi

# 2. Kernel + modules (derive KVER from what is actually installed)
if [ "$(sb_mode)" = "auto" ]; then
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq shim-signed grub-efi-amd64-signed >/dev/null
fi
apt-get install -y -qq linux-image-amd64 initramfs-tools kmod grub-pc-bin grub-efi-amd64-bin grub2-common dosfstools cryptsetup-bin >/dev/null
KVER=$(ls /lib/modules/ | grep -E 'deb13-amd64$' | sort -V | tail -1)
cp "/boot/vmlinuz-$KVER" "$FLOOR/boot/vmlinuz"
cp "/boot/config-$KVER" "$FLOOR/boot/config-$KVER"
mkdir -p "$FLOOR/lib/modules"
cp -a "/lib/modules/$KVER" "$FLOOR/lib/modules/"
echo "$KVER" > "$FLOOR/boot/kver"

# 3. Image (raw, not qcow2 â€” mkfs cannot see qcow2's virtual size)
rm -f "$IMG"
truncate -s 8G "$IMG"
ESP_SECTORS=131072
if [ "$(sb_mode)" != "off" ]; then ESP_SECTORS=524288; fi
sfdisk --quiet "$IMG" <<EOF
label: gpt
start=2048, size=2048, type=21686148-6449-6E6F-744E-656564454649
start=4096, size=$ESP_SECTORS, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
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

# 4. Init + recovery shell
# Bare-metal drivers: the same image must boot on real hardware, not just QEMU.
# virtio for QEMU; ahci/nvme/sd_mod for real disks; e1000/igc for real NICs.
mount --bind /dev /mnt/floor/dev
mount -t proc proc /mnt/floor/proc
mount -t sysfs sys /mnt/floor/sys
cp /etc/resolv.conf /mnt/floor/etc/resolv.conf
# Persistent apt download/list cache so rebuilds do not re-download GBs.
APT_CACHE_DIR=${MARTA_APT_CACHE:-/var/cache/marta-apt}
mkdir -p "$APT_CACHE_DIR/archives/partial" "$APT_CACHE_DIR/lists/partial" /mnt/floor/var/cache/apt/archives /mnt/floor/var/lib/apt/lists
mount --bind "$APT_CACHE_DIR/archives" /mnt/floor/var/cache/apt/archives
mount --bind "$APT_CACHE_DIR/lists" /mnt/floor/var/lib/apt/lists
CHROME_CACHE=${MARTA_CHROME_CACHE:-$APT_CACHE_DIR/google-chrome-stable_current_amd64.deb}
if [ "$APPS_MODE" != "off" ] && [ "$GUI_MODE" != "off" ]; then
  rm -f /mnt/floor/tmp/marta-chrome.deb
  if [ -n "${MARTA_CHROME_DEB:-}" ] && [ -f "${MARTA_CHROME_DEB}" ]; then
    cp "$MARTA_CHROME_DEB" /mnt/floor/tmp/marta-chrome.deb
  elif [ -s "$CHROME_CACHE" ]; then
    cp "$CHROME_CACHE" /mnt/floor/tmp/marta-chrome.deb
  elif command -v curl >/dev/null 2>&1; then
    mkdir -p "$(dirname "$CHROME_CACHE")"
    if curl -fsSL --max-time 240 -o "$CHROME_CACHE.tmp" \
        "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb" \
        && mv -f "$CHROME_CACHE.tmp" "$CHROME_CACHE"; then
      cp "$CHROME_CACHE" /mnt/floor/tmp/marta-chrome.deb
    else
      rm -f "$CHROME_CACHE.tmp" /mnt/floor/tmp/marta-chrome.deb
      echo "WARN: Google Chrome download failed; floor will build without Chrome (set MARTA_CHROME_DEB for offline builds)" >&2
    fi
  else
    echo "WARN: curl not available and MARTA_CHROME_DEB not set; Chrome will be skipped" >&2
  fi
  if [ -s /mnt/floor/tmp/marta-chrome.deb ] && [ -n "${MARTA_CHROME_SHA256:-}" ]; then
    if ! printf '%s  %s\n' "$MARTA_CHROME_SHA256" /mnt/floor/tmp/marta-chrome.deb | sha256sum -c - >/dev/null 2>&1; then
      rm -f /mnt/floor/tmp/marta-chrome.deb
      echo "WARN: Google Chrome SHA-256 mismatch; Chrome will be skipped" >&2
    fi
  fi
fi
# Encrypted-root initramfs support: copy the detached LUKS header into the
# initrd and collect the TPM2 unlock tools when the installer has configured
# one. Plain (unencrypted) floors skip the copy and are unaffected.
mkdir -p /mnt/floor/etc/initramfs-tools/hooks /mnt/floor/etc/initramfs-tools/scripts/local-top
cat > /mnt/floor/etc/initramfs-tools/hooks/marta-root-luks <<'EOF'
#!/bin/sh
PREREQ=""
prereqs() { echo "$PREREQ"; }
case "$1" in prereqs) prereqs; exit 0 ;; esac
. /usr/share/initramfs-tools/hook-functions
[ -f /boot/marta-root.luks ] || exit 0
mkdir -p "$DESTDIR/cryptroot"
cp -L /boot/marta-root.luks "$DESTDIR/cryptroot/marta-root.luks"
chmod 0600 "$DESTDIR/cryptroot/marta-root.luks"
if [ -x /usr/bin/systemd-cryptsetup ]; then
  copy_exec /usr/bin/systemd-cryptsetup
  mkdir -p "$DESTDIR/usr/lib/x86_64-linux-gnu/cryptsetup"
  if [ -f /usr/lib/x86_64-linux-gnu/cryptsetup/libcryptsetup-token-systemd-tpm2.so ]; then
    cp -a /usr/lib/x86_64-linux-gnu/cryptsetup/libcryptsetup-token-systemd-tpm2.so \
      "$DESTDIR/usr/lib/x86_64-linux-gnu/cryptsetup/"
  fi
  for lib in /usr/lib/x86_64-linux-gnu/libtss2-*.so*; do
    [ -e "$lib" ] || continue
    mkdir -p "$DESTDIR$(dirname "$lib")"
    cp -a "$lib" "$DESTDIR$lib"
  done
fi
manual_add_modules dm_crypt dm_mod tpm tpm_tis tpm_tis_core tpm_crb
exit 0
EOF
chmod 755 /mnt/floor/etc/initramfs-tools/hooks/marta-root-luks
cat > /mnt/floor/etc/initramfs-tools/scripts/local-top/marta-tpm-root <<'EOF'
#!/bin/sh
PREREQ=""
prereqs() { echo "$PREREQ"; }
case "$1" in prereqs) prereqs; exit 0 ;; esac
. /scripts/functions
[ -f /cryptroot/marta-root.luks ] || exit 0
[ -x /usr/bin/systemd-cryptsetup ] || exit 0
cryptopts=$(tr ' ' '\n' </proc/cmdline | sed -n 's/^cryptopts=//p' | head -n1)
[ -n "$cryptopts" ] || exit 0
TARGET=marta-root; SOURCE=; HEADER=/cryptroot/marta-root.luks
OLD_IFS=$IFS; IFS=,
for x in $cryptopts; do
  case "$x" in
    target=*) TARGET=${x#target=} ;;
    source=*) SOURCE=${x#source=} ;;
    header=*) HEADER=${x#header=} ;;
  esac
done
IFS=$OLD_IFS
[ -n "$SOURCE" ] || exit 0
if [ -e "/dev/mapper/$TARGET" ] || dmsetup info "$TARGET" >/dev/null 2>&1; then exit 0; fi
case "$SOURCE" in
  PARTUUID=*)
    u=${SOURCE#PARTUUID=}
    i=0
    while [ $i -lt 30 ] && [ ! -e "/dev/disk/by-partuuid/$u" ]; do sleep 1; i=$((i+1)); done
    [ -e "/dev/disk/by-partuuid/$u" ] && SOURCE="/dev/disk/by-partuuid/$u"
    ;;
esac
if [ ! -e /dev/tpm0 ] && [ ! -e /dev/tpmrm0 ]; then
  echo "marta: no TPM device; falling back to passphrase/recovery" >/dev/console
  exit 0
fi
echo "marta: attempting TPM2 auto-unlock for $TARGET" >/dev/console
if /usr/bin/systemd-cryptsetup attach "$TARGET" "$SOURCE" none "tpm2-device=auto,header=$HEADER,tries=1" </dev/null >/dev/console 2>&1; then
  echo "marta: TPM2 unlock succeeded" >/dev/console
else
  echo "marta: TPM2 unlock failed; falling back to passphrase/recovery" >/dev/console
fi
exit 0
EOF
chmod 755 /mnt/floor/etc/initramfs-tools/scripts/local-top/marta-tpm-root
chroot /mnt/floor /bin/bash -c "
  set -e
  sed -i 's/ main\$/ main contrib non-free-firmware/' /etc/apt/sources.list 2>/dev/null || true
  pkg_ok() { apt-cache policy \"\$1\" 2>/dev/null | grep -q 'Candidate: [^ (]'; }
  DEBIAN_FRONTEND=noninteractive apt-get update -qq >/dev/null
  GPU_PKGS=''
  if [ \"\${MARTA_GPU_LAYER:-vulkan}\" != 'off' ]; then
    GPU_PKGS='mesa-vulkan-drivers libvulkan1 vulkan-tools'
    for p in firmware-amd-graphics firmware-intel-graphics firmware-nvidia-gsp firmware-misc-nonfree \
             intel-media-va-driver intel-media-va-driver-non-free mesa-va-drivers vainfo; do
      if pkg_ok \"\$p\"; then GPU_PKGS=\"\$GPU_PKGS \$p\"; fi
    done
  fi
  GUI_PKGS=''
  if [ \"$GUI_MODE\" != 'off' ]; then
    for p in plasma-workspace plasma-desktop kwin-wayland sddm sddm-theme-maui kscreen systemsettings libpam-systemd libgtk-4-1 libgl1-mesa-dri libegl1 libgles2 dbus; do
      if pkg_ok \"\$p\"; then GUI_PKGS=\"\$GUI_PKGS \$p\"; fi
    done
  fi
  VOICE_PKGS=''
  if [ \"$VOICE_MODE\" = '1' ]; then
    for p in alsa-utils espeak-ng espeak-ng-data; do
      if pkg_ok \"\$p\"; then VOICE_PKGS=\"\$VOICE_PKGS \$p\"; fi
    done
  fi
  NET_PKGS=''
  if [ \"$NET_MODE\" != 'off' ]; then
    for p in network-manager systemd-resolved wpasupplicant wireless-regdb iproute2 iputils-ping curl ca-certificates iw rfkill dbus polkitd libpam-systemd; do
      if pkg_ok \"\$p\"; then NET_PKGS=\"\$NET_PKGS \$p\"; fi
    done
    if [ \"$GUI_MODE\" != 'off' ]; then
      if pkg_ok plasma-nm; then NET_PKGS=\"\$NET_PKGS plasma-nm\"; fi
    fi
    for p in firmware-iwlwifi firmware-realtek firmware-atheros firmware-brcm80211 firmware-mediatek firmware-misc-nonfree \
             wireguard-tools network-manager-openvpn network-manager-openconnect network-manager-vpnc; do
      if pkg_ok \"\$p\"; then NET_PKGS=\"\$NET_PKGS \$p\"; fi
    done
  fi
  APP_PKGS=''
  if [ \"$APPS_MODE\" != 'off' ] && [ \"$GUI_MODE\" != 'off' ]; then
    for p in thunderbird hunspell-en-us hunspell-pl haruna yt-dlp ffmpeg mpv \
             libreoffice libreoffice-kf6 libreoffice-style-breeze libreoffice-l10n-pl \
             hyphen-pl fonts-liberation fonts-crosextra-carlito fonts-crosextra-caladea \
             fonts-noto-core fonts-dejavu; do
      if pkg_ok \"\$p\"; then APP_PKGS=\"\$APP_PKGS \$p\"; fi
    done
  fi
  EXTRA_DESKTOP_PKGS=''
  EXTRA_SYSTEM_PKGS=''
  if [ \"$EXTRAS_MODE\" != 'off' ]; then
    if [ \"$GUI_MODE\" != 'off' ]; then
      for p in pipewire wireplumber pipewire-alsa pipewire-pulse pulseaudio-utils plasma-pa pavucontrol \
               powerdevil upower thermald lm-sensors bluez bluetooth bluedevil \
               cups cups-pk-helper system-config-printer fonts-noto-color-emoji \
               dolphin konsole kate okular gwenview ark kcalc kde-spectacle \
               xdg-desktop-portal-kde kio-extras kde-cli-tools udisks2 exfatprogs \
               ntfs-3g gparted partitionmanager plasma-discover packagekit \
               keepassxc orca kdeconnect sane-utils simple-scan sane-airscan; do
        if pkg_ok \"\$p\"; then EXTRA_DESKTOP_PKGS=\"\$EXTRA_DESKTOP_PKGS \$p\"; fi
      done
    fi
    for p in nftables unattended-upgrades restic fwupd intel-microcode amd64-microcode locales \
             power-profiles-daemon apparmor apparmor-profiles usbguard pciutils; do
      if pkg_ok \"\$p\"; then EXTRA_SYSTEM_PKGS=\"\$EXTRA_SYSTEM_PKGS \$p\"; fi
    done
  fi
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq systemd systemd-sysv initramfs-tools kmod cryptsetup-bin systemd-cryptsetup tpm2-tools cryptsetup-initramfs e2fsprogs grub-pc-bin grub-efi-amd64-bin grub2-common \$GPU_PKGS >/dev/null
  if [ -n \"\$GUI_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$GUI_PKGS >/dev/null
  fi
  if [ -n \"\$VOICE_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$VOICE_PKGS >/dev/null
  fi
  if [ -n \"\$NET_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$NET_PKGS >/dev/null
  fi
  if [ -n \"\$APP_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$APP_PKGS >/dev/null
  fi
  if [ -n \"\$EXTRA_DESKTOP_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$EXTRA_DESKTOP_PKGS >/dev/null
  fi
  if [ -n \"\$EXTRA_SYSTEM_PKGS\" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \$EXTRA_SYSTEM_PKGS >/dev/null
  fi
  if command -v locale-gen >/dev/null 2>&1 && [ -f /etc/locale.gen ]; then
    sed -i 's/^# *pl_PL.UTF-8 UTF-8/pl_PL.UTF-8 UTF-8/; s/^# *en_US.UTF-8 UTF-8/en_US.UTF-8 UTF-8/' /etc/locale.gen
    locale-gen >/dev/null 2>&1 || true
  fi
  if [ -s /tmp/marta-chrome.deb ]; then
    if DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends /tmp/marta-chrome.deb >/dev/null; then
      echo 'Google Chrome installed'
    else
      echo 'WARN: Google Chrome package installation failed' >&2
    fi
    rm -f /tmp/marta-chrome.deb
  fi
  groupadd -f marta-ipc
  groupadd -f netdev
  groupadd -f lpadmin
  if [ \"$GUI_MODE\" != 'off' ]; then
    if ! id marta >/dev/null 2>&1; then
      useradd --create-home --shell /bin/bash --user-group marta
    fi
    passwd -d marta >/dev/null 2>&1 || true
    for g in marta-ipc netdev video render input audio lpadmin bluetooth; do
      if getent group \"\$g\" >/dev/null 2>&1; then usermod -aG \"\$g\" marta; fi
    done
  fi
  ln -sf /lib/systemd/systemd /sbin/init
  printf 'virtio\nvirtio_blk\nvirtio_pci\next2\nahci\nnvme\nsd_mod\nusb_storage\ne1000\nigc\ntpm_tis\ntpm_crb\ndm_crypt\n' > /etc/initramfs-tools/modules
  mkdir -p /etc/modules-load.d
  printf 'tpm_tis\ntpm_crb\ndm_crypt\n' > /etc/modules-load.d/marta-tpm.conf
  update-initramfs -c -k $KVER
  sed -i 's/^root:\*:/root::/' /etc/shadow
  rm -f /etc/systemd/system/multi-user.target.wants/usbguard.service /etc/systemd/system/multi-user.target.wants/usbguard-dbus.service /etc/systemd/system/basic.target.wants/usbguard.service
  ln -sf /dev/null /etc/systemd/system/usbguard.service
"
umount /mnt/floor/var/cache/apt/archives
umount /mnt/floor/var/lib/apt/lists
rm -rf /mnt/floor/var/lib/apt/lists/* /mnt/floor/var/cache/apt/* /mnt/floor/etc/resolv.conf
if [ "$NET_MODE" != "off" ]; then
  mkdir -p /mnt/floor/etc/NetworkManager/conf.d /mnt/floor/etc/systemd/system/multi-user.target.wants
  cat > /mnt/floor/etc/NetworkManager/conf.d/10-marta.conf <<'EOF'
[main]
plugins=keyfile
dhcp=internal
dns=systemd-resolved

[connectivity]
enabled=false
EOF
  ln -sf /usr/lib/systemd/system/NetworkManager.service /mnt/floor/etc/systemd/system/multi-user.target.wants/NetworkManager.service
  ln -sf /usr/lib/systemd/system/systemd-resolved.service /mnt/floor/etc/systemd/system/multi-user.target.wants/systemd-resolved.service
  ln -sfn /run/systemd/resolve/stub-resolv.conf /mnt/floor/etc/resolv.conf
else
  rm -f /mnt/floor/etc/systemd/system/multi-user.target.wants/NetworkManager.service \
    /mnt/floor/etc/systemd/system/multi-user.target.wants/systemd-resolved.service \
    /mnt/floor/etc/NetworkManager/conf.d/10-marta.conf
fi
if [ "$EXTRAS_MODE" != "off" ]; then
  mkdir -p /mnt/floor/etc/systemd/system/multi-user.target.wants \
    /mnt/floor/etc/systemd/system/timers.target.wants \
    /mnt/floor/etc/apt/apt.conf.d /mnt/floor/etc/marta
  if [ "$GUI_MODE" != "off" ]; then
    mkdir -p /mnt/floor/etc/systemd/user/default.target.wants
    for u in pipewire.service pipewire-pulse.service wireplumber.service; do
      if [ -f "/mnt/floor/usr/lib/systemd/user/$u" ]; then
        ln -sf "/usr/lib/systemd/user/$u" "/mnt/floor/etc/systemd/user/default.target.wants/$u"
      fi
    done
  fi
  for u in bluetooth.service cups.service nftables.service upower.service thermald.service fwupd.service power-profiles-daemon.service apparmor.service; do
    if [ -f "/mnt/floor/usr/lib/systemd/system/$u" ]; then
      ln -sf "/usr/lib/systemd/system/$u" "/mnt/floor/etc/systemd/system/multi-user.target.wants/$u"
    fi
  done
  for t in apt-daily.timer apt-daily-upgrade.timer fwupd-refresh.timer; do
    if [ -f "/mnt/floor/usr/lib/systemd/system/$t" ]; then
      ln -sf "/usr/lib/systemd/system/$t" "/mnt/floor/etc/systemd/system/timers.target.wants/$t"
    fi
  done
  cat > /mnt/floor/etc/nftables.conf <<'EOF'
#!/usr/sbin/nft -f
# Marta Dworak default-deny inbound firewall.
flush ruleset

table inet marta_filter {
    chain input {
        type filter hook input priority 0; policy drop;
        iif "lo" accept
        ct state established,related accept
        ct state invalid drop
        meta l4proto icmp accept
        meta l4proto ipv6-icmp accept
        udp dport { 68, 546 } accept
    }
    chain forward {
        type filter hook forward priority 0; policy drop;
    }
    chain output {
        type filter hook output priority 0; policy accept;
    }
}

include "/etc/nftables.d/*.nft"
EOF
  mkdir -p /mnt/floor/etc/nftables.d
  printf '# Optional firewall profiles (e.g. marta-firewall-kdeconnect).\n' > /mnt/floor/etc/nftables.d/kdeconnect.nft
  chmod 644 /mnt/floor/etc/nftables.conf /mnt/floor/etc/nftables.d/kdeconnect.nft
  cat > /mnt/floor/etc/apt/apt.conf.d/20auto-upgrades <<'EOF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Download-Upgradeable-Packages "1";
APT::Periodic::AutocleanInterval "7";
APT::Periodic::Unattended-Upgrade "1";
EOF
  cat > /mnt/floor/etc/marta/backup.conf <<'EOF'
# Restrict to root/owner; configure a restic repository before using `marta-backup run`.
# MARTA_BACKUP_REPO=/srv/backups/marta
# MARTA_BACKUP_PASSWORD_FILE=/root/.config/marta/restic-password
EOF
  chmod 600 /mnt/floor/etc/marta/backup.conf
  cat > /mnt/floor/etc/systemd/system/marta-backup.service <<'EOF'
[Unit]
Description=Marta local restic backup (home + state)
ConditionPathExists=/etc/marta/backup.conf

[Service]
Type=oneshot
ExecStart=/usr/local/bin/marta-backup run
EOF
  cat > /mnt/floor/etc/systemd/system/marta-backup.timer <<'EOF'
[Unit]
Description=Daily Marta backup timer

[Timer]
OnCalendar=daily
RandomizedDelaySec=30m
Persistent=true
Unit=marta-backup.service

[Install]
WantedBy=timers.target
EOF
fi
# Recovery shell (I2): serial ttyS0 stays a stock passwordless root login.
# The default GUI build replaces the tty1 console with SDDM/Plasma; the
# text-only build or GUI fallback uses marta-console.service on tty1.

cat > /mnt/floor/etc/issue <<'EOF'
Marta Dworak OS
"Thank you for showing me how to walk again, on the path to the mountain..."
For the Odra — because a river is a person too.

Debian GNU/Linux 13 \n \l
EOF
cat > /mnt/floor/etc/motd <<'EOF'
"Thank you for showing me how to walk again, on the path to the mountain..."
For the Odra — because a river is a person too.

Welcome home.
EOF

# 4b. Ship the marta CLI and daemon into the floor, run the daemon at boot.
GUI_ENABLED=0
if [ "$GUI_MODE" != "off" ] && [ -f "$REPO_DIR/gui/marta-gui.c" ]; then
  if command -v gcc >/dev/null 2>&1 && command -v pkg-config >/dev/null 2>&1 && pkg-config --exists gtk4; then
    if gcc -O2 -Wall $(pkg-config --cflags gtk4) "$REPO_DIR/gui/marta-gui.c" \
        -o /tmp/marta-gui $(pkg-config --libs gtk4); then
      install -m755 /tmp/marta-gui /mnt/floor/usr/local/bin/marta-gui
      rm -f /tmp/marta-gui
      if [ -x /mnt/floor/usr/bin/startplasma-wayland ] && [ -x /mnt/floor/usr/bin/sddm ]; then
        GUI_ENABLED=1
      else
        echo "WARN: Plasma/SDDM packages missing in floor; falling back to text console" >&2
      fi
    else
      echo "WARN: GUI compile failed; falling back to text console" >&2
    fi
  else
    echo "WARN: gcc/libgtk-4-dev not found on build host; GUI layer disabled" >&2
  fi
fi
if [ -f "$REPO_DIR/PERSONA.md" ]; then
  install -d -m 755 /mnt/floor/usr/share/marta
  install -m 644 "$REPO_DIR/PERSONA.md" /mnt/floor/usr/share/marta/PERSONA.md
fi
if [ -f "$REPO_DIR/scripts/marta-voice" ]; then
  install -m 755 "$REPO_DIR/scripts/marta-voice" /mnt/floor/usr/local/bin/marta-voice
fi
if [ -d "$REPO_DIR/docs" ]; then
  install -d -m 755 /mnt/floor/usr/share/marta/docs
  install -m 644 "$REPO_DIR"/docs/*.md /mnt/floor/usr/share/marta/docs/ 2>/dev/null || true
fi
if [ -f "$REPO_DIR/branding/help/index.html" ]; then
  install -d -m 755 /mnt/floor/usr/share/marta/help
  install -m 644 "$REPO_DIR/branding/help/index.html" /mnt/floor/usr/share/marta/help/index.html
fi
if [ -f "$REPO_DIR/scripts/marta-help" ]; then
  install -m 755 "$REPO_DIR/scripts/marta-help" /mnt/floor/usr/local/bin/marta-help
  mkdir -p /mnt/floor/usr/share/applications
  cat > /mnt/floor/usr/share/applications/marta-help.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Marta Help
Comment=Marta Dworak offline help and persona
Exec=/usr/local/bin/marta-help
Icon=help-contents
Terminal=false
Categories=Utility;Documentation;
EOF
fi
if [ -f "$REPO_DIR/scripts/marta-backup" ]; then
  install -m 755 "$REPO_DIR/scripts/marta-backup" /mnt/floor/usr/local/bin/marta-backup
fi
if [ -f "$REPO_DIR/scripts/marta-reset" ]; then
  install -m 755 "$REPO_DIR/scripts/marta-reset" /mnt/floor/usr/local/bin/marta-reset
fi
if [ -f "$REPO_DIR/scripts/marta-verify-release" ]; then
  install -m 755 "$REPO_DIR/scripts/marta-verify-release" /mnt/floor/usr/local/bin/marta-verify-release
fi
for s in marta-screenlock marta-privacy marta-gpu marta-firewall-kdeconnect marta-voice-import marta-sb; do
  if [ -f "$REPO_DIR/scripts/$s" ]; then
    install -m 755 "$REPO_DIR/scripts/$s" "/mnt/floor/usr/local/bin/$s"
  fi
done
mkdir -p /mnt/floor/usr/lib/systemd/user
cat > /mnt/floor/usr/lib/systemd/user/marta-voice-resident.service <<'EOF'
[Unit]
Description=Optional resident Marta local voice service
ConditionPathExists=%h/.config/marta/voice-resident.conf

[Service]
Type=simple
EnvironmentFile=%h/.config/marta/voice-resident.conf
ExecStart=/usr/local/bin/marta-voice-resident --serve
Restart=on-failure
RestartSec=2
MemoryMax=4G

[Install]
WantedBy=default.target
EOF
if [ "$VOICE_MODE" = "1" ]; then
  install -d -m 755 /mnt/floor/etc/marta /mnt/floor/usr/local/share/marta/voice
  : > /mnt/floor/etc/marta/voice.conf
  if [ -n "${MARTA_WHISPER_BIN:-}" ] && [ -f "${MARTA_WHISPER_BIN}" ]; then
    install -m 755 "$MARTA_WHISPER_BIN" /mnt/floor/usr/local/bin/whisper-cli
    printf 'MARTA_VOICE_STT=/usr/local/bin/whisper-cli\n' >> /mnt/floor/etc/marta/voice.conf
  fi
  if [ -n "${MARTA_STT_MODEL:-}" ] && [ -f "${MARTA_STT_MODEL}" ]; then
    install -m 644 "$MARTA_STT_MODEL" /mnt/floor/usr/local/share/marta/voice/whisper.bin
    printf 'MARTA_STT_MODEL=/usr/local/share/marta/voice/whisper.bin\n' >> /mnt/floor/etc/marta/voice.conf
  fi
  if [ -n "${MARTA_PIPER_BIN:-}" ] && [ -f "${MARTA_PIPER_BIN}" ]; then
    install -m 755 "$MARTA_PIPER_BIN" /mnt/floor/usr/local/bin/piper
    printf 'MARTA_VOICE_TTS=/usr/local/bin/piper\n' >> /mnt/floor/etc/marta/voice.conf
  fi
  if [ -n "${MARTA_TTS_MODEL:-}" ] && [ -f "${MARTA_TTS_MODEL}" ]; then
    install -m 644 "$MARTA_TTS_MODEL" /mnt/floor/usr/local/share/marta/voice/voice.onnx
    printf 'MARTA_TTS_MODEL=/usr/local/share/marta/voice/voice.onnx\n' >> /mnt/floor/etc/marta/voice.conf
    if [ -f "${MARTA_TTS_MODEL}.json" ]; then
      install -m 644 "${MARTA_TTS_MODEL}.json" /mnt/floor/usr/local/share/marta/voice/voice.onnx.json
    elif [ -n "${MARTA_TTS_CONFIG:-}" ] && [ -f "${MARTA_TTS_CONFIG}" ]; then
      install -m 644 "${MARTA_TTS_CONFIG}" /mnt/floor/usr/local/share/marta/voice/voice.onnx.json
    fi
  fi
  if [ "${MARTA_OMNIVOICE_FETCH_REF:-0}" = "1" ] && [ -z "${MARTA_OMNIVOICE_REF_AUDIO:-}" ]; then
    MARTA_OMNIVOICE_REF_AUDIO=/var/tmp/marta-omni-pl-reference.wav
    bash "$REPO_DIR/scripts/fetch-omni-reference.sh" "$MARTA_OMNIVOICE_REF_AUDIO"
  fi
  if [ -n "${MARTA_OMNIVOICE_BIN:-}" ] && [ -f "${MARTA_OMNIVOICE_BIN}" ]; then
    install -m 755 "$MARTA_OMNIVOICE_BIN" /mnt/floor/usr/local/bin/omnivoice-infer
    printf 'MARTA_OMNIVOICE_BIN=/usr/local/bin/omnivoice-infer\n' >> /mnt/floor/etc/marta/voice.conf
  fi
  if [ -n "${MARTA_OMNIVOICE_MODEL:-}" ]; then
    if [ -d "${MARTA_OMNIVOICE_MODEL}" ]; then
      rm -rf /mnt/floor/usr/local/share/marta/voice/omnivoice-model
      cp -a "${MARTA_OMNIVOICE_MODEL}" /mnt/floor/usr/local/share/marta/voice/omnivoice-model
      printf 'MARTA_OMNIVOICE_MODEL=/usr/local/share/marta/voice/omnivoice-model\n' >> /mnt/floor/etc/marta/voice.conf
    else
      printf 'MARTA_OMNIVOICE_MODEL=%s\n' "${MARTA_OMNIVOICE_MODEL}" >> /mnt/floor/etc/marta/voice.conf
    fi
  fi
  if [ -n "${MARTA_OMNIVOICE_REF_AUDIO:-}" ] && [ -f "${MARTA_OMNIVOICE_REF_AUDIO}" ]; then
    install -m 644 "$MARTA_OMNIVOICE_REF_AUDIO" /mnt/floor/usr/local/share/marta/voice/pl-reference.wav
    printf 'MARTA_OMNIVOICE_REF_AUDIO=/usr/local/share/marta/voice/pl-reference.wav\n' >> /mnt/floor/etc/marta/voice.conf
  fi
  for kv in "MARTA_OMNIVOICE_DEVICE=${MARTA_OMNIVOICE_DEVICE:-}" \
            "MARTA_OMNIVOICE_NUM_STEP=${MARTA_OMNIVOICE_NUM_STEP:-}" \
            "MARTA_OMNIVOICE_SPEED=${MARTA_OMNIVOICE_SPEED:-}"; do
    if [ -n "${kv#*=}" ]; then printf '%s\n' "$kv" >> /mnt/floor/etc/marta/voice.conf; fi
  done
  chmod 644 /mnt/floor/etc/marta/voice.conf
fi
CARGO_BIN=""
if command -v cargo >/dev/null 2>&1; then
  CARGO_BIN=$(command -v cargo)
elif [ -x /root/.cargo/bin/cargo ]; then
  CARGO_BIN=/root/.cargo/bin/cargo
elif [ -x "$HOME/.cargo/bin/cargo" ]; then
  CARGO_BIN="$HOME/.cargo/bin/cargo"
fi
if [ -n "$CARGO_BIN" ]; then
  # Always rebuild so image includes the current CLI/daemon/doctor/watchdog.
  if ! (cd "$REPO_DIR/tx" && "$CARGO_BIN" build --release); then
    echo "build-floor: cargo build --release failed" >&2
    exit 1
  fi
else
  echo "build-floor: cargo not found; using existing release binaries" >&2
fi
if [ -x "$REPO_DIR/tx/target/release/marta" ]; then
  mkdir -p /mnt/floor/var/lib/marta
  install -m755 "$REPO_DIR/tx/target/release/marta" /mnt/floor/usr/local/bin/marta
  install -m755 "$REPO_DIR/tx/target/release/daemon" /mnt/floor/usr/local/bin/marta-daemon
  if [ -x "$REPO_DIR/tx/target/release/voice-resident" ]; then
    install -m755 "$REPO_DIR/tx/target/release/voice-resident" /mnt/floor/usr/local/bin/marta-voice-resident
  fi
  if [ -x /usr/local/bin/ollama ]; then
    install -m755 /usr/local/bin/ollama /mnt/floor/usr/local/bin/ollama
    if [ -d /usr/local/lib/ollama ]; then
      mkdir -p /mnt/floor/usr/local/lib/ollama
      CUDA_DIR=""
      case "${MARTA_CUDA:-0}" in
        1|cuda_v12) CUDA_DIR="cuda_v12" ;;
        cuda_v13) CUDA_DIR="cuda_v13" ;;
      esac
      for f in /usr/local/lib/ollama/*; do
        name=$(basename "$f")
        case "$name" in
          cuda_v12|cuda_v13)
            if [ "$name" = "$CUDA_DIR" ]; then cp -a "$f" /mnt/floor/usr/local/lib/ollama/; fi
            continue
            ;;
        esac
        cp -a "$f" /mnt/floor/usr/local/lib/ollama/
      done
    fi
    # Bundle the reduced-tier model (qwen2.5:0.5b) for CPU/weak hardware.
    SMALL_ROOT=""
    for mroot in "${MARTA_OLLAMA_MODELS:-}" /usr/share/ollama/.ollama/models /root/.ollama/models; do
      if [ -n "$mroot" ] && [ -f "$mroot/manifests/registry.ollama.ai/library/qwen2.5/0.5b" ]; then
        SMALL_ROOT="$mroot"
        break
      fi
    done
    if [ -n "$SMALL_ROOT" ]; then
      mkdir -p /mnt/floor/root/.ollama/models/manifests/registry.ollama.ai/library/qwen2.5 /mnt/floor/root/.ollama/models/blobs /mnt/floor/root/.ollama/models/metadata
      cp "$SMALL_ROOT/manifests/registry.ollama.ai/library/qwen2.5/0.5b" /mnt/floor/root/.ollama/models/manifests/registry.ollama.ai/library/qwen2.5/0.5b
      for d in $(grep -o 'sha256:[0-9a-f]*' "$SMALL_ROOT/manifests/registry.ollama.ai/library/qwen2.5/0.5b" | cut -d: -f2 | sort -u); do
        if [ -f "$SMALL_ROOT/blobs/sha256-$d" ]; then cp -a "$SMALL_ROOT/blobs/sha256-$d" /mnt/floor/root/.ollama/models/blobs/; fi
        if [ -f "$SMALL_ROOT/metadata/sha256-$d.json" ]; then cp -a "$SMALL_ROOT/metadata/sha256-$d.json" /mnt/floor/root/.ollama/models/metadata/; fi
      done
    fi
    # Optional full-tier model (qwen2.5:7b-instruct-q4_K_M) bundling.
    if [ "${MARTA_FULL_MODEL:-0}" = "1" ]; then
      FULL_TAG="7b-instruct-q4_K_M"
      FULL_ROOT=""
      for mroot in "${MARTA_OLLAMA_MODELS:-}" /usr/share/ollama/.ollama/models /root/.ollama/models; do
        if [ -n "$mroot" ] && [ -f "$mroot/manifests/registry.ollama.ai/library/qwen2.5/$FULL_TAG" ]; then
          FULL_ROOT="$mroot"
          break
        fi
      done
      if [ -n "$FULL_ROOT" ]; then
        mkdir -p /mnt/floor/root/.ollama/models/manifests/registry.ollama.ai/library/qwen2.5 /mnt/floor/root/.ollama/models/blobs /mnt/floor/root/.ollama/models/metadata
        cp "$FULL_ROOT/manifests/registry.ollama.ai/library/qwen2.5/$FULL_TAG" /mnt/floor/root/.ollama/models/manifests/registry.ollama.ai/library/qwen2.5/$FULL_TAG
        for d in $(grep -o 'sha256:[0-9a-f]*' "$FULL_ROOT/manifests/registry.ollama.ai/library/qwen2.5/$FULL_TAG" | cut -d: -f2 | sort -u); do
          if [ -f "$FULL_ROOT/blobs/sha256-$d" ]; then cp -a "$FULL_ROOT/blobs/sha256-$d" /mnt/floor/root/.ollama/models/blobs/; fi
          if [ -f "$FULL_ROOT/metadata/sha256-$d.json" ]; then cp -a "$FULL_ROOT/metadata/sha256-$d.json" /mnt/floor/root/.ollama/models/metadata/; fi
        done
        echo "Bundled full model qwen2.5:$FULL_TAG"
      else
        echo "WARN: MARTA_FULL_MODEL=1 but qwen2.5:$FULL_TAG not found on host; reduced model only"
      fi
    fi
    cat > /mnt/floor/etc/systemd/system/ollama.service <<'EOF'
[Unit]
Description=ollama local model server
After=local-fs.target

[Service]
Environment=HOME=/root
Environment=OLLAMA_HOST=127.0.0.1:11434
Environment=OLLAMA_MAX_LOADED_MODELS=1
Environment=OLLAMA_KEEP_ALIVE=5m
ExecStart=/usr/local/bin/ollama serve
Restart=on-failure
RestartSec=3
OOMScoreAdjust=500
MemoryHigh=75%
MemoryMax=85%
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
ReadWritePaths=/root/.ollama

[Install]
WantedBy=multi-user.target
EOF
    ln -sf /etc/systemd/system/ollama.service /mnt/floor/etc/systemd/system/multi-user.target.wants/ollama.service
  fi
  if [ -x "$REPO_DIR/tx/target/release/doctor" ]; then
    install -m755 "$REPO_DIR/tx/target/release/doctor" /mnt/floor/usr/local/bin/marta-doctor
  fi
  if [ -x "$REPO_DIR/tx/target/release/watchdog" ]; then
    install -m755 "$REPO_DIR/tx/target/release/watchdog" /mnt/floor/usr/local/bin/marta-watchdog
    cat > /mnt/floor/etc/systemd/system/marta-watchdog.service <<'EOF'
[Unit]
Description=marta journal reconciliation (I3)
After=local-fs.target

[Service]
Type=oneshot
ExecStart=/usr/local/bin/marta-watchdog /var/lib/marta

[Install]
WantedBy=multi-user.target
EOF
    cat > /mnt/floor/etc/systemd/system/marta-watchdog.timer <<'EOF'
[Unit]
Description=marta watchdog timer (I3 reconciliation)

[Timer]
OnBootSec=45s
OnUnitActiveSec=5min
Unit=marta-watchdog.service

[Install]
WantedBy=timers.target
EOF
    ln -sf /etc/systemd/system/marta-watchdog.service /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-watchdog.service
    ln -sf /etc/systemd/system/marta-watchdog.timer /mnt/floor/etc/systemd/system/timers.target.wants/marta-watchdog.timer
    cat > /mnt/floor/etc/systemd/system/marta-health.service <<'EOF'
[Unit]
Description=marta boot health declaration (daemon online, journal reconciled)
After=marta-daemon.service marta-watchdog.service
Requires=marta-daemon.service

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/local/bin/marta-watchdog --health /var/lib/marta /run/marta-healthy

[Install]
WantedBy=multi-user.target
EOF
    ln -sf /etc/systemd/system/marta-health.service /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-health.service
  fi
  cat > /mnt/floor/etc/systemd/system/marta-daemon.service <<'EOF'
[Unit]
Description=marta control plane (utterance -> transaction -> journal)
After=local-fs.target
Before=marta-watchdog.service

[Service]
Environment=HOME=/root
Environment=PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
Environment=OLLAMA_HOST=127.0.0.1:11434
Group=marta-ipc
ExecStart=/usr/local/bin/marta-daemon
Restart=always
RestartSec=2
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectKernelTunables=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
ReadWritePaths=/var/lib/marta /run /root/.ollama

[Install]
WantedBy=multi-user.target
EOF
  ln -sf /etc/systemd/system/marta-daemon.service /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-daemon.service

  # Interactive language session on tty1; exit/Ctrl-C drops to passwordless
  # login (I2). Serial ttyS0 stays a stock getty for recovery.
  cat > /mnt/floor/usr/local/bin/marta-console <<'EOF'
#!/bin/sh
trap 'exec /sbin/agetty --noclear tty1 linux' INT TERM
/usr/local/bin/marta
exec /sbin/agetty --noclear tty1 linux
EOF
  chmod 755 /mnt/floor/usr/local/bin/marta-console
  cat > /mnt/floor/etc/systemd/system/marta-console.service <<'EOF'
[Unit]
Description=Marta Dworak language session on tty1
After=marta-daemon.service ollama.service
Conflicts=getty@tty1.service

[Service]
Type=simple
Environment=HOME=/root
Environment=PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
Environment=OLLAMA_HOST=127.0.0.1:11434
ExecStart=/usr/local/bin/marta-console
StandardInput=tty
StandardOutput=tty
StandardError=tty
TTYPath=/dev/tty1
TTYReset=yes
TTYVHangup=yes
TTYVTDisallocate=yes
Restart=no

[Install]
WantedBy=multi-user.target
EOF
  if [ "$GUI_ENABLED" = "1" ]; then
    install -m755 "$REPO_DIR/scripts/marta-gui-session" /mnt/floor/usr/local/bin/marta-gui-session
    bash "$REPO_DIR/scripts/setup-marta-plasma.sh" /mnt/floor "$REPO_DIR"
  else
    rm -f /mnt/floor/etc/systemd/system/marta-gui.service \
      /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-gui.service \
      /mnt/floor/etc/systemd/system/display-manager.service
    ln -sf /etc/systemd/system/marta-console.service /mnt/floor/etc/systemd/system/multi-user.target.wants/marta-console.service
  fi
  find /mnt/floor/etc/systemd/system -name 'getty@tty1.service' -delete 2>/dev/null || true
fi
rm -f "$FLOOR"/boot/initrd.img-*
cp "/mnt/floor/boot/initrd.img-$KVER" "$FLOOR/boot/"

# 4c. Bootloader: GRUB for BIOS (i386-pc) and UEFI (x86_64-efi).
mkdir -p /mnt/floor/boot/grub/themes/marta
if [ -f "$REPO_DIR/branding/grub-theme/theme.txt" ]; then
  install -m 644 "$REPO_DIR/branding/grub-theme/theme.txt" /mnt/floor/boot/grub/themes/marta/theme.txt
  install -m 644 "$REPO_DIR/branding/marta-wallpaper.png" /mnt/floor/boot/grub/themes/marta/background.png
  if [ -f /usr/share/grub/unicode.pf2 ]; then
    install -m 644 /usr/share/grub/unicode.pf2 /mnt/floor/boot/grub/themes/marta/unicode.pf2
  fi
fi
cat > /mnt/floor/boot/grub/grub.cfg <<EOF
insmod all_video
insmod gfxterm
set gfxmode=auto
set color_normal=white/black
set menu_color_normal=white/black
set menu_color_highlight=white/#931522
if terminal_output gfxterm; then
  if [ -f /boot/grub/themes/marta/theme.txt ]; then
    set theme=/boot/grub/themes/marta/theme.txt
  fi
else
  terminal_output console
fi
set default=0
set timeout=2
search --no-floppy --fs-uuid --set=root $ROOT_UUID
menuentry "Marta Dworak" {
  linux /boot/vmlinuz root=UUID=$ROOT_UUID rw console=ttyS0,115200n8 console=tty0
  initrd /boot/initrd.img-$KVER
}
EOF
grub-install --target=i386-pc \
  --boot-directory=/mnt/floor/boot \
  --modules="part_gpt ext2 search search_fs_uuid linux normal configfile echo" \
  "$LOOP"
if [ "$(sb_mode)" = "auto" ]; then
  sb_debian_files_ok || { echo "build-floor: missing Debian signed shim/GRUB (shim-signed grub-efi-amd64-signed)" >&2; exit 1; }
  mkdir -p /mnt/floor-esp/EFI/BOOT /mnt/floor-esp/EFI/debian
  cp /usr/lib/shim/shimx64.efi.signed /mnt/floor-esp/EFI/BOOT/BOOTX64.EFI
  cp /usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed /mnt/floor-esp/EFI/BOOT/grubx64.efi
  cat > /mnt/floor-esp/EFI/debian/grub.cfg <<EOF
set timeout=2
search --no-floppy --fs-uuid --set=root $ROOT_UUID
menuentry "Marta Dworak" {
  linux /boot/vmlinuz root=UUID=$ROOT_UUID rw console=ttyS0,115200n8 console=tty0
  initrd /boot/initrd.img-$KVER
}
EOF
  echo "Secure Boot floor layout: mode=auto (Debian Microsoft-signed shim + Debian-signed GRUB/kernel; no enrollment)"
else
  grub-install --target=x86_64-efi \
    --efi-directory=/mnt/floor-esp \
    --boot-directory=/mnt/floor/boot \
    --removable --no-nvram \
    --modules="part_gpt fat ext2 search search_fs_uuid search_fs_file chain linux normal configfile echo"
  mkdir -p /mnt/floor-esp/EFI/BOOT
  cp /mnt/floor/boot/grub/grub.cfg /mnt/floor-esp/EFI/BOOT/grub.cfg
  if [ "$(sb_mode)" != "off" ]; then
    cp /mnt/floor-esp/EFI/BOOT/BOOTX64.EFI /tmp/marta-floor-grub.efi
    sb_prepare_efi /mnt/floor-esp /mnt/floor/boot/vmlinuz "/mnt/floor/boot/initrd.img-$KVER" \
      "root=UUID=$ROOT_UUID rw console=ttyS0,115200n8 console=tty0" /tmp/marta-floor-grub.efi
    echo "Secure Boot floor layout: mode=$(sb_mode)"
  fi
fi
umount /mnt/floor/sys /mnt/floor/proc /mnt/floor/dev
umount /mnt/floor-esp
sync
umount /mnt/floor
losetup -d "$LOOP"
sync

# 5. Boot it from the disk (real GRUB chain, no -kernel) in QEMU and verify
# the serial login prompt non-interactively; never leave QEMU waiting on input.
KVM=""
BOOT_TIMEOUT=45
if [ -w /dev/kvm ]; then
  KVM="-enable-kvm -cpu host"
else
  BOOT_TIMEOUT=240
fi
if [ "${MARTA_QEMU_TCG:-0}" = "1" ]; then BOOT_TIMEOUT=240; fi
# Boot a throwaway overlay so guest writes never modify/corrupt the floor image.
BOOT_OVERLAY=/tmp/marta-floor-boot.qcow2
rm -f "$BOOT_OVERLAY"
qemu-img create -q -f qcow2 -b "$IMG" -F raw "$BOOT_OVERLAY"
timeout "$BOOT_TIMEOUT" qemu-system-x86_64 $KVM \
  -drive file="$BOOT_OVERLAY",if=virtio,format=qcow2 \
  -boot c -nographic -no-reboot -m 2G -smp 4 > /tmp/marta-floor-boot.log 2>&1 || true
rm -f "$BOOT_OVERLAY"
if grep -aq "Genesis login:" /tmp/marta-floor-boot.log; then
  echo "FLOOR BUILT — serial login prompt verified"
else
  echo "FLOOR BUILT — boot check did not see login prompt (see /tmp/marta-floor-boot.log; run ./check-os.sh)"
fi

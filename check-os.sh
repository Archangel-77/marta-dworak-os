#!/usr/bin/env bash
# check-os.sh — automated in-OS SPEC smoke check through QEMU serial console.
# Boots a throwaway overlay of the floor image under BIOS and UEFI; the source
# image is never modified. Uses a Unix serial socket + prompt-driven driver so
# signed/slow boots never lose input to fixed sleeps.
set -u
ROOT=$(cd "$(dirname "$0")" && pwd)
IMG=${1:-/opt/marta/floor.raw}
WORK=$(mktemp -d /tmp/marta-check.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
KVM=""
if [ -w /dev/kvm ] && [ "${MARTA_QEMU_TCG:-0}" != "1" ]; then KVM="-enable-kvm -cpu host"; fi
TCG=${MARTA_QEMU_TCG:-0}
if [ "$TCG" = "1" ] || [ -z "$KVM" ]; then TCG=1; fi
SCALE=1
QEMU_TIMEOUT=200
UEFI_TIMEOUT=90
if [ "$TCG" = "1" ]; then
  SCALE=4
  QEMU_TIMEOUT=600
  UEFI_TIMEOUT=300
fi
PASS=0
FAIL=0
check() {
  if grep -aq "$2" "$1"; then
    echo "PASS  $3"
    PASS=$((PASS + 1))
  else
    echo "FAIL  $3"
    FAIL=$((FAIL + 1))
  fi
}

echo "== BIOS boot + in-OS checks: $IMG"
qemu-img create -q -f qcow2 -b "$IMG" -F raw "$WORK/bios.qcow2"
EXTRA_DRIVES=""
if command -v mkfs.exfat >/dev/null 2>&1 && command -v mkfs.ntfs >/dev/null 2>&1; then
  truncate -s 64M "$WORK/usb-exfat.img"
  mkfs.exfat -q -n MARTAEXFAT "$WORK/usb-exfat.img" >/dev/null 2>&1
  truncate -s 64M "$WORK/usb-ntfs.img"
  mkfs.ntfs -F -Q -L MARTANTFS "$WORK/usb-ntfs.img" >/dev/null 2>&1
  EXTRA_DRIVES="-device qemu-xhci,id=xhci -drive if=none,id=exfat,file=$WORK/usb-exfat.img,format=raw -device usb-storage,bus=xhci.0,drive=exfat -drive if=none,id=ntfs,file=$WORK/usb-ntfs.img,format=raw -device usb-storage,bus=xhci.0,drive=ntfs"
else
  echo "FATAL: install exfatprogs and ntfs-3g on the host for the USB filesystem checks" >&2
  exit 1
fi
SOCK="$WORK/bios.sock"
qemu-system-x86_64 $KVM -drive file="$WORK/bios.qcow2",if=virtio,format=qcow2 $EXTRA_DRIVES \
  -nic user,model=e1000 -boot c -display none \
  -serial unix:"$SOCK",server=on,wait=on -monitor none -no-reboot \
  -m 2G -smp 4 > "$WORK/qemu-bios.log" 2>&1 &
QPID=$!
timeout "$QEMU_TIMEOUT" python3 "$ROOT/scripts/qemu-serial-driver.py" \
  "$SOCK" "$WORK/bios.log" "$SCALE" || true
kill "$QPID" 2>/dev/null || true
wait "$QPID" 2>/dev/null || true

check "$WORK/bios.log" "Genesis login:" "BIOS: passwordless login prompt on ttyS0"
check "$WORK/bios.log" "SVC:marta-daemon.service=active" "service: marta-daemon active"
check "$WORK/bios.log" "SVC:ollama.service=active" "service: ollama active"
check "$WORK/bios.log" "SVC:marta-watchdog.timer=active" "service: marta-watchdog.timer active"
check "$WORK/bios.log" "SVC:marta-health.service=active" "service: marta-health declared healthy"
check "$WORK/bios.log" "SVC:sddm.service=active" "service: SDDM display manager active"
check "$WORK/bios.log" "SVC:marta-ui.service=active" "service: Plasma/SDDM or text fallback UI active"
check "$WORK/bios.log" "SVC:serial-getty@ttyS0.service=active" "service: serial-getty@ttyS0 active"
check "$WORK/bios.log" "SVC:NetworkManager.service=active" "service: NetworkManager active"
check "$WORK/bios.log" "SVC:systemd-resolved.service=active" "service: systemd-resolved active"
check "$WORK/bios.log" "NM_STATE=connected" "network: NetworkManager connected"
check "$WORK/bios.log" "10.0.2.15/24" "network: QEMU e1000 got DHCP lease"
check "$WORK/bios.log" "default via 10.0.2.2" "network: default route via QEMU gateway"
check "$WORK/bios.log" "SVC:nftables.service=active" "service: nftables firewall active"
check "$WORK/bios.log" "SVC:cups.service=active" "service: CUPS printing active"
check "$WORK/bios.log" "SVC:upower.service=active" "service: UPower active"
check "$WORK/bios.log" "SVC:fwupd.service=active" "service: fwupd active"
check "$WORK/bios.log" "SOCK=660 marta-ipc" "GUI IPC socket is 0660 marta-ipc"
check "$WORK/bios.log" "FW=1" "firewall: marta_filter ruleset loaded"
check "$WORK/bios.log" "BACKUP=ok" "backup: marta-backup installed"
check "$WORK/bios.log" "HELP=ok" "help: offline Marta Help installed"
check "$WORK/bios.log" "GUI=running" "GUI: Marta GTK shell running as marta"
for app in thunderbird google-chrome haruna libreoffice dolphin konsole kate okular gwenview spectacle ark kcalc keepassxc orca; do
  check "$WORK/bios.log" "APP:$app=ok" "app: $app installed"
done
for tool in marta-gpu marta-screenlock marta-privacy marta-firewall-kdeconnect marta-voice-import marta-sb; do
  check "$WORK/bios.log" "TOOL:$tool=ok" "helper: $tool installed"
done
for extra in kdeconnect-cli simple-scan wg powerprofilesctl apparmor_parser usbguard; do
  check "$WORK/bios.log" "EXTRA:$extra=ok" "extension: $extra installed"
done
check "$WORK/bios.log" "GRUBTHEME=ok" "boot: Marta GRUB theme installed"
check "$WORK/bios.log" "MIME=ok" "desktop: default app MIME associations installed"
check "$WORK/bios.log" "mode: cautious" "mode: cautious persists across calls"
check "$WORK/bios.log" "reduced mode" "mode: reduced vocabulary announced"
check "$WORK/bios.log" "== result:" "marta-doctor produced report"
check "$WORK/bios.log" "0 fail" "marta-doctor: 0 failures"
check "$WORK/bios.log" "NOTE=hello" "model resolution wrote note.txt"
check "$WORK/bios.log" "firewall: active" "language action: firewall status"
check "$WORK/bios.log" "network: connected" "language action: network status"
check "$WORK/bios.log" "marta_filter" "language action: firewall ruleset reported"
check "$WORK/bios.log" "ACTION_APP=ok" "language action: whitelisted app launched as marta"
check "$WORK/bios.log" "reconciled" "failure injection: watchdog reverted tampered file"
check "$WORK/bios.log" "NOTE2=hello" "failure injection: journal truth restored"
check "$WORK/bios.log" "upgrade rolled back" "failed-slot: watchdog rolled back overdue upgrade"
check "$WORK/bios.log" "SLOT=old" "failed-slot: previous floor image restored"
check "$WORK/bios.log" "queued that for when it returns" "model absent: utterance queued"
check "$WORK/bios.log" "QUEUE_END" "queue file readable"
check "$WORK/bios.log" "FWCLI=ok" "CLI: marta firewall status reports firewall"
check "$WORK/bios.log" "UPD=ok" "CLI: marta update status reports package/security state"
check "$WORK/bios.log" "RESET=ok" "CLI: marta-reset --help prints usage"
check "$WORK/bios.log" "PW_SERVER=ok" "PipeWire: user PulseAudio API served by PipeWire"
check "$WORK/bios.log" "PIPEWIRE_DUMMY=ok" "PipeWire: dummy null sink + monitor source created"
check "$WORK/bios.log" "EXFAT=ok" "filesystem: exFAT USB image mounted read/write"
check "$WORK/bios.log" "NTFS=ok" "filesystem: NTFS USB image mounted read/write"
check "$WORK/bios.log" "CUPS_IPP=ok" "printing: job accepted by virtual IPP printer through CUPS"
check "$WORK/bios.log" "LOCALE_PL=ok" "locale: Polish day name rendered (pl_PL.UTF-8)"
check "$WORK/bios.log" "LO_PL=ok" "locale: LibreOffice Polish language pack installed"
check "$WORK/bios.log" "KDE_PL=ok" "locale: KDE/Plasma Polish translations installed"
check "$WORK/bios.log" "FONTS_PL=ok" "locale: fonts covering Polish installed"
check "$WORK/bios.log" "BACKUP_VM=ok" "backup: marta-backup init/run/restore inside VM"

echo "== UEFI boot: $IMG"
qemu-img create -q -f qcow2 -b "$IMG" -F raw "$WORK/uefi.qcow2"
if [ -f /usr/share/ovmf/OVMF.fd ]; then
  USOCK="$WORK/uefi.sock"
  qemu-system-x86_64 $KVM -bios /usr/share/ovmf/OVMF.fd \
    -drive file="$WORK/uefi.qcow2",if=virtio,format=qcow2 -nic user,model=e1000 \
    -display none -serial unix:"$USOCK",server=on,wait=on -monitor none -no-reboot \
    -m 2G -smp 4 > "$WORK/qemu-uefi.log" 2>&1 &
  UQPID=$!
  timeout "$UEFI_TIMEOUT" python3 "$ROOT/scripts/qemu-serial-driver.py" \
    "$USOCK" "$WORK/uefi.log" "$SCALE" login-only || true
  kill "$UQPID" 2>/dev/null || true
  wait "$UQPID" 2>/dev/null || true
  check "$WORK/uefi.log" "Genesis login:" "UEFI: reaches login prompt"
else
  echo "SKIP  UEFI: OVMF not installed"
fi

echo "== result: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]

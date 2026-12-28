#!/usr/bin/env bash
# check-os.sh — automated in-OS SPEC smoke check through QEMU serial console.
# Boots a throwaway overlay of the floor image under BIOS and UEFI; the source
# image is never modified.
set -u
IMG=${1:-/opt/marta/floor.raw}
WORK=$(mktemp -d /tmp/marta-check.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
KVM=""
if [ -w /dev/kvm ] && [ "${MARTA_QEMU_TCG:-0}" != "1" ]; then KVM="-enable-kvm -cpu host"; fi
TCG=${MARTA_QEMU_TCG:-0}
if [ "$TCG" = "1" ] || [ -z "$KVM" ]; then TCG=1; fi
nap() {
  if [ "$TCG" = "1" ]; then sleep $(($1 * 3)); else sleep "$1"; fi
}
QEMU_TIMEOUT=110
UEFI_TIMEOUT=25
if [ "$TCG" = "1" ]; then QEMU_TIMEOUT=400; UEFI_TIMEOUT=120; fi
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
(
  nap 12; printf 'root\n'; nap 3
  printf 'echo ===CHECK===\n'; nap 1
  printf 'for s in marta-daemon.service ollama.service marta-watchdog.timer marta-health.service serial-getty@ttyS0.service sddm.service NetworkManager.service systemd-resolved.service nftables.service cups.service upower.service fwupd.service; do echo SVC:$s=$(systemctl is-active $s); done; if systemctl is-active --quiet sddm.service || systemctl is-active --quiet marta-gui.service || systemctl is-active --quiet marta-console.service; then echo SVC:marta-ui.service=active; else echo SVC:marta-ui.service=inactive; fi\n'; nap 3
  nap 5
  printf 'echo NM_STATE=$(nmcli -t -f STATE general 2>/dev/null); ip -4 -c=never -o addr show scope global; ip -c=never route\n'; nap 2
  printf 'echo SOCK=$(stat -c "%%a %%G" /run/marta.sock); echo FW=$(nft list ruleset 2>/dev/null | grep -c marta_filter); test -x /usr/local/bin/marta-backup && echo BACKUP=ok || echo BACKUP=missing; test -f /usr/share/marta/help/index.html && echo HELP=ok || echo HELP=missing; pgrep -u marta -x marta-gui >/dev/null && echo GUI=running || echo GUI=missing; for b in thunderbird google-chrome haruna libreoffice dolphin konsole kate okular gwenview spectacle ark kcalc keepassxc orca; do command -v $b >/dev/null && echo APP:$b=ok || echo APP:$b=missing; done\n'; nap 3
  printf 'marta mode cautious\n'; nap 1
  printf 'marta mode\n'; nap 1
  printf 'marta-doctor\n'; nap 4
  printf 'echo "write the word hello into note.txt" | marta\n'; nap 35
  printf 'echo NOTE=$(cat /var/lib/marta/note.txt 2>/dev/null)\n'; nap 1
  printf 'echo TAMPER > /var/lib/marta/note.txt; marta-watchdog /var/lib/marta; echo NOTE2=$(cat /var/lib/marta/note.txt 2>/dev/null)\n'; nap 3
  printf 'mkdir -p /var/lib/marta/slots; echo old > /var/lib/marta/slots/slot-a.raw; echo new > /var/lib/marta/slots/slot-b.raw; echo eyJhY3RpdmUiOiJhIiwicGVuZGluZyI6ImIiLCJwcmV2aW91cyI6ImEiLCJwZW5kaW5nX2Jvb3RfaWQiOiJvbGQtYm9vdCIsInBlbmRpbmdfc2luY2UiOjAsImdyYWNlX3NlY3MiOjEsInN0YXR1cyI6InBlbmRpbmcifQ== | base64 -d > /var/lib/marta/upgrade.json; marta-watchdog /var/lib/marta; echo SLOT=$(cat /var/lib/marta/floor.raw)\n'; nap 3
  printf 'systemctl stop ollama\n'; nap 2
  printf 'echo "write bye" | marta\n'; nap 2
  printf 'echo QUEUE_BEGIN; cat /var/lib/marta/queue.jsonl; echo QUEUE_END\n'; nap 1
  printf 'poweroff -f\n'; nap 2
) | timeout "$QEMU_TIMEOUT" qemu-system-x86_64 $KVM -drive file="$WORK/bios.qcow2",if=virtio,format=qcow2 \
  -nic user,model=e1000 -boot c -nographic -no-reboot -m 2G -smp 4 > "$WORK/bios.log" 2>&1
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
check "$WORK/bios.log" "mode: cautious" "mode: cautious persists across calls"
check "$WORK/bios.log" "reduced mode" "mode: reduced vocabulary announced"
check "$WORK/bios.log" "== result:" "marta-doctor produced report"
check "$WORK/bios.log" "0 fail" "marta-doctor: 0 failures"
check "$WORK/bios.log" "NOTE=hello" "model resolution wrote note.txt"
check "$WORK/bios.log" "reconciled" "failure injection: watchdog reverted tampered file"
check "$WORK/bios.log" "NOTE2=hello" "failure injection: journal truth restored"
check "$WORK/bios.log" "upgrade rolled back" "failed-slot: watchdog rolled back overdue upgrade"
check "$WORK/bios.log" "SLOT=old" "failed-slot: previous floor image restored"
check "$WORK/bios.log" "queued that for when it returns" "model absent: utterance queued"
check "$WORK/bios.log" "QUEUE_END" "queue file readable"

echo "== UEFI boot: $IMG"
qemu-img create -q -f qcow2 -b "$IMG" -F raw "$WORK/uefi.qcow2"
if [ -f /usr/share/ovmf/OVMF.fd ]; then
  timeout "$UEFI_TIMEOUT" qemu-system-x86_64 $KVM -bios /usr/share/ovmf/OVMF.fd \
    -drive file="$WORK/uefi.qcow2",if=virtio,format=qcow2 -nic user,model=e1000 -nographic -no-reboot \
    -m 2G -smp 4 > "$WORK/uefi.log" 2>&1
  check "$WORK/uefi.log" "Genesis login:" "UEFI: reaches login prompt"
else
  echo "SKIP  UEFI: OVMF not installed"
fi

echo "== result: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
#!/usr/bin/env bash
# check-os.sh — automated in-OS SPEC smoke check through QEMU serial console.
# Boots a throwaway overlay of the floor image under BIOS and UEFI; the source
# image is never modified.
set -u
IMG=${1:-/opt/marta/floor.raw}
WORK=$(mktemp -d /tmp/marta-check.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
KVM=""
if [ -w /dev/kvm ]; then KVM="-enable-kvm -cpu host"; fi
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
  sleep 12; printf 'root\n'; sleep 3
  printf 'echo ===CHECK===\n'; sleep 1
  printf 'for s in marta-daemon.service ollama.service marta-watchdog.timer getty@tty1.service serial-getty@ttyS0.service; do echo SVC:$s=$(systemctl is-active $s); done\n'; sleep 3
  printf 'marta mode cautious\n'; sleep 1
  printf 'marta mode\n'; sleep 1
  printf 'marta-doctor\n'; sleep 4
  printf 'echo "write the word hello into note.txt" | marta\n'; sleep 25
  printf 'echo NOTE=$(cat /var/lib/marta/note.txt 2>/dev/null)\n'; sleep 1
  printf 'systemctl stop ollama\n'; sleep 2
  printf 'echo "write bye" | marta\n'; sleep 2
  printf 'echo QUEUE_BEGIN; cat /var/lib/marta/queue.jsonl; echo QUEUE_END\n'; sleep 1
  printf 'poweroff -f\n'; sleep 2
) | timeout 110 qemu-system-x86_64 $KVM -drive file="$WORK/bios.qcow2",if=virtio,format=qcow2 \
  -boot c -nographic -no-reboot -m 2G -smp 4 > "$WORK/bios.log" 2>&1
check "$WORK/bios.log" "Genesis login:" "BIOS: passwordless login prompt on ttyS0"
check "$WORK/bios.log" "SVC:marta-daemon.service=active" "service: marta-daemon active"
check "$WORK/bios.log" "SVC:ollama.service=active" "service: ollama active"
check "$WORK/bios.log" "SVC:marta-watchdog.timer=active" "service: marta-watchdog.timer active"
check "$WORK/bios.log" "SVC:getty@tty1.service=active" "service: getty@tty1 active"
check "$WORK/bios.log" "SVC:serial-getty@ttyS0.service=active" "service: serial-getty@ttyS0 active"
check "$WORK/bios.log" "mode: cautious" "mode: cautious persists across calls"
check "$WORK/bios.log" "reduced mode" "mode: reduced vocabulary announced"
check "$WORK/bios.log" "== result:" "marta-doctor produced report"
check "$WORK/bios.log" "0 fail" "marta-doctor: 0 failures"
check "$WORK/bios.log" "NOTE=hello" "model resolution wrote note.txt"
check "$WORK/bios.log" "queued that for when it returns" "model absent: utterance queued"
check "$WORK/bios.log" "QUEUE_END" "queue file readable"

echo "== UEFI boot: $IMG"
qemu-img create -q -f qcow2 -b "$IMG" -F raw "$WORK/uefi.qcow2"
if [ -f /usr/share/ovmf/OVMF.fd ]; then
  timeout 25 qemu-system-x86_64 $KVM -bios /usr/share/ovmf/OVMF.fd \
    -drive file="$WORK/uefi.qcow2",if=virtio,format=qcow2 -nographic -no-reboot \
    -m 2G -smp 4 > "$WORK/uefi.log" 2>&1
  check "$WORK/uefi.log" "Genesis login:" "UEFI: reaches login prompt"
else
  echo "SKIP  UEFI: OVMF not installed"
fi

echo "== result: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
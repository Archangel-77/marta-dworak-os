#!/usr/bin/env python3
"""Drive a QEMU Unix serial socket for check-os.sh.

Reads boot output, logs in as root (passwordless), runs the validation commands
sequentially waiting for the shell prompt after each, and writes the full serial
transcript to the log file. No fixed sleeps: login/command completion is detected
from the prompt, with per-step timeouts scaled for TCG.
"""
import os
import select
import socket
import sys
import time


def main():
    if len(sys.argv) < 4:
        print("usage: qemu-serial-driver.py <socket> <log> <timeout-scale> [login-only]", file=sys.stderr)
        return 2
    sock_path, log_path, scale_s = sys.argv[1], sys.argv[2], sys.argv[3]
    login_only = len(sys.argv) > 4 and sys.argv[4] == "login-only"
    scale = float(scale_s)

    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    deadline = time.time() + 15
    while True:
        try:
            s.connect(sock_path)
            break
        except OSError:
            if time.time() > deadline:
                print("driver: cannot connect serial socket", file=sys.stderr)
                return 1
            time.sleep(0.05)

    log = open(log_path, "wb", buffering=0)
    buf = bytearray()

    def pump(timeout):
        end = time.time() + timeout
        while time.time() < end:
            r, _, _ = select.select([s], [], [], 0.2)
            if not r:
                continue
            data = s.recv(65536)
            if not data:
                return False
            buf.extend(data)
            log.write(data)
        return True

    def wait_for(needle, timeout, start=0):
        end = time.time() + timeout
        while time.time() < end:
            if needle in bytes(buf[start:]):
                return True
            if not pump(min(0.5, max(0.05, end - time.time()))):
                break
        return needle in bytes(buf[start:])

    if not wait_for(b"Genesis login:", 60 * scale):
        print("driver: login prompt not seen", file=sys.stderr)
        return 1
    if login_only:
        return 0

    s.sendall(b"root\r")
    if not wait_for(b"root@Genesis", 20 * scale):
        print("driver: root shell prompt not seen", file=sys.stderr)
        return 1
    # Wait for the prompt end, then disable echo so command output is clean.
    wait_for(b"# ", 5 * scale, max(0, len(buf) - 4096))
    s.sendall(b"stty -echo\r")
    time.sleep(0.3)
    pump(0.5)

    commands = [
        ("services", "for s in marta-daemon.service ollama.service marta-watchdog.timer marta-health.service serial-getty@ttyS0.service sddm.service NetworkManager.service systemd-resolved.service nftables.service cups.service upower.service fwupd.service; do echo SVC:$s=$(systemctl is-active $s); done; if systemctl is-active --quiet sddm.service || systemctl is-active --quiet marta-gui.service || systemctl is-active --quiet marta-console.service; then echo SVC:marta-ui.service=active; else echo SVC:marta-ui.service=inactive; fi", 15),
        ("network", "echo NM_STATE=$(nmcli -t -f STATE general 2>/dev/null); ip -4 -c=never -o addr show scope global; ip -c=never route", 15),
        ("wait-gui", "i=0; while [ $i -lt 45 ] && ! pgrep -u marta -x marta-gui >/dev/null; do sleep 1; i=$((i+1)); done", 50),
        ("inventory", "echo SOCK=$(stat -c \"%a %G\" /run/marta.sock); echo FW=$(nft list ruleset 2>/dev/null | grep -c marta_filter); test -x /usr/local/bin/marta-backup && echo BACKUP=ok || echo BACKUP=missing; test -f /usr/share/marta/help/index.html && echo HELP=ok || echo HELP=missing; pgrep -u marta -x marta-gui >/dev/null && echo GUI=running || echo GUI=missing; for b in thunderbird google-chrome haruna libreoffice dolphin konsole kate okular gwenview spectacle ark kcalc keepassxc orca; do command -v $b >/dev/null && echo APP:$b=ok || echo APP:$b=missing; done; for b in marta-gpu marta-screenlock marta-privacy marta-firewall-kdeconnect marta-voice-import marta-sb; do test -x /usr/local/bin/$b && echo TOOL:$b=ok || echo TOOL:$b=missing; done; for b in kdeconnect-cli simple-scan wg powerprofilesctl apparmor_parser usbguard; do command -v $b >/dev/null && echo EXTRA:$b=ok || echo EXTRA:$b=missing; done; test -f /boot/grub/themes/marta/theme.txt && echo GRUBTHEME=ok || echo GRUBTHEME=missing; grep -q google-chrome /home/marta/.config/mimeapps.list && echo MIME=ok || echo MIME=missing", 20),
        ("mode-cautious", "marta mode cautious", 15),
        ("mode-show", "marta mode", 15),
        ("doctor", "marta-doctor", 30),
        ("model-write", "echo \"write the word hello into note.txt\" | marta", 150),
        ("note", "echo NOTE=$(cat /var/lib/marta/note.txt 2>/dev/null)", 10),
        ("action-firewall", "echo \"firewall status\" | marta", 15),
        ("action-network", "echo \"network status\" | marta", 15),
        ("action-app", "echo \"open calculator\" | marta", 15),
        ("action-app-check", "pgrep -u marta -x kcalc >/dev/null && echo ACTION_APP=ok || echo ACTION_APP=missing", 10),
        ("tamper", "echo TAMPER > /var/lib/marta/note.txt; marta-watchdog /var/lib/marta; echo NOTE2=$(cat /var/lib/marta/note.txt 2>/dev/null)", 15),
        ("slots", "mkdir -p /var/lib/marta/slots; echo old > /var/lib/marta/slots/slot-a.raw; echo new > /var/lib/marta/slots/slot-b.raw; echo eyJhY3RpdmUiOiJhIiwicGVuZGluZyI6ImIiLCJwcmV2aW91cyI6ImEiLCJwZW5kaW5nX2Jvb3RfaWQiOiJvbGQtYm9vdCIsInBlbmRpbmdfc2luY2UiOjAsImdyYWNlX3NlY3MiOjEsInN0YXR1cyI6InBlbmRpbmcifQ== | base64 -d > /var/lib/marta/upgrade.json; marta-watchdog /var/lib/marta; echo SLOT=$(cat /var/lib/marta/floor.raw)", 15),
        ("cli-misc", "marta firewall status 2>&1 | tee /tmp/fwcli.txt | head -3; grep -qi firewall /tmp/fwcli.txt && echo FWCLI=ok || echo FWCLI=missing; marta update status 2>&1 | tee /tmp/upd.txt | head -5; grep -qiE 'update|package|security|upgrade' /tmp/upd.txt && echo UPD=ok || echo UPD=missing; marta-reset --help 2>&1 | grep -qiE 'reset|usage' && echo RESET=ok || echo RESET=missing", 30),
        ("pipewire", """uid=$(id -u marta); R=/run/user/$uid; i=0; while [ $i -lt 30 ] && [ ! -S $R/pipewire-0 ]; do sleep 1; i=$((i+1)); done; runuser -u marta -- env XDG_RUNTIME_DIR=$R DBUS_SESSION_BUS_ADDRESS=unix:path=$R/bus sh -c 'pactl info 2>/dev/null | grep -qi pipewire && echo PW_SERVER=ok || echo PW_SERVER=missing; m=$(pactl load-module module-null-sink sink_name=marta_test_sink 2>/dev/null); if [ -n "$m" ] && pactl list short sinks 2>/dev/null | grep -q marta_test_sink && pactl list short sources 2>/dev/null | grep -q marta_test_sink; then echo PIPEWIRE_DUMMY=ok; else echo PIPEWIRE_DUMMY=missing; fi'""", 45),
        ("usb-fs", """i=0; while [ $i -lt 40 ] && { [ ! -e /dev/disk/by-label/MARTAEXFAT ] || [ ! -e /dev/disk/by-label/MARTANTFS ]; }; do sleep 1; i=$((i+1)); done; mkdir -p /mnt/exfat /mnt/ntfs; if mount -t exfat /dev/disk/by-label/MARTAEXFAT /mnt/exfat 2>/dev/null; then echo exfat-ok > /mnt/exfat/test.txt; sync; grep -qx exfat-ok /mnt/exfat/test.txt && echo EXFAT=ok || echo EXFAT=bad; umount /mnt/exfat 2>/dev/null; else echo EXFAT=mountfail; fi; if mount -t ntfs3 /dev/disk/by-label/MARTANTFS /mnt/ntfs 2>/dev/null || mount -t ntfs-3g /dev/disk/by-label/MARTANTFS /mnt/ntfs 2>/dev/null; then echo ntfs-ok > /mnt/ntfs/test.txt; sync; grep -qx ntfs-ok /mnt/ntfs/test.txt && echo NTFS=ok || echo NTFS=bad; umount /mnt/ntfs 2>/dev/null; else echo NTFS=mountfail; fi""", 60),
        ("cups-ipp", """pkill -x ippeveprinter 2>/dev/null; rm -rf /tmp/ipp-spool; mkdir -p /tmp/ipp-spool; (cd /tmp/ipp-spool && exec ippeveprinter -p 18631 -r off -d /tmp/ipp-spool -k -f text/plain,application/pdf 'Marta Virtual Printer') >/tmp/ippeve.log 2>&1 & sleep 2; lpadmin -p marta-vip -E -v ipp://127.0.0.1:18631/ipp/print -m raw >/tmp/lpadmin.log 2>&1 || lpadmin -p marta-vip -E -v ipp://127.0.0.1:18631/ipp/print >>/tmp/lpadmin.log 2>&1; cupsenable marta-vip 2>/dev/null; cupsaccept marta-vip 2>/dev/null; printf 'marta-ipp-test\\n' | lp -d marta-vip -t marta-test >/tmp/lp.log 2>&1; sleep 5; if grep -rqi marta-ipp-test /tmp/ipp-spool 2>/dev/null; then echo CUPS_IPP=ok; else echo CUPS_IPP=fail; fi; tail -5 /tmp/ippeve.log /tmp/lp.log /tmp/lpadmin.log 2>/dev/null | tail -15""", 40),
        ("locale-pl", """LANG=pl_PL.UTF-8 LC_ALL=pl_PL.UTF-8 date -d 2026-12-30 +%A | grep -qi roda && echo LOCALE_PL=ok || echo LOCALE_PL=missing; test -f /usr/lib/libreoffice/share/registry/Langpack-pl.xcd && echo LO_PL=ok || echo LO_PL=missing; ls /usr/share/locale/pl/LC_MESSAGES/*.mo >/dev/null 2>&1 && echo KDE_PL=ok || echo KDE_PL=missing; fc-list :lang=pl family 2>/dev/null | grep -q . && echo FONTS_PL=ok || echo FONTS_PL=missing""", 20),
        ("backup-run", """rm -rf /tmp/marta-restic /tmp/marta-restore /tmp/marta-backup.pass /tmp/marta-backup.conf; printf 'test-backup-pass\\n' > /tmp/marta-backup.pass; chmod 600 /tmp/marta-backup.pass; printf 'MARTA_BACKUP_REPO=/tmp/marta-restic\\nMARTA_BACKUP_PASSWORD_FILE=/tmp/marta-backup.pass\\nMARTA_BACKUP_PATHS="/var/lib/marta"\\n' > /tmp/marta-backup.conf; chmod 600 /tmp/marta-backup.conf; echo BACKUP_SAMPLE > /var/lib/marta/backup-sample.txt; if MARTA_BACKUP_CONF=/tmp/marta-backup.conf marta-backup init >/tmp/bk.log 2>&1 && MARTA_BACKUP_CONF=/tmp/marta-backup.conf marta-backup run >>/tmp/bk.log 2>&1 && MARTA_BACKUP_CONF=/tmp/marta-backup.conf marta-backup restore latest /tmp/marta-restore >>/tmp/bk.log 2>&1 && [ -f /tmp/marta-restore/var/lib/marta/backup-sample.txt ]; then echo BACKUP_VM=ok; else echo BACKUP_VM=fail; tail -10 /tmp/bk.log; fi""", 120),
        ("stop-ollama", "systemctl stop ollama", 15),
        ("model-absent", "echo \"write bye\" | marta", 15),
        ("queue", "echo QUEUE_BEGIN; cat /var/lib/marta/queue.jsonl; echo QUEUE_END", 10),
    ]
    prompt = b"root@Genesis:~# "
    for name, cmd, timeout in commands:
        start = len(buf)
        s.sendall(cmd.encode() + b"\r")
        ok = wait_for(prompt, timeout * scale, start)
        if not ok:
            # Preserve evidence and try to continue; check-os will report failures.
            log.write(("\n[driver] command timed out: %s\n" % name).encode())
            s.sendall(b"\x03\r")
            wait_for(prompt, 5 * scale, start)
    s.sendall(b"poweroff -f\r")
    pump(3)
    return 0


if __name__ == "__main__":
    sys.exit(main())

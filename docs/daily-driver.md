# Daily-driver completeness pass

This pass fills the gap between "Plasma with a few apps" and a complete
personal OS: audio, laptop power, Bluetooth, printing, KDE daily apps,
removable media, firewall, maintenance, backup, firmware, accessibility, and an
offline help hub.

Everything in this pass is enabled by default for normal builds and can be
skipped with `MARTA_EXTRAS=off ./build-floor.sh`. Desktop packages are only
installed in graphical builds (`MARTA_GUI` not `off`); system packages such as
the firewall, backup tool, update timers, firmware tools, and locale data are
installed in text-only builds too.

## Audio — PipeWire

Installed: `pipewire`, `wireplumber`, `pipewire-alsa`, `pipewire-pulse`,
`plasma-pa`, `pavucontrol`.

User units (`pipewire.service`, `pipewire-pulse.service`,
`wireplumber.service`) are enabled for the `marta` session through
`/etc/systemd/user/default.target.wants`. Plasma gets the volume applet, Chrome,
Thunderbird, Haruna, and the voice helper share a normal PipeWire/Pulse audio
server, and `alsa-utils` (`arecord`/`aplay`) remains available when
`MARTA_VOICE=1` is used.

Check after login:

```bash
systemctl --user status pipewire wireplumber pipewire-pulse
wpctl status
```

## Laptop power and thermal

Installed: `powerdevil` (Plasma battery/brightness/suspend), `upower`,
`thermald`, `lm-sensors`. Services are enabled when their unit exists in the
floor (`upower.service`, `thermald.service`). `thermald` is mainly useful on
Intel hardware and may exit harmlessly on other CPUs; `lm-sensors` provides
`/usr/bin/sensors`.

## Bluetooth and printing

- **Bluetooth:** `bluez`, `bluetooth`, `bluedevil`; `bluetooth.service` is
  enabled and `marta` is added to the `bluetooth` group when present. Use the
  Plasma Bluetooth applet or `bluetoothctl`.
- **Printing:** `cups`, `cups-pk-helper`, `system-config-printer`;
  `cups.service` is enabled when available and `marta` is in `lpadmin`.
  Configure printers from Plasma System Settings or `system-config-printer`.
- **Emoji:** `fonts-noto-color-emoji` is installed for Chrome, Thunderbird,
  LibreOffice, and Haruna.

## KDE desktop essentials

Installed in graphical builds:

- `dolphin` (file manager), `konsole` (terminal), `kate` (editor),
  `okular` (PDF), `gwenview` (images), `kde-spectacle` (screenshots), `ark`
  (archives), `kcalc` (calculator).
- Integration: `xdg-desktop-portal-kde`, `kio-extras`, `kde-cli-tools` so
  Chrome, Thunderbird, LibreOffice, and Haruna use KDE file dialogs and
  portals correctly.
- Removable media: `udisks2`, `exfatprogs`, `ntfs-3g`, `gparted`, and
  `partitionmanager`.
- Package UI: `plasma-discover` + `packagekit` (optional; apt CLI still works).
  Package installs are not part of the transaction journal/A-B floor image —
  only `/var/lib/marta` state is journaled by Marta, and floor upgrades remain
  `marta upgrade`.
- Password manager: `keepassxc`.

Launch these from the Plasma application overview (**Meta**) or from a
terminal. The full-screen Marta GTK shell sits on top; **Alt+Tab** switches to
desktop apps.

## Firewall, updates, and backup

### Firewall

`nftables` is installed with `/etc/nftables.conf`:

- default **drop** for input and forward;
- loopback, established/related traffic, ICMP/ICMPv6, and DHCP client replies
  allowed;
- output allowed.

`nftables.service` is enabled. Check with:

```bash
marta firewall status
sudo nft list ruleset
```

No SSH/web server or other inbound service is installed; Ollama remains
bound to `127.0.0.1:11434`.

### Package updates vs floor upgrades

- **Security/package updates:** `unattended-upgrades` is installed with
  `/etc/apt/apt.conf.d/20auto-upgrades` enabling periodic list updates,
  downloads, cleanup, and unattended upgrades; `apt-daily.timer` and
  `apt-daily-upgrade.timer` are enabled when present.
- **Floor/image upgrades:** continue using the existing A/B versioned slot
  mechanism (`marta upgrade <image>`, health confirmation/rollback). Package
  updates modify the running floor; the A/B slot mechanism rolls back floor
  images, not individual apt transactions.

Check update status with:

```bash
marta update status    # unattended-upgrades state + upgradable package count
marta upgrade --status  # A/B floor slot state
```

`/var/lib/marta` state is never modified by either upgrade path, and
`unattended-upgrades` only touches apt packages.

### Backup — restic

`restic` is installed and wrapped by `marta-backup`. Configure
`/etc/marta/backup.conf`:

```ini
MARTA_BACKUP_REPO=/srv/backups/marta
MARTA_BACKUP_PASSWORD_FILE=/root/.config/marta/restic-password
# MARTA_BACKUP_PATHS="/home/marta /var/lib/marta"
```

The password file must be readable only by root (`chmod 600`). Usage:

```bash
sudo marta-backup status
sudo marta-backup init
sudo marta-backup run          # backs up /home/marta and /var/lib/marta
sudo marta-backup snapshots
sudo marta-backup restore <snapshot> /path/to/restore
sudo marta-backup enable-timer   # daily marta-backup.timer (after configuring repo)
sudo marta-backup disable-timer
```

The backup repository should be on a separate local disk or removable medium;
restic encrypts snapshots with the configured password. `marta-backup.timer`
is installed but only enabled when you run `marta-backup enable-timer` after
configuring the repository and password file. `marta-backup status` reports
whether the timer is active.

### Reset, recovery, and release verification

```bash
sudo marta-reset --state-only --yes  # move /var/lib/marta aside; /home/marta preserved
marta-reset --recovery               # print factory reinstall / rescue steps
marta-verify-release <release-dir>   # verify SHA256SUMS + optional GPG signatures
```

`marta-reset --state-only --yes` renames `/var/lib/marta` to
`/var/lib/marta.reset-TIMESTAMP` and creates a clean state directory; it does
not touch `/home/marta` or the booted floor. Full factory reset is a floor
reinstall from the Marta ISO/USB; back up your home/state first with
`marta-backup run` and restore afterward. Serial rescue remains on ttyS0.

Release directories contain `SHA256SUMS` and `manifest.json` (version, channel,
rollback policy, artifact hashes). Set `MARTA_RELEASE_CHANNEL` (`stable`,
`beta`, `nightly`) and `MARTA_GPG_KEY` when building a release to produce
detached `.asc` signatures; offline updates are verified with
`marta-verify-release` and applied through `marta upgrade <iso>`.

## Firmware and CPU errata

- `fwupd` with `fwupd.service` and `fwupd-refresh.timer` enabled when present;
  use `fwupdmgr get-devices` / `fwupdmgr refresh` on supported hardware.
- `intel-microcode` / `amd64-microcode` are installed conditionally from
  `non-free-firmware` when the package exists in the build mirror; they are
  loaded by initramfs on matching CPUs.

## Polish, accessibility, and offline help

- `locales` is installed and build-floor generates `pl_PL.UTF-8` and
  `en_US.UTF-8`. Plasma 6 packages ship their Polish translations; select
  **System Settings → Regional Settings → Language → Polski** (the separate
  `kde-l10n-pl` package is not present in Debian trixie).
- `orca` screen reader is installed conditionally; Plasma's built-in
  accessibility KCM remains available (`plasma-accessibility` is not a
  separate Debian package).
- **Marta Help** offline hub: `/usr/share/marta/help/index.html` (launcher
  **Marta Help** → `marta-help`), with local docs copied to
  `/usr/share/marta/docs/` and persona at `/usr/share/marta/PERSONA.md`. It
  includes the dedication, Odra line, quick commands, and links to voice,
  network, apps, architecture, and this guide.

## Verification status

Source wiring is complete in `build-floor.sh`, `marta firewall status`,
`scripts/marta-backup`, `scripts/marta-help`, and docs. The signed Secure Boot
(SecureBoot) final build passes **66/66** checks in the prompt-driven
`check-os.sh` (BIOS + UEFI), including services, networking, firewall action,
new helpers/extensions (`marta-sb`, `marta-gpu`, KDE Connect, SANE, WireGuard,
power-profiles, AppArmor, USBGuard), GRUB theme, MIME defaults, language
actions, doctor, and watchdog rollback. The signed floor and installer ISO were
also booted under OVMF Secure Boot with `Secure Boot is enabled`/kernel lockdown
confirmed. Physical/interactive validation (audio/mic, Bluetooth, printing,
suspend, app sign-in/playback, Polish UI, MOK/db enrollment) remains tracked as
**A5/L5/C1/C2/SEC4** in [todo.md](../todo.md).

## Power profiles and laptop helpers

`power-profiles-daemon` is installed and enabled when its unit exists;
PowerDevil exposes performance/balanced/power-saver profiles in Plasma. Use
`powerprofilesctl status` / `powerprofilesctl set balanced` to inspect or change
profiles. Suspend/resume, brightness keys, battery thresholds, and thermal
behavior must be validated on physical laptops (C1/1.1).

## KDE Connect, scanners, and privacy hardening

- **KDE Connect:** `kdeconnect` is installed. Default-deny firewall blocks LAN
  discovery; enable only on trusted networks with
  `sudo marta-firewall-kdeconnect on` (`status`/`off` available). Confirm
  pairing on both devices.
- **Scanners:** `sane-utils`, `simple-scan`, and `sane-airscan` are installed.
  Check devices with `scanimage -L`, scan with **Simple Scan**, and verify
  local/network scanners alongside CUPS printing on physical hardware (C1).
- **AppArmor:** `apparmor`, `apparmor-profiles`, and `apparmor.service` are
  installed/enabled when available; inspect `aa-status`.
- **USBGuard:** installed but **masked/not enabled by default** to avoid locking
  out keyboards/storage before a policy exists. Generate a policy for known
  devices (`usbguard generate-policy > /etc/usbguard/rules.conf`), test
  carefully, then `systemctl unmask usbguard.service && systemctl enable --now
  usbguard.service`.
- **Privacy helpers:** `marta-screenlock on|off|status` toggles optional Plasma
  screen lock (off for kiosk default); `marta-privacy dns-tls on|off|status`
  toggles opportunistic DNS-over-TLS; `marta-gpu status|nvidia-plan` provides
  GPU/NVIDIA guidance; `marta-voice-import` imports local voice models/binaries
  offline. See [network.md](network.md), [voice.md](voice.md),
  [encryption.md](encryption.md), and [release-signing.md](release-signing.md).

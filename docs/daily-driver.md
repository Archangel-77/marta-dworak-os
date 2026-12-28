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
```

The backup repository should be on a separate local disk or removable medium;
restic encrypts snapshots with the configured password.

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
`scripts/marta-backup`, `scripts/marta-help`, and docs. After rebuilding,
`check-os.sh` passes **48/48** checks including nftables/CUPS/UPower/fwupd
services, loaded `marta_filter` ruleset, `marta-backup`, offline help, GUI
process, and installed app binaries (Thunderbird, Chrome, Haruna, LibreOffice,
Dolphin, Konsole, Kate, Okular, Gwenview, Spectacle, Ark, KCalc, KeePassXC,
Orca). Physical/interactive validation (audio/mic, Bluetooth, printing,
suspend, app sign-in/playback, Polish UI) remains tracked as **A5/L5/C1/C2**
in [todo.md](../todo.md).

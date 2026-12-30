# Changelog

All notable changes to Marta Dworak OS are recorded here. Versions follow
semantic versioning: `vMAJOR.MINOR.PATCH`; pre-1.0 minor versions may change
CLI or image layout, and breaking changes are called out in release notes.

## [Unreleased]

### Verified

- **SEC1 encrypted root/home + W11 (2026-12-30):** QEMU/KVM + swtpm validation
  of encrypted install (detached-header LUKS2 on `/boot`, TPM2 PCR 7 + recovery
  key, initramfs unlock hooks), TPM auto-unlock, wrong-key refusal, recovery
  key and passphrase fallback; `marta-doctor` reports `root-luks` pass.
- **W6/W10/W8/W9/W13 (2026-12-30):** rebuilt images validated with
  `check-os.sh` **79 passed / 0 failed** (BIOS + UEFI), all installer scenarios,
  Plasma VM desktop apps/LibreOffice checks, and QEMU/KVM performance run
  (`baseline: OK`); hosted ARM64/RISC-V TCG CI workflow enabled. Remaining open
  items are physical-hardware only (1.1, 3.2, C1 hardware, SEC4, C2).
- **Automatic Secure Boot** (`MARTA_SB_MODE=auto`, new default): Debian
  Microsoft-signed shim + Debian-signed GRUB + Debian-signed kernel chain; no
  MOK/db enrollment required on PCs with factory Microsoft keys. Floor, ISO,
  and USB image all boot under OVMF Secure Boot using only default Microsoft
  keys (`Secure Boot is enabled`, kernel lockdown); prompt-driven `check-os.sh`
  passes **66/66** under BIOS + UEFI. Final artifacts: floor 8.0 GiB
  (compressed 2.8 GiB), ISO 3.1 GiB, USB 3.2 GiB.
- Custom-key signed Secure Boot (`MARTA_SB_MODE=both`) remains available:
  floor/ISO booted under OVMF with pre-enrolled MOK/db keys, `EFI stub: UEFI
  Secure Boot is enabled` and kernel lockdown confirmed.
- Rebuilt floor/ISO/USB with the full Plasma + apps + daily-driver stack;
  `check-os.sh` passes under BIOS and UEFI. Final floor uses
  5.3 GiB of 7.9 GiB (71%); graphical QEMU screenshot confirms the black/red
  Marta GTK shell with dedication, Odra line, Persona, Mic, and Send controls.
- Build fixes found during validation: always rebuild release binaries,
  bootstrap daemon-socket race in `marta-watchdog --health`, disable ANSI
  colors in network checks, normalize leading-slash/construct drift from the
  small resolver model, fix GTK button `background-image` styling, and move
  USB staging off `/tmp` tmpfs.

### Added
- **Encrypted root/home installation (SEC1):** the installer offers LUKS2 root
  encryption (interactive prompt or `marta.encrypt=1`) with a detached header
  on `/boot`, in-place `cryptsetup reencrypt`, TPM 2.0 PCR 7 auto-unlock via
  `systemd-cryptsetup` in the initramfs, a printed recovery key, passphrase
  fallback on the serial console, rebuilt BIOS GRUB prefix on the ESP, and
  `marta-doctor` `root-luks` reporting; validated in QEMU/KVM + `swtpm`
  (auto-unlock, wrong/missing TPM refusal, recovery path).
- Installer hardening: payload checksum verification now runs before any write
  to the target disk, and read-only target write failures leave the disk
  untouched.
- Expanded `check-os.sh` VM verification (W10): PipeWire dummy sink/source via
  `pactl`, exFAT/NTFS QEMU USB media, virtual IPP printer through CUPS, Polish
  locale/rendering assets, `marta-backup` init/run/restore inside the VM,
  `marta firewall status`, `marta update status`, and `marta-reset --help`.
- ARM64/RISC-V `arch-ci.yml` QEMU TCG build+boot validation on hosted
  `ubuntu-latest` (no self-hosted runner required; W12 evidence).
- Language-driven OS actions (`docs/actions.md`): deterministic whitelist for
  firewall/network/backup/health status, backup run, whitelisted app launch as
  `marta` on Wayland, and http/https URL playback in Haruna; model-offline
  handling and `/var/lib/marta/actions.log` provenance.
- Update/recovery UX: `marta update status`; `marta-backup.timer` + timer
  enable/disable helper; `marta-reset --state-only --yes` / `--recovery`;
  release `manifest.json` with channels and optional GPG signatures plus
  `marta-verify-release`.
- Next-batch desktop/installer: guided text installer with numbered disk
  selection and explicit `YES` confirmation (`marta.target`/`marta.yes=1`
  unattended paths retained); GRUB black/red Odra theme with console fallback;
  GTK Help button; persistent Mute mic/Voice off indicator; optional
  `marta-screenlock` toggle; default MIME associations for Chrome, Thunderbird,
  Haruna, Okular, Gwenview, and LibreOffice.
- Next-batch hardware/network: conditional VA-API drivers (`vainfo`), KDE
  Connect with optional `marta-firewall-kdeconnect`, SANE/simple-scan, WireGuard/
  OpenVPN/OpenConnect/VPNC NetworkManager plugins, `power-profiles-daemon`,
  `marta-gpu status|nvidia-plan`, AppArmor + opt-in USBGuard, and optional
  DNS-over-TLS via `marta-privacy`.
- Voice/release/CI: offline `marta-voice-import`, resident
  `marta-voice-resident` Unix-socket service with warm adapter protocol and
  `marta-voice` integration, consent workflow docs; `marta sb status|enroll-mok|
  enroll-db|verify-keys` Secure Boot helper + docs; release SBOM/
  third-party inventory, artifact/manifest/SBOM signing with `MARTA_GPG_KEY`,
  `marta-verify-release` signature enforcement, scheduled self-hosted QEMU and
  ARM64/RISC-V CI workflows, arch builder fixes, and expanded benchmark metrics.

### Fixed
- Personal/social utterances are no longer misread as OS actions or files:
  "do you love me marta?" (and greetings or questions addressed to Marta)
  now gets a short persona reply from the local model via plain-text chat,
  with no JSON proposal, transaction, variance, journal entry, or file (the
  reduced 0.5B model previously answered "resolved: variance.json" or
  created a file named `love`). Any utterance with OS action keywords keeps
  the structured resolver path. `resolve` now skips Marta state files and
  logs (`variance.json`, `*.journal.json`, `queue*.jsonl`, `wizard.conf`,
  `persist.json`, `actions.log`, `ollama.log`, `daemon.log`, `session.log`,
  sockets/slots/floor images). Chat prompts carry the configured name and
  replies that leak base-model identity (Alibaba/Qwen/Tongyi) are replaced
  with Marta's persona line; explicit phrases (`call me Panos from now on`,
  `my name is Panos`) persist `name=` in `wizard.conf` and
  `what is my name?`/`who am I?` answer deterministically.
- WSL2 GPU profile: `scripts/marta-wsl` starts the Windows-driver Ollama
  (CUDA via `/dev/dxg`), daemon and CLI against an isolated state root, and
  `marta-wsl gui` opens the GTK4 Marta shell through WSLg.
- Installer keyboard on bare metal: the BusyBox installer initrd now loads the
  USB HID stack (`usbhid`, `hid`, `hid_generic`) and xHCI/EHCI/OHCI/UHCI host
  controllers plus AHCI/NVMe/USB-storage modules before showing the disk list.
  Verified in QEMU with Secure Boot and a QEMU xHCI USB keyboard: typing `1`
  selects the disk and `n` aborts without writing. Optional `marta.debug=1`
  prints loaded modules/input devices to ttyS0. The disk list and selected
  target now also print the drive serial (`/sys/block/*/device/serial`), making
  identical NVMe models distinguishable before erasing anything.

### Changed
- Dedicated the OS with the message "Thank you for showing me how to walk
  again, on the path to the mountain..." in README, PERSONA, login issue/MOTD,
  installer banner, and marta startup/help/wizard.

### Added
- Transaction-layer hardening: safe relative paths, pre/post images, JSONL
  crash-safe journal, torn-tail recovery, revert and reconciliation.
- BIOS/UEFI GPT floor image, hybrid ISO and raw USB installer with GRUB.
- Bundled `ollama` runtime, reduced `qwen2.5:0.5b` model, optional full 7B
  pull/import, CPU fallback and `marta-doctor`.
- Optional Vulkan/firmware GPU layer (Intel/AMD/NVIDIA) and optional CUDA
  runner build switch.
- Safer installer target selection (multi-disk prompt, explicit
  `marta.target=`, 8 GiB minimum, source-disk exclusion) and partial-write
  recovery shell.
- Interactive tty1 session (`marta-console.service`) that falls back to
  passwordless login; serial console recovery unchanged.
- `marta status`, `marta model status|import`, `marta bind`,
  `marta assert`, `marta history|explain|verify|export|import|prune`,
  `marta why-model`.
- CI (fmt, clippy, tests, harness, shell checks), release assembly script and
  checksums, Secure Boot diagnostics, documentation and templates.
- Local Unix-socket IPC between `marta` and `marta-daemon` with per-utterance
  results, queue cancellation, offline fallback, and durable `queue.jsonl`.
- Transaction operations: append, copy, rename/move, chmod (mode preserved in
  pre/post images), multi-path atomic planning, plus `marta preview` dry-run.
- Session transcript (`marta transcript show|export|clear`, optional
  `MARTA_REDACT=1`), boot health declaration service + failure-injection QEMU
  check, `MARTA_FULL_MODEL=1` bundling switch, benchmark/telemetry script, and
  optional front-end/encryption boundary docs.
- Recursive directory delete with full tree snapshot for atomic revert and
  explicit cost declaration; owner-only (0600) journal/config/transcript files
  and non-root login-name mapping for per-person journals; systemd hardening
  for ollama/daemon; cargo-audit CI job; deterministic path-normalization
  property smoke test; optional local push-to-talk voice script and docs.
- Full per-user isolation for bind/assert state, queues, transcripts, and
  daemon IPC sessions; A/B versioned floor-image stash with pending health
  confirmation, overdue automatic rollback, manual rollback and QEMU
  failed-slot injection; benchmark baseline save/check with CI regression gate;
  expanded encryption key-handling and recovery documentation.
- Secure Boot signing: custom-key signed UKI, shim+MOK path with MOK-signed
  UKI second stage, `both` media layout, `scripts/sb-keys.sh`,
  `scripts/sb-lib.sh`; verified installer and floor boot under OVMF Secure
  Boot (q35 + SMM).
- TPM 2.0-bound LUKS2 encrypted `/var/lib/marta` state: `marta tpm
  status|encrypt|unlock`, crypttab/fstab boot unlock with recovery keyslot,
  doctor checks, TPM kernel/initramfs modules; verified with QEMU swtpm
  encryption + reboot auto-unlock persistence.
- Default graphical interface: standard KDE Plasma 6 Wayland (KWin, HDR) with
  SDDM autologin for a dedicated `marta` user, black/red Plasma color scheme
  and wallpaper, a branded SDDM theme, and a full-screen GTK4 chat shell
  (`gui/marta-gui.c`) autostarted on top. The shell talks to `marta-daemon`
  over the group-protected Unix socket with a user-local queue fallback;
  Plasma/System Settings remain underneath for customization, ttyS0 remains
  the passwordless recovery path, and `MARTA_GUI=off` builds the text-only
  console.
- Persona access: `marta persona` prints the embedded covenant persona, the
  GTK4 shell has a **Persona** reader dialog, and `build-floor.sh` installs
  `PERSONA.md` at `/usr/share/marta/PERSONA.md` for offline reference.
- Daily-driver extras: PipeWire/WirePlumber/plasma-pa audio, PowerDevil/UPower/
  thermald/lm-sensors, BlueZ/Bluedevil Bluetooth, CUPS printing, Noto emoji
  fonts, Dolphin/Konsole/Kate/Okular/Gwenview/Spectacle/Ark/KCalc, KDE portals
  and KIO extras, udisks2/exFAT/NTFS/GParted/PartitionManager, Discover +
  PackageKit, KeePassXC, nftables default-deny firewall + `marta firewall
  status`, unattended security upgrades, restic `marta-backup`, fwupd/microcode,
  Polish locale generation, Orca accessibility, offline Marta Help hub, and
  `MARTA_EXTRAS=off` build switch.
- Full LibreOffice office suite in graphical builds: Writer, Calc, Impress,
  Draw, Base, Math, KDE/Plasma integration (`libreoffice-kf6`,
  `libreoffice-style-breeze`), Polish localization/dictionaries/hyphenation,
  and document fonts.
- Desktop apps in graphical builds: Thunderbird email client with hunspell
  dictionaries, official Google Chrome stable downloaded from Google (or
  supplied offline via `MARTA_CHROME_DEB` with optional SHA-256 verification),
  and KDE-native Haruna + yt-dlp + ffmpeg + mpv for YouTube/Twitch/local video;
  `MARTA_APPS=off` opt-out and `docs/apps.md` guide.
- Basic networking: NetworkManager, Plasma NetworkManager applet, wired DHCP,
  Wi-Fi (`wpasupplicant`, `iw`, `rfkill`, conditional non-free-firmware
  packages), systemd-resolved DNS, CLI tools (`ip`, `ping`, `curl`, `nmcli`),
  `netdev` group for the `marta` user, non-blocking offline boot, no inbound
  services, `MARTA_NETWORK=off` build switch, and QEMU e1000 DHCP/route checks.
- Polish-accented English TTS path: optional OmniVoice cross-lingual cloning
  using Wilga 0.3.0's synthetic Polish `marta` reference clip, helper support
  and fallback ordering, `scripts/fetch-omni-reference.sh`, and opt-in
  `MARTA_OMNIVOICE_*` build/config variables; local and CC BY-NC attributed.
- Local microphone in the GTK4 shell: push-to-talk **Mic** button wired to
  `scripts/marta-voice` (private temp WAV → local whisper.cpp → normal daemon
  path → optional local Piper/espeak-ng reply), opt-in image packaging via
  `MARTA_VOICE=1` with local STT/TTS binary/model paths, `/etc/marta/voice.conf`,
  no cloud/network audio; docs updated.
- Wrocław/Odra tribute inspired by the Osoba Odra river-personhood movement:
  a flowing river ribbon in the black/red wallpaper, the original line `For
  the Odra — because a river is a person too.` in SDDM, the GTK4 shell, and
  `/etc/issue`/`/etc/motd`, with a muted river-blue accent; see
  `docs/odra.md`.

## [0.1.0] - 2026-12-28

### Added
- Initial proof-of-concept: Debian trixie floor, Rust transaction layer and
  `marta` CLI/daemon/watchdog, SPEC, PERSONA, build scripts, MIT license.

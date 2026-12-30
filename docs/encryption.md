# Encryption options

Three opt-in paths are supported: installer-created LUKS2 root encryption
(with TPM2 PCR 7 auto-unlock and a recovery key), TPM-bound encrypted state,
and manual whole-disk LUKS (advanced).

## TPM-bound encrypted journal/state (implemented)

On a machine with TPM 2.0 (QEMU: swtpm + tpm-tis), run as root:

```bash
marta tpm status
marta tpm encrypt --recovery-key-file /root/recovery.key   # or interactive prompt
```

This creates `/var/lib/marta.luks` (LUKS2, argon2id, default 512 MiB; override
`MARTA_STATE_MB`), formats ext4, migrates `/var/lib/marta`, mounts it, and
enrolls TPM2 PCR 7 (`MARTA_TPM_PCRS` to override) with the recovery passphrase
retained in a LUKS keyslot. It adds:

- `/etc/crypttab`: `marta-state /var/lib/marta.luks none luks,tpm2-device=auto`
- `/etc/fstab`: `/dev/mapper/marta-state /var/lib/marta ext4 defaults 0 2`

On reboot systemd-cryptsetup unlocks via TPM2 automatically; if TPM fails,
the recovery passphrase can unlock the volume. `marta tpm unlock` attaches and
mounts manually; `marta-doctor` reports TPM/LUKS status. Verified in QEMU with
swtpm: encryption, reboot auto-unlock, persisted file read-back, and 21/21
doctor pass. Full-disk root encryption remains a future enhancement.

## Whole-disk LUKS (manual, advanced)

1. Install the floor to an internal disk, then boot a Debian live environment.
2. Re-partition/encrypt the root partition with `cryptsetup luksFormat` and
   `cryptsetup open`, copy/migrate the floor, and configure `/etc/crypttab`
   plus initramfs (`cryptsetup-initramfs`).
3. Keep an unencrypted `/boot`/ESP for GRUB and validate recovery keys before
   relying on the disk.
4. Record the procedure and test boot/recovery on physical hardware.

## Encrypted journal / model data

`/var/lib/marta` (journal, bindings, assertions, queue, transcript) is plain
JSON/JSONL today. Options under evaluation:

- store `/var/lib/marta` on a separate LUKS volume unlocked at boot,
- add application-level encryption with a passphrase-derived key, keeping
  digests and sequence numbers verifiable,
- ensure no plaintext secrets are ever placed in the image; wipe temporary
  import files.

Roadmap acceptance requires a tested key-handling and recovery path before this
moves out of documentation.

## Key handling and recovery path (manual LUKS procedure)

- Generate a strong passphrase plus a second LUKS key slot for a recovery
  passphrase; store the recovery passphrase offline (not on the machine or in
  the image).
- Run `cryptsetup luksDump` and record only non-secret header metadata; never
  copy the master key or passphrase into `/var/lib/marta`, logs, or transcripts.
- Test recovery before trusting the disk: boot from live media, unlock with the
  recovery key slot, verify the floor mounts read-only, then reboot normally.
- Keep regular journal/config exports (`marta export`, `marta transcript
  export`) on encrypted removable media; remember journals may contain file
  paths and intent text.
- If a key is lost, the data is unrecoverable; the supported recovery is
  reinstall from signed/checksummed media and restore exports.

## Image hygiene

Builders do not embed passphrases, tokens, API keys, or host SSH keys; the
bundled model is local and the ollama endpoint binds to loopback. Verify a
release with `sha256sum -c SHA256SUMS` (and optional GPG signature) before
flashing. This document is the accepted opt-in path until automated LUKS
integration is implemented (tracked under roadmap 5.4).

## Root/home full-disk encryption (SEC1 — implemented, opt-in)

The guided installer can encrypt the root filesystem (including `/home/marta`)
with LUKS2 while keeping the ESP/boot partition unencrypted for GRUB, the
kernel, and the initrd:

- **Trigger:** answer `y` to `Encrypt the root filesystem with LUKS2?` in the
  interactive installer, or boot with `marta.encrypt=1` (unattended installs
  with `marta.yes=1` default to plain unless `marta.encrypt=1` is set). The
  installer prompts twice for a passphrase of at least 8 characters and never
  stores it in the image or on disk.
- **On-disk layout:** the floor partition stays GPT (`p1` BIOS boot, `p2` ESP,
  `p3` root). The installer writes the plain floor image, then encrypts `p3` in
  place with `cryptsetup reencrypt --encrypt --type luks2` using a detached
  LUKS2 header stored on the ESP at `/boot/marta-root.luks` (mounted at `/boot`
  after install). The encrypted ext2 root preserves the floor filesystem and
  UUID inside `/dev/mapper/marta-root`;   `/boot` holds `vmlinuz`, `initrd`,
  `grub.cfg`, and the EFI files on the ESP. BIOS GRUB is reinstalled with its
  prefix on the ESP; Secure Boot `auto` keeps the Debian Microsoft-signed
  shim/GRUB and rewrites `/EFI/debian/grub.cfg`.
- **Unlock:** `/etc/crypttab` maps `marta-root` with
  `header=/boot/marta-root.luks`. The generated initrd contains a copy of the
  detached header (`/cryptroot/marta-root.luks`) and a custom
  `local-top/marta-tpm-root` script that tries
  `systemd-cryptsetup attach marta-root ... tpm2-device=auto` (TPM2 PCR 7)
  first; if no TPM, wrong PCR/state, or a failed unseal, Debian `cryptroot`
  falls back to the passphrase/recovery prompt over the serial console. The
  GRUB command line carries
  `cryptopts=target=marta-root,source=PARTUUID=...,key=none,header=/cryptroot/marta-root.luks,luks`
  and `root=/dev/mapper/marta-root`. The boot consoles are
  `console=tty0 console=ttyS0,115200n8` so the initramfs recovery prompt is
  active on the serial console (swap the order to prefer the local monitor for
  interactive recovery without a serial cable).
- **Recovery:** during install `systemd-cryptenroll --recovery-key` enrolls a
  high-entropy recovery key and prints it once to the console; record it
  offline. With a TPM present, `systemd-cryptenroll --tpm2-device=auto
  --tpm2-pcrs=7` enrolls the TPM2 keyslot. A different/missing TPM or changed
  PCR 7 makes TPM unseal fail; the passphrase or recovery key still unlocks
  the volume. Keep the recovery key offline, not on the machine.
- **Installer prerequisites:** the build host needs `cryptsetup-bin`,
  `dmsetup`, and `blkid`; the floor includes `systemd-cryptsetup`,
  `grub-pc-bin`/`grub-efi-amd64-bin` so the installer can regenerate the
  initrd and GRUB inside the target chroot.
- **Validation:** verified in QEMU/KVM + `swtpm`: install with encryption,
  reboot with TPM2 PCR 7 auto-unlock, wrong-TPM/missing-TPM refusal followed by
  recovery-key unlock, wrong passphrase refusal, and serial shell fallback.
  `marta-reset` and `marta-backup` work normally after unlock. Encrypted
  installs default to plain unless explicitly requested; physical TPM/firmware
  enrollment remains SEC4.

### Manual whole-disk LUKS alternative

If the installer path is not used, the manual procedure above still applies:
keep `/boot`/ESP unencrypted, create LUKS2 on root, configure `crypttab` and
`initramfs-tools` `cryptsetup-initramfs`, and test recovery keys before
relying on the disk.

# Encryption options

Two opt-in paths are documented: TPM-bound encrypted state (implemented) and
manual full-disk LUKS (advanced). Root filesystem encryption is not yet
automated in the installer; `/var/lib/marta` state protection is the supported
implemented path.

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

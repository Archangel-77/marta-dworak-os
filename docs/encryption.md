# Encryption options (roadmap)

Encryption is **not yet automated** in the installer or journal layer. Until
LUKS support is integrated (todo 5.4), treat the floor as unprotected at rest.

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

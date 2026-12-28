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

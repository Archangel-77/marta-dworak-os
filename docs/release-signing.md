# Release signing, channels, and verification

`release.sh` assembles a release directory with tamper-evident metadata and
optional GPG signatures. Default images remain **unsigned** unless a signing
key is configured; Secure Boot image signing is a separate physical-enrollment
gate (SEC4/`docs/SECURE_BOOT.md`).

## Release contents

- `marta.iso` and `marta-usb.img` — installers
- `SHA256SUMS` — SHA-256 hashes of both images
- `manifest.json` — product, version, channel, build time, A/B rollback policy,
  and per-artifact SHA-256 values
- `SBOM.json` and `THIRD_PARTY.md` — component/license inventory
- optional `*.asc` — detached GPG signatures for `SHA256SUMS`, `manifest.json`,
  `SBOM.json`, `marta.iso`, and `marta-usb.img`

## Channels and rollback policy

Set `MARTA_RELEASE_CHANNEL=stable|beta|nightly` when building. Every channel
uses the same A/B floor-slot upgrade mechanism with watchdog health
confirmation and automatic rollback (`marta upgrade <iso>`,
`marta upgrade --status|--confirm|--rollback`). Channels are labels in
`manifest.json`; there is no remote auto-updater — imports are explicit and
offline-friendly.

Offline update workflow:

1. Verify the release directory (below).
2. Copy `marta.iso` to the target machine.
3. Run `marta upgrade /path/to/marta.iso` and confirm after reboot; the
   watchdog rolls back failed slots.

## Signing and key custody

```bash
MARTA_GPG_KEY=release@example.invalid MARTA_RELEASE_CHANNEL=stable \
  ./release.sh v0.2.0 --build
```

- Use a dedicated release signing key, preferably offline or in a hardware
  token; never commit private keys, passphrases, or revocation material.
- Inject the key only on the trusted signed-release runner/self-hosted builder
  (for example via `GNUPGHOME`/secret store); CI release jobs are the only
  place `MARTA_GPG_KEY` should be set.
- Publish the public key and its fingerprint through a separate trusted channel
  (website/README/release announcement). Document key rotation and revocation
  before using signatures for trust decisions.
- Signing does not replace Secure Boot firmware trust; that needs the separate
  SB/MOK enrollment flow in `docs/SECURE_BOOT.md`.

## Verifying a release

```bash
marta-verify-release dist/v0.2.0
MARTA_REQUIRE_SIGNATURE=1 marta-verify-release dist/v0.2.0   # fail if unsigned
sha256sum -c dist/v0.2.0/SHA256SUMS
gpg --verify dist/v0.2.0/marta.iso.asc dist/v0.2.0/marta.iso  # when signed
```

`marta-verify-release` verifies any present `.asc` signatures (requiring them
when `MARTA_REQUIRE_SIGNATURE=1`), checks `SHA256SUMS`, and cross-checks
`manifest.json` artifact hashes. Without `MARTA_GPG_KEY`, `release.sh` warns
that artifacts are checksummed but unsigned.

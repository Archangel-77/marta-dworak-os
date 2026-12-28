# Security policy

## Reporting a vulnerability

Do not open a public issue for exploitable problems. Use GitHub private
vulnerability reporting on `Archangel-77/marta-dworak-os` (Security →
Report a vulnerability), or contact the maintainer privately. Include:

- affected commit/version and image type (floor/ISO/USB),
- reproduction steps or proof of concept,
- impact (path escape, journal tampering, privilege boundary, model command
  execution, installer target corruption, etc.),
- any suggested fix.

Expect acknowledgement within 7 days and a coordinated disclosure window.

## Scope notes

- The model is untrusted input: it must never produce effects directly; only
  validated `Transaction` operations may touch the machine.
- Physical access is powerful: root login is passwordless by design for
  recovery (I2). Use full-disk encryption (roadmap 5.4) where physical
  attackers are in scope.
- Secure Boot is not supported out of the box (unsigned GRUB); see
  [docs/SECURE_BOOT.md](docs/SECURE_BOOT.md) before enabling it.
- The ollama endpoint binds to loopback (`127.0.0.1:11434`). Do not expose it
  to untrusted networks.
- Supported releases receive fixes on a best-effort basis; always verify
  release `SHA256SUMS` (and optional GPG signature) before flashing.

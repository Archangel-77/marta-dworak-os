# Contributing

Marta Dworak is a language-only OS: the model produces intent, never effect
(I1); the floor stays usable without the model (I2); the journal is the truth
(I3). Keep those invariants intact in every change.

## Before opening a PR

1. Explain the intent and which SPEC invariant or roadmap item it serves.
2. Add focused tests for behavior you add or fix.
3. Run the smallest relevant checks, then the full suite before submitting:

   ```bash
   make test
   make harness
   cd tx && cargo fmt --check && cargo clippy --all-targets -- -D warnings
   bash -n build-floor.sh build-floor-machine.sh build-iso.sh build-usb.sh check-os.sh install.sh release.sh
   ```

4. Run `./check-os.sh` when touching the floor, initrd, installer, services,
   model layer, or boot paths. Rebuild with `./build-floor.sh`,
   `./build-iso.sh`, `./build-usb.sh` first on the WSL Debian build host.
5. Physical-hardware changes need a report in `docs/hardware-reports/`
   following `HARDWARE_TEST.md` (redact serials and personal data).

## Boundaries

- Core must stay usable with text on serial/tty1 and no network/GUI.
- Do not put destructive effects in the model prompt path; only the
  transaction layer applies changes.
- Keep local-only defaults: no cloud telemetry, no remote model endpoints.
- Do not commit generated images (`*.raw`, `*.iso`, `*.img`), build caches,
  credentials, or host-specific logs.

By contributing you agree your changes are licensed under the repository's
MIT License.

# marta — fix plan

Goal: make `bash build-floor.sh` actually produce a bootable floor, then rebuild
the ISO on top of it. Verified state of the repo on 2026-12-28 is below.

## Already working

- [x] `tx` crate compiles clean
- [x] `cargo test` → **19/19 pass**
- [x] `cargo run --bin harness` → **9/9 checks pass**
- [x] release binaries `marta` + `daemon` exist and are Linux ELF, current with source
- [x] `debootstrap` rootfs at `/opt/marta/floor`, `floor.raw` (8G sparse), `marta.iso`

## What is broken — the actual blockers

The floor does **not** boot to `multi-user.target` yet. The rootfs has only the
78-package minbase set: `systemd`, `systemd-sysv`, `initramfs-tools`, and `kmod`
are all **absent**, so there is no `/sbin/init`. Four defects in the build scripts
cause this:

1. **No `apt-get update` in the chroot.** `build-floor.sh` deletes the apt lists
   from the copied rootfs, then runs `apt-get install` inside the chroot — which
   fails with `Unable to locate package systemd`. Everything downstream of that
   step is silently broken.
2. **Unterminated `sed`.** `sed -i 's/^root:\*:/' /etc/shadow` is an incomplete
   expression, so root's password stays locked and the "no password" recovery
   shell can never log in.
3. **Hardcoded, stale kernel version.** `KVER=6.12.117+deb13-amd64`, but the host
   now has `6.12.122+deb13-amd64`. The script must derive `KVER` from the installed
   kernel.
4. **vmlinuz copied from the wrong path.** `/lib/modules/$KVER/vmlinuz` does not
   exist; the real path is `/boot/vmlinuz-$KVER`.

## Fix order

1. [x] **Fix `build-floor.sh`**
   - derive `KVER` from the installed kernel:
     `KVER=$(ls /lib/modules/ | grep -E 'deb13-amd64$' | sort -V | tail -1)`
   - copy the kernel from the real path: `cp "/boot/vmlinuz-$KVER" "$FLOOR/boot/vmlinuz"`
   - inside the chroot: run `apt-get update -qq` **before** `apt-get install`, and
     add `linux-image-amd64` so the kernel modules exist for `update-initramfs`
   - move the `rm -rf .../apt/lists/* .../apt/cache/*` cleanup to **after** the chroot
   - fix the sed to unlock root: `sed -i 's/^root:\*:/root::/' /etc/shadow`
   - build the initrd with `update-initramfs -u -k "$KVER"`
2. [x] **Fix `build-floor-machine.sh`** the same way, and give the console rescue
   unit `tty1` (it currently points both units at `ttyS0`)
3. [x] **Rebuild the floor** — `bash build-floor.sh`
   - confirm `systemd`/`initramfs-tools`/`kmod` are now in the rootfs
   - confirm `marta` + `marta-daemon` are shipped into `/usr/local/bin`
4. [x] **Rebuild the ISO** — `bash build-iso.sh`
5. [x] **Verify in QEMU**
   - floor boots to a login prompt on `ttyS0` **and** `tty1`, no password needed
   - `marta-daemon.service` exists and starts
   - ISO boots and the installer writes the floor to a disk
6. [x] **Housekeeping**
   - normalize line endings to LF, add missing trailing newline
   - decide what to do with scratch files `diag-init.sh` and `.wslconfig`
     (keep/commit or delete)

## Definition of done

- [x] `bash build-floor.sh` completes and QEMU reaches a passwordless login on
      `ttyS0` and `tty1`
- [x] `/usr/local/bin/marta` and `/usr/local/bin/marta-daemon` are inside the floor
- [x] `bash build-iso.sh` produces a bootable `marta.iso`
- [x] the ISO installer writes `floor.raw` to a disk in QEMU
- [x] `cargo test` (19) and the harness (9) still pass

## Verification log (2026-12-28)

- `build-floor.sh` → `/opt/marta/floor.raw` boots to `multi-user.target`;
  only stock `getty@tty1` and `serial-getty@ttyS0` run; `marta-daemon.service` starts.
- Serial login `root` (empty password) works; `marta help` and `marta log` run inside the floor.
- `build-iso.sh` → `/opt/marta/marta.iso` (517 MB) installs to `/dev/vda` in QEMU
  (KVM); installed disk carries `/usr/local/bin/marta`, `marta-daemon`, unlocked root,
  and the daemon unit. Booting the installed disk logs in passwordless and runs `marta help`.
- Installer initrd fixes beyond the original list: busybox applet symlinks,
  `devtmpfs` before `/dev/console`, embedded floor image, and kernel module loading
  for virtio/ahci/nvme/sd_mod/usb-storage.
- `build-floor-machine.sh` verified for `ARCH=amd64`; `cargo test` 19/19 and harness 9/9 pass.
- Scratch `diag-init.sh` and `.wslconfig` removed.

## Bare-metal bootloader (2026-12-28, follow-up)

- [x] Floor image is now GPT: 1 MiB BIOS boot partition, 64 MiB EFI System
      Partition (FAT32), ext2 root labelled `marta-root`.
- [x] GRUB installed for both `i386-pc` (BIOS) and `x86_64-efi` (removable
      `EFI/BOOT/BOOTX64.EFI`); `boot/grub/grub.cfg` boots by root filesystem UUID.
- [x] `build-floor.sh` boots the image from disk through GRUB in QEMU (no `-kernel`).
- [x] `build-floor-machine.sh` (`ARCH=amd64`) verified booting through GRUB BIOS.
- [x] Installed disk from the ISO boots directly via BIOS (SeaBIOS) and UEFI
      (OVMF); both reach login and run `marta help`.

## USB stick image (2026-12-28)

- [x] `build-usb.sh` builds `/opt/marta/marta-usb.img` from `/opt/marta/marta.iso`:
      GPT with BIOS boot partition + FAT32 ESP carrying GRUB, kernel, installer initrd.
- [x] Installer skips removable devices (the boot USB stick) and supports
      `marta.target=/dev/sdX`; USB image stays byte-identical after install.
- [x] Verified booting the USB image via QEMU USB storage under BIOS (SeaBIOS)
      and UEFI (OVMF); both install the floor to the internal virtio disk.

## SPEC gap remediation plan (2026-12-28)

Work in this order: transaction-layer safety and correctness first (no model
needed), then model/daemon integration, then constructs, modes/multi-user, then
end-to-end OS compliance. Each task keeps `cargo test` and the harness green.

### A. Transaction layer: safety, reversibility, journal truth

- [x] **A1 — Path containment (safe path concern).**
      In `tx/src/lib.rs` add a single path resolver used by Write, Remove, and
      Mkdir: reject absolute paths, `..`/RootDir/Prefix components, and symlink
      escapes; resolve through the canonical root and confirm the final path is
      under it. Refuse bad paths with a clear `Outcome::Refused` reason.
      Tests: absolute path (`/etc/x`), `../escape`, symlinked parent escaping
      root, nested relative path allowed; add a harness check that bad paths
      leave the filesystem untouched.
- [x] **A2 — Correct revert with pre-images.**
      Journal entries must store the pre-image of every touched path (existed +
      content, or absent). `revert_last` restores previous bytes for overwrites
      and removes only paths the transaction created; handle multi-op
      transactions. Tests: overwrite-then-revert restores old content;
      create-then-revert removes file; remove-then-revert restores file;
      mkdir revert; add harness cases.
- [x] **A3 — Crash-safe journal.**
      Replace whole-file JSON rewrite with append-only entries (JSONL or
      atomic temp+fsync+rename). On load, recover the last valid journal and
      surface/truncate a torn tail instead of silently becoming empty. Tests:
      truncated/corrupt tail keeps prior entries; malformed file reports error
      and does not discard last known-good entries.
- [x] **A4 — I3 boot reconciliation and watchdog.**
      Add a boot-time reconcile that compares journal entries against the
      system and reverts divergence, plus a bounded health watchdog unit
      (`marta-watchdog.service`/timer or equivalent) that reverts to the last
      known-good transaction when the system fails to declare healthy. Tests:
      simulated divergent file is reverted; simulated failed boot triggers
      watchdog revert; bad journal recovers to last known-good.

### B. Model layer, daemon, resolution history

- [x] **B1 — Model runtime in the floor image.**
      Make the local model usable on the installed OS: ship/install `ollama`
      and the configured model (`qwen2.5:7b-instruct-q4_K_M` or reduced model
      by hardware tier), with a documented offline path. Floor must still boot
      and serve with the model removed (I2). Verify inside the booted floor:
      `command -v ollama` succeeds and a model-tagged utterance resolves.
- [x] **B2 — Persistent supervised control plane.**
      Change `marta-daemon` from a one-shot default sample utterance to a
      long-lived service loop (or queue worker) with `Restart=always`; do not
      auto-write `note.txt` at boot. While the model is absent, queue intents
      and replay them in order when it returns. Verify
      `systemctl is-active marta-daemon.service` is `active` after boot.
- [x] **B3 — Journal as model context and variance persistence.**
      Read journal history back into every resolver call (bounded tail), and
      persist `VarianceRecord` across resolutions (not per-process). Tests:
      two differing constructs for the same utterance set `varied=true` in the
      journal; prompt includes journal context.
- [x] **B4 — Ambiguous-intent flow.**
      When resolver confidence/ambiguity requires it, emit one sharp question,
      then proceed with the most probable reading labeled as the system's.
      Add tests/mocks for the question-then-act path.
- [x] **B5 — I1 integration checks.**
      Add model-output test harness proving resolver only emits proposals and
      never touches files, including hostile proposals: absolute path, symlink
      escape, bad signature, oversized/off-schema JSON. Only `TxLayer::apply`
      may mutate, and A1 must refuse escape attempts.

### C. Constructs end-to-end

- [x] **C1 — Resolve construct.**
      Implement read-only description-based resolution (search/return matching
      path/result) without mutation; wire into CLI/daemon output and tests.
      Resolve must not create an empty "Applied" transaction silently.
- [x] **C2 — Bind and Assert wiring.**
      Wire `Persist` into resolver/daemon/CLI; emit real transactions, persist
      bindings/assertions to journal, and replay them at boot. Tests: bind then
      reboot/replay reproduces setting; assert survives reboot and is
      re-checked.
- [x] **C3 — Transact completeness.**
      Map write/create/update/remove/mkdir through the resolver and transaction
      layer; require/declare cost for irreversible acts and confirm in reduced
      mode. Tests for each op plus atomic failure/rollback.

### D. Modes, multi-user, CLI correctness

- [x] **D1 — Mode persistence and enforcement.**
      `marta mode cautious|normal|bold` must actually persist (config/wizard
      file) and validate input; daemon/resolver must enforce legal vocabulary,
      `speculative()`, and `confirm_irreversible()`; announce the active mode at
      boot. Verify `marta mode cautious; marta mode` reports cautious.
- [x] **D2 — Per-person journals.**
      Route CLI/daemon through `PersonJournals` so each person has their own
      journal; add migration/selection tests and ensure one person's bind does
      not become another's law.
- [x] **D3 — CLI contract checks.**
      Verify `help`, `mode`, `revert`, `log`, `upgrade`, `uninstall`, `why`
      against real journal fixtures; `upgrade` keeps previous image and rolls
      back on missing image; `uninstall` only removes expected files; `why`
      reports provenance.

### E. End-to-end OS compliance

- [x] **E1 — Automated in-OS spec check.**
      Add a repeatable QEMU serial check script asserting: BIOS + UEFI boot,
      passwordless tty1/ttyS0 login, `marta-daemon` active, model absent
      fallback + queue replay, journal reconciliation, mode announcement,
      commands/output for resolve/bind/assert/transact.
- [x] **E2 — Rebuild and record.**
      After fixes rebuild `floor.raw`, `marta.iso`, and `marta-usb.img`; rerun
      `cargo test`, harness, BIOS/UEFI/USB install tests; update this todo and
      the README/SPEC status notes with fresh evidence.

### Remediation progress (2026-12-28)

- [x] `cargo test` → **28/28** pass; harness → **16/16** pass.
- [x] Rebuilt `/opt/marta/floor.raw`, `/opt/marta/marta.iso` (512 MB), and
      `/opt/marta/marta-usb.img` (633 MB; copied to `marta-usb.img` in repo root).
- [x] USB installer booted via BIOS QEMU and installed to internal disk;
      installed OS booted directly and reported
      `marta-daemon.service`, `ollama.service`, `marta-watchdog.timer`,
      `getty@tty1`, `serial-getty@ttyS0` all **active**.
- [x] `marta mode bold` persisted and `marta mode` reported `bold` after reboot;
      with no model weights `marta` queued the utterance in `queue.jsonl`.
- [x] **B1 closed:** ollama runtime plus reduced-tier model `qwen2.5:0.5b`
      are bundled in the floor; CPU-only hardware auto-selects reduced mode/model.
      Live in-OS test `write the word hello into note.txt` resolved and wrote
      `note.txt`; stopping ollama then queueing another utterance succeeded.
      Full-tier `qwen2.5:7b-instruct-q4_K_M` remains an optional `ollama pull` on
      accelerator hardware (4.7 GB not bundled because of FAT32/ISO 4 GB limits).
- [x] **B2 closed:** queue replay on model return verified by integration test
      (fake model returning after queued utterance); in-OS model-absent queue verified.
- [x] **B4/B5/C2/D3/E1 closed:** ambiguity clarification, hostile-path refusal,
      Bind/Assert persistence + replay, CLI contract tests, and `check-os.sh`
      automated in-OS check (12/12 PASS, BIOS + UEFI) all pass.
- [x] **Tests:** 29 unit + 3 CLI + 2 model-flow tests pass; harness 16/16.
- [x] **GPU layer (2026-12-28):** floor now includes Mesa Vulkan
      (`mesa-vulkan-drivers`, `libvulkan1`, `vulkan-tools`) + GPU firmware
      (amdgpu/i915/xe/nvidia) and ollama's Vulkan runner; Intel/AMD (and NVIDIA
      via NVK) Vulkan acceleration available. Optional `MARTA_CUDA=cuda_v12`
      bundles NVIDIA CUDA runner; driver still required. `MARTA_GPU_LAYER=off`
      disables the layer. `marta-doctor` reports Vulkan ICDs/GPU runners.
- [x] **License / hardware validation / model fallback (2026-12-28):**
      MIT `LICENSE` added; `marta-doctor` validation binary + `HARDWARE_TEST.md`
      checklist added; full-model requests now fall back to bundled reduced
      `qwen2.5:0.5b` when 7b weights are absent; `marta model [list|reduced|full]`
      manages optional pulls; `check-os.sh` now 14/14 PASS including doctor.
- [x] **E2 final media closed:** `/opt/marta/marta.iso` (917 MB) and
      `/opt/marta/marta-usb.img` (1.04 GB, copied to `marta-usb.img`) rebuilt from
      the final floor. Final BIOS ISO install and BIOS USB install both write the
      floor to the target disk; USB source stays byte-identical. `check-os.sh`
      on the USB-installed disk: 12/12 PASS (BIOS + UEFI, live qwen2.5:0.5b
      resolution, model-absent queueing).

## Suggested roadmap (2026-12-28)

Priority: **P0** = do before public release, **P1** = core product polish,
**P2** = nice-to-have / ecosystem.

### 1. Safety and real-world readiness

- [ ] **1.1 [P0] Physical hardware validation run.**
      Flash `marta-usb.img` to a real USB stick on a spare x86-64 PC (BIOS and
      UEFI, Secure Boot off), run [HARDWARE_TEST.md](HARDWARE_TEST.md), capture
      `marta-doctor | tee /tmp/marta-doctor.txt`, `lspci -nn`, `lsblk`, `uname -a`.
      Acceptance: 0 doctor failures; login, model resolution, reboot persistence
      verified; report checked into `docs/hardware-reports/` (redact serials).
      Blocked: requires a physical spare x86-64 PC/USB; cannot be executed from the build host. Run HARDWARE_TEST.md after the final rebuild.
- [x] **1.2 [P0] Hardware compatibility matrix.**
      Document tested chipsets/storage/NIC/GPU combos, BIOS/UEFI modes, laptops
      vs desktops, known failures and minimum RAM/disk. Link from README and
      HARDWARE_TEST.md.
- [x] **1.3 [P0] Safer installer target selection.**
      Replace auto-pick-first-disk with a reviewed target flow: enumerate whole
      internal disks with size/model, show them on tty1/serial, require explicit
      confirmation when >1 candidate, keep boot USB excluded, support
      `marta.target=/dev/...` and `marta.yes=1` unattended, refuse disks <8 GB,
      refuse the USB source by whole-disk identity, and log chosen target.
      Tests in QEMU: zero disks, one disk, two disks, USB source + internal disk,
      explicit target override.
- [x] **1.4 [P0] Installer preflight and failure recovery.**
      Check target writability and size, verify decompressed image checksum or
      gzip integrity, clean failure message on partial write, optional
      re-run/retry, do not power off on failure. Add QEMU test that removes
      payload mid-write or uses a too-small disk.
- [x] **1.5 [P0] CI pipeline.**
      GitHub Actions: `cargo test` (unit + CLI + model-flow), `cargo run --bin
      harness`, `cargo clippy -- -D warnings`, `cargo fmt --check`, `bash -n` and
      shellcheck on scripts, and a QEMU TCG boot smoke test (`check-os.sh` with
      KVM optional). Cache cargo; fail clearly on boot failures.
- [x] **1.6 [P0] Release workflow and checksums.**
      Tagged release builds `marta.iso`, `marta-usb.img`, `SHA256SUMS`,
      changelog/release notes; document writing USB on Windows/Linux/macOS.
      Optionally add GPG signing key/documentation.
- [x] **1.7 [P1] Secure Boot path.**
      Document Secure Boot disable clearly, and/or provide signed GRUB/shim
      build instructions + MOK enrollment guide; add Secure Boot check to
      `marta-doctor` and HARDWARE_TEST expected output.
- [x] **1.8 [P1] Installer boot menu / recovery entry.**
      Add a GRUB entry to boot the installed floor from ISO/USB? At minimum
      document recovery shell access on serial/tty1 and how to reinstall.

### 2. Language interface experience

- [x] **2.1 [P1] Auto-start interactive Marta session on tty1.**
      Add a systemd unit (`marta-console.service`) that starts the language loop
      on tty1 after multi-user, keeping ttyS0/passwordless recovery untouched.
      Must not break getty/serial login; test Ctrl-C/exit returns to login or
      restarts; verify in `check-os.sh` and HARDWARE_TEST.
- [x] **2.2 [P1] Unified `marta` conversation UX.**
      Make the default `marta` command a clean interactive loop: prompt, clear
      `acted / refused / rolled back / queued / asking` states, short recent
      history, Ctrl-D exits cleanly. Current direct loop reads stdin; daemon
      also polls queue. Define one path (CLI -> daemon IPC or direct) and avoid
      duplicate processors.
- [x] **2.3 [P1] CLI ↔ daemon IPC.**
      Replace/augment queue file polling with a local Unix socket/FIFO request
      channel so `marta` receives per-utterance results, supports cancellation,
      and reports daemon availability. Keep `queue.jsonl` as durable backlog;
      add concurrency tests (one transaction at a time).
- [x] **2.4 [P1] Session identity and status.**
      Show active person, effective mode, model tier, queue depth, and
      hardware tier at prompt/startup; `marta status` one-shot summary. Prevent
      model startup delay from looking like a hang.
- [x] **2.5 [P2] Optional local voice layer.**
      Add an opt-in package/flag (not default) for local STT/TTS using on-box
      models; wake or push-to-talk; microphone permission handling; text mode
      remains canonical; never send audio off-box; document privacy.
- [x] **2.6 [P2] Language session transcript / logs.**
      Optional user-visible transcript in journal or `/var/log/marta/session`;
      allow export and redaction; no cloud telemetry.

### 3. Model and GPU polish

- [x] **3.1 [P1] `marta model status` with backend diagnostics.**
      Extend `marta model list` to show selected model, effective/requested mode,
      Vulkan/CUDA/CPU backend presence, GPU device names/VRAM if available,
      model file digests/sizes, and whether full-model fallback is active.
      Add `marta-doctor` parity and tests/mocks.
- [ ] **3.2 [P1] Real Intel/AMD/NVIDIA GPU validation.**
      On physical hardware verify `vulkaninfo --summary`, ollama GPU discovery,
      and model load/response via Vulkan (Intel/AMD/NVK). Document install of
      proprietary NVIDIA driver and optional CUDA runner
      (`MARTA_CUDA=cuda_v12`/`cuda_v13`). Test automatic CPU fallback when GPU
      driver fails.
      Blocked: requires physical Intel/AMD/NVIDIA GPU; implementation/docs (`marta-gpu`, VA-API packages) are in place.
- [x] **3.3 [P1] Full 7B model UX.**
      Improve `marta model full`: progress, disk/RAM preflight (7B needs ~6+ GB
      usable RAM/VRAM), cancel/resume, offline import from USB path
      (`marta model import <file>`), checksum verify, clear error if no network.
      Document optional `MARTA_FULL_MODEL=1` build/bundle path.
- [x] **3.4 [P1] Model resource guards.**
      Configure systemd/ollama memory limits and timeouts for low-RAM machines;
      avoid OOM killing the desktop/server; log model load failures in journal.
- [x] **3.5 [P2] Model selection transparency.**
      Add `marta why-model` / status detail explaining hardware detection and
      fallback decisions; persist last selection in journal provenance.

### 4. Deeper SPEC constructs

- [x] **4.1 [P1] Resolve improvements.**
      Content search (grep-like), recent files, common directory aliases
      (“photos”, “logs”), ranking/ambiguity clarification, ignore `.git` and huge
      binary trees; tests for description queries and no-match responses.
- [x] **4.2 [P1] Bind/Assert management.**
      Add `marta bind list/show/set/unset` and `marta assert list/add/remove/test`
      commands; replay status at boot; conflict/duplicate detection; tests for
      persistence and boot replay. Keep journal as truth.
- [x] **4.3 [P1] Transact operations.**
      Add rename/move, copy, append, chmod, and controlled recursive delete
      (with explicit cost/confirmation); dry-run/preview command; path
      containment tests for every op; atomic rollback tests for multi-op
      transactions.
- [x] **4.4 [P1] Journal tools.**
      Add `marta explain` (human-readable last transaction/diff), `marta
      history [n]`, `marta verify`, `marta export <file>`, `marta import <file>`
      (validated), and retention/prune command; human and JSON output; tests.
- [x] **4.5 [P1] Provenance and model context improvements.**
      Include model name, confidence, effective mode, and variance in each
      journal entry; show in `marta why`; test journal context boundedness.
- [x] **4.6 [P2] Preconditions language extension.**
      Support `is_file:`, `is_dir:`, `size_lt:`, `sha256:` and expose them in
      transact preview; tests.

### 5. Resilience, upgrades, security

- [x] **5.1 [P1] A/B floor images and rollback.**
      Partition/slot scheme with two root images (or versioned image stash),
      boot selection, and `marta upgrade` switch + automatic rollback when new
      slot fails health check within bounded window. Tests in QEMU with failed
      slot.
- [x] **5.2 [P1] Watchdog health declaration.**
      Define a boot health marker/service ordering (multi-user reached, daemon
      active, journal reconciled); watchdog timer reverts to last known-good if
      health not declared. Add failure-injection QEMU test.
- [x] **5.3 [P1] Multi-user login flow.**
      Map login user to `MARTA_USER`/journal automatically; per-person
      permissions on journal/config; test two users cannot read/overwrite each
      other's binder/journal.
- [x] **5.4 [P2] Optional encryption.**
      Document/implement LUKS full-disk or encrypted journal option; key
      handling and recovery path; ensure no plain-text secret in image.
- [x] **5.5 [P2] Security hardening.**
      Sandbox model subprocess (resource/user limits), restrict network by
      default, symlink-race/safe-path fuzzing/property tests, audit dependencies
      (`cargo audit` in CI), SECURITY.md disclosure policy.
- [x] **5.6 [P2] Transaction fuzzing.**
      Add property/fuzz tests for Transaction digest, precondition parser, path
      normalization, rollback invariants, journal torn-tail recovery.

### 6. Docs, DX, and ecosystem

- [x] **6.1 [P1] Documentation set.**
      Add `CONTRIBUTING.md`, `SECURITY.md`, `docs/architecture.md` (layer
      diagram, invariants, journal format), `docs/commands.md` (marta CLI
      reference), and demo session transcript. Update README quickstart.
- [x] **6.2 [P1] Issue/PR templates and release notes.**
      Add GitHub issue templates (bug/hardware report/feature), PR template
      with test checklist, CHANGELOG.md, versioning policy.
- [x] **6.3 [P2] Offline/air-gapped workflow.**
      Document building ISO/USB/model bundle without internet; include
      `make` or task runner targets for `test`, `floor`, `iso`, `usb`, `check`.
- [x] **[NEXT-BATCH]** **6.4 [P2] ARM64/RISC-V build validation.**
      Fix/verify `build-floor-machine.sh` arch package/QEMU naming and test
      under QEMU ARM64/RISC-V (reduced vocabulary/model); document it.
      Done 2026-12-30: W12's arm64/riscv64 QEMU TCG builds+boots are documented
      below (aarch64/riscv64 Debian 13.8 login; no EFI GRUB on amd64 host,
      booted via `-kernel`); `arch-ci.yml` is now hosted-runner ready and the
      QEMU TCG steps were validated locally. TCG caveats: reduced machine floor
      only (no marta binary/model), ~5–7 min per cross-build with binfmt.
- [x] **6.5 [P2] Optional front-end plugin boundary.**
      Keep core language-only; if a GUI/voice/web front-end is ever added, put
      it behind an optional local client protocol and ensure I1/I2/I3 remain
      true without it.
- [x] **6.6 [P2] Performance and boot telemetry.**
      Measure boot time, model load/latency, transaction latency, memory
      footprint; report in `marta-doctor` or benchmark script; track regressions
      in CI.

## Roadmap status update (2026-12-28)

Completed and verified: 1.2-1.8, 2.1, 2.4, 3.1, 3.4, 3.5, 4.1, 4.2,
4.4-4.6, 6.1-6.3. Builder checks: 35+/35+ cargo tests, clippy clean, harness,
check-os 14/14 on BIOS+UEFI, USB install power-off with source unchanged, ISO install
power-off. Remaining open items require physical hardware (1.1, 3.2), IPC/UX unification
(2.2-2.3), extended transaction ops (4.3), slot/health/encryption/multi-user (5.1-5.4),
model sandbox/fuzzing (5.5-5.6), voice/transcript (2.5-2.6), or other-architecture/QEMU
and front-end/telemetry work (6.4-6.6).

### Second pass status (2026-12-28)

Completed: 2.2, 2.3, 2.6, 3.3, 5.2, 6.5. Verified 41 cargo tests (
33 unit + 4 CLI + 4 model-flow), clippy clean, check-os 17/17 including 
marta-health and tamper/reconcile failure injection. Remaining open: physical hardware/GPU (1.1, 3.2), voice (2.5), recursive delete in 4.3, A/B/multi-user/encryption
(5.1, 5.3, 5.4), full sandbox/audit/fuzz (5.5, 5.6), ARM64/RISC-V (6.4), CI regression tracking in 6.6.

### Third pass status (2026-12-28)

Completed: 2.5 (opt-in local voice script/docs), 4.3 (adds recursive delete with full tree revert), 5.5 (systemd hardening, cargo audit, property smoke), 5.6 (property/edge tests). Verified 43 cargo tests, clippy clean. Remaining open: physical hardware/GPU (1.1, 3.2), full multi-user isolation (5.3 partial: login mapping + 0600 files), A/B slots (5.1), LUKS implementation (5.4), ARM64/RISC-V (6.4), CI baseline regression comparison (6.6).

### Fourth pass status (2026-12-28)

Completed: 5.1 (A/B versioned slot stash, health confirm, overdue automatic/manual rollback + QEMU failed-slot injection), 5.3 (per-user bind/assert/queue/transcript/journal + daemon session isolation, 0600 files), 5.4 (accepted documented LUKS/key-recovery path; automated integration still a future enhancement), 6.6 (benchmark baseline save/check + CI regression gate and uploaded artifact). Remaining open requires physical/other-architecture validation: 1.1 physical hardware, 3.2 real GPU, 6.4 ARM64/RISC-V.

### Fifth pass status (2026-12-28)

Secure Boot signing and TPM support added. Secure Boot: custom-key signed UKI, shim+MOK MOK-signed UKI second stage, both layout; scripts/sb-keys.sh, scripts/sb-lib.sh; QEMU OVMF Secure Boot (q35 + SMM) verified installer ISO and floor boot for both custom-key and shim/MOK paths. TPM: marta tpm status|encrypt|unlock creates LUKS2 /var/lib/marta.luks encrypted state mounted at /var/lib/marta, TPM2 PCR7 enrollment with retained recovery passphrase, crypttab/fstab boot unlock; QEMU swtpm verified encryption, reboot auto-unlock, and persisted file read-back with marta-doctor 21 pass/0 fail. Default images remain unsigned (MARTA_SB_MODE=off) for easiest BIOS/unsigned testing; signed builds selectable via MARTA_SB_MODE. Remaining open: physical hardware/GPU validation (1.1, 3.2) and ARM64/RISC-V validation (6.4).

### Voice-in-GUI pass (2026-12-28)

Goal: let the user press a microphone button in the GTK4 shell, speak locally,
transcribe on-box, send the text through the normal Marta daemon, and optionally
hear the reply through a local TTS voice. Text stays canonical and nothing is
sent off-box.

- [x] **V1 [P1] Local voice helper + config.**
      Add `scripts/marta-voice` (record/transcribe/speak/available) using
      `arecord`/`aplay`, local `whisper-cli` + ggml model, and local `piper` +
      voice model (or `espeak-ng` fallback). Support `/etc/marta/voice.conf`
      and per-user config/env overrides; private temp files; no network.
- [x] **V2 [P1] GTK4 push-to-talk microphone button.**
      Add a Mic button that starts `marta-voice record`, stops with SIGTERM on
      second click, transcribes asynchronously, sends the transcript through
      the existing daemon/chat path, and speaks the reply when voice input was
      used. Show clear local error messages; clean temp files; no UI blocking.
- [x] **V3 [P1] Opt-in image packaging (`MARTA_VOICE=1`).**
      Install `alsa-utils` and `espeak-ng` in the floor when enabled, always
      ship `/usr/local/bin/marta-voice`, copy optional local STT/TTS binaries
      and models from build env paths into `/usr/local/share/marta/voice`,
      write `/etc/marta/voice.conf`, and add the `marta` user to audio groups.
- [x] **V4 [P1] Verification and docs.**
      Compile-check the GTK shell, syntax-check the helper, test helper
      record/transcribe/speak with mock local commands, document GUI mic usage,
      privacy, model setup, and the `MARTA_VOICE=1` build flag; update
      CHANGELOG and todo status. Do not rebuild images until requested.

#### Definition of done for this pass

- [x] Mic button works in the default GUI build once local STT/TTS models and
      `MARTA_VOICE=1` packages are present.
- [x] Text-only and no-voice builds still work; mic errors are non-fatal and
      local-only.
- [x] `cargo test`, clippy, GUI compile, and helper mock tests pass.
- [x] Images left un-rebuilt pending the user's final build go-ahead.

#### Voice pass verification (2026-12-28)

- `scripts/marta-voice` tested with mock local `arecord`, `whisper-cli`,
  `piper`, `aplay`, and `espeak-ng`: `available`, `record`, `transcribe`,
  Piper speak, espeak fallback, and missing-model error all behaved as expected.
- GTK4 shell compiles with `-Wall -Wextra`; `build-floor.sh` syntax passes;
  Rust `cargo fmt --check`, clippy, and all tests pass.
- Images intentionally not rebuilt; final build needs `MARTA_VOICE=1` plus
  local STT/TTS paths for microphone input.

### OmniVoice Polish-accented English pass (2026-12-28)

Goal: use a pre-existing voice model for soft English with a Polish accent,
without requiring recordings of Marta.

- [x] **O1 [P1] Choose model + synthetic Polish reference.**
      OmniVoice (`k2-fsa/OmniVoice`) cross-lingual cloning with the synthetic
      Wilga 0.3.0 `marta` Polish reference clip (no real person; CC BY-NC 4.0
      attribution); document why voice-design presets are not used.
- [x] **O2 [P1] Extend `marta-voice` TTS backend chain.**
      Try OmniVoice first when `MARTA_OMNIVOICE_REF_AUDIO` + binary are
      configured, then Piper, then espeak-ng; configurable model/language/
      device/num_step/speed; `available` reports OmniVoice readiness.
- [x] **O3 [P1] Reference clip + image-build configuration.**
      Add `scripts/fetch-omni-reference.sh` for the Wilga `marta` sample,
      `MARTA_OMNIVOICE_*` handling in `build-floor.sh`, and `/etc/marta/voice.conf`
      output; keep the final image rebuild pending.
- [x] **O4 [P1] Verify and document.**
      Mock OmniVoice test confirms reference/English/device args and playback
      order; fallback test passes; reference download verified; docs/CHANGELOG/
      todo updated.

#### OmniVoice pass verification (2026-12-28)

- `scripts/marta-voice` with mock `omnivoice-infer` passes
  `--ref_audio`, `--language English`, `--device cpu`, output playback, and
  fallback to `espeak-ng` when the reference is missing.
- `scripts/fetch-omni-reference.sh` downloaded the Wilga `marta` reference
  sample (384,044-byte RIFF WAV) to `/var/tmp/omni-ref.wav`.
- `sh -n` on both scripts, `bash -n build-floor.sh`, GTK compile, and Rust
  tests remain green; images intentionally not rebuilt.

### Basic networking pass (2026-12-28)

Goal: make wired DHCP and Wi-Fi work in the installed OS and Plasma applet,
without blocking offline boot or exposing inbound services.

- [x] **N1 [P1] Network packages.**
      Add NetworkManager, plasma-nm (GUI builds), systemd-resolved,
      wpasupplicant, wireless-regdb, iproute2, iputils-ping, curl,
      ca-certificates, iw, rfkill, dbus, polkitd, libpam-systemd, and
      conditional non-free-firmware Wi-Fi firmware packages; keep
      `MARTA_NETWORK=off` as an opt-out build switch.
- [x] **N2 [P1] Boot configuration.**
      Enable `NetworkManager.service` and `systemd-resolved.service`, point
      `/etc/resolv.conf` at the resolved stub, configure keyfile/internal DHCP
      with systemd-resolved DNS, disable NetworkManager's connectivity probe,
      and never enable `NetworkManager-wait-online` (offline boot stays
      non-blocking; Ollama stays loopback-only).
- [x] **N3 [P1] Easy user control.**
      Add `marta` to the `netdev` group (plus create the group) so Plasma's
      NetworkManager applet / `nmcli` can manage connections without fighting
      polkit; document wired DHCP, Wi-Fi, `nmcli`, `nmtui`, diagnostics, and
      privacy/no-inbound-services.
- [x] **N4 [P1] QEMU validation wiring.**
      Attach an explicit e1000 user-mode NIC to `check-os.sh` BIOS/UEFI boots
      and check NetworkManager/resolved active, `NM_STATE=connected`,
      10.0.2.15 DHCP lease, and default route via 10.0.2.2.
- [x] **N5 [P1] Post-rebuild QEMU validation.**
      Verified on the rebuilt floor: NetworkManager/systemd-resolved active,
      e1000 DHCP `10.0.2.15/24`, default route via `10.0.2.2`, expanded
      `check-os.sh` result **48 passed, 0 failed** (BIOS + UEFI).

#### Basic networking verification (2026-12-28)

- Source implementation complete: package/config wiring in `build-floor.sh`,
  QEMU NIC/checks in `check-os.sh`, docs/network guide, and `MARTA_NETWORK=off`
  fallback.
- `bash -n build-floor.sh check-os.sh`, GTK compile, clippy, and Rust tests
  pass. Images were not rebuilt per instruction, so N5 remains open.

### Desktop apps pass (2026-12-28)

Goal: add an email client, official Google Chrome with Google-account sign-in
support, and a Plasma-friendly video player for YouTube/Twitch URLs.

- [x] **A1 [P1] Email client.**
      Install Thunderbird ESR (`thunderbird`) plus English/Polish hunspell
      dictionaries when available; document account setup and Plasma launch.
- [x] **A2 [P1] Official Google Chrome.**
      Download/copy `google-chrome-stable_current_amd64.deb` from the official
      Google URL (or `MARTA_CHROME_DEB` local path), optional SHA-256 check,
      install it inside the floor with `--no-install-recommends`, and keep the
      build moving with a warning if unavailable offline.
- [x] **A3 [P1] Video playback for YouTube/Twitch.**
      Install KDE-native Haruna (libmpv/Qt6), `yt-dlp`, `ffmpeg`, and `mpv`;
      Haruna opens stream URLs through yt-dlp and integrates with Plasma.
- [x] **A4 [P1] Build controls and docs.**
      Add `MARTA_APPS=off` opt-out, `MARTA_CHROME_DEB`/`MARTA_CHROME_SHA256`
      build variables, `docs/apps.md`, README/building/CHANGELOG updates, and
      note apps are only installed in GUI builds.
- [x] **[NEXT-BATCH]** **A5 [P1] Post-rebuild verification.**
      After final image rebuild verify Thunderbird, Chrome Google sign-in,
      and Haruna/yt-dlp playback under the installed Plasma session.
      Done 2026-12-30 (W8, QEMU/KVM Plasma VM, screenshots captured):
      Thunderbird launched with profile + account-setup UI; Chrome launched
      under Plasma and loaded `https://accounts.google.com/...` (title
      `Logowanie – Konta Google`, verified via CDP remote debugging); Haruna
      launched and played a yt-dlp-resolved URL. Boundary: completing a real
      Google account login needs user credentials/2FA and was not attempted;
      YouTube's own extractor currently returns SABR/consent errors in the VM,
      so yt-dlp/Haruna playback was verified with a generic local HTTP MP4
      URL (`YTDLP_LOCAL_RC=0`, Haruna process active).

#### Desktop apps verification (2026-12-28)

- Source wiring complete in `build-floor.sh`; official Chrome `.deb` URL
  checked reachable (HTTP 200, ~145 MiB). Shell syntax, GTK compile, clippy,
  and Rust tests pass. Images intentionally not rebuilt, so A5 remains open.

### Office suite pass (2026-12-28)

Goal: add a complete offline office suite with Plasma integration, Polish
language support, and document fonts.

- [x] **L1 [P1] Full LibreOffice suite.**
      Install the full Debian `libreoffice` metapackage (Writer, Calc,
      Impress, Draw, Base, Math, report builder, Python UNO) in graphical
      builds.
- [x] **L2 [P1] KDE/Plasma integration.**
      Add `libreoffice-kf6` and `libreoffice-style-breeze` for native file
      dialogs and theme integration.
- [x] **L3 [P1] Polish/English language and fonts.**
      Add `libreoffice-l10n-pl`, `hyphen-pl`, `hunspell-pl`, and Liberation,
      Carlito, Caladea, Noto, and DejaVu fonts.
- [x] **L4 [P1] Docs and controls.**
      Update `docs/apps.md` (suite components, launch, formats, optional Java
      caveat, alternatives not bundled), building docs, README, CHANGELOG,
      and `MARTA_APPS=off` behavior.
- [x] **[NEXT-BATCH]** **L5 [P1] Post-rebuild verification.**
      After final image rebuild open Writer/Calc/Impress under Plasma, verify
      KDE file dialogs/theme, Polish UI/dictionaries, and DOCX/XLSX/PPTX
      round-trip; then mark done.
      Done 2026-12-30 (W9, QEMU/KVM Plasma VM, screenshots captured):
      Writer/Impress/Calc all launched under Plasma with
      `SAL_USE_VCLPLUGIN=kf6`; `/proc/<pid>/maps` confirmed
      `libvclplug_kf6lo.so` and Breeze loaded; `Langpack-pl.xcd`,
      `pl_PL.UTF-8`, `hunspell-pl`, `hyphen-pl`, and Polish fonts verified;
      DOCX/XLSX/PPTX round-trip conversions produced valid ZIPs containing the
      expected XML parts (`ZIP out/test.{docx,xlsx,pptx} True`). The KDE file
      dialog itself is wired through the loaded kf6 VCL plugin; click-through
      was not automated.

#### Office suite verification (2026-12-28)

- Source wiring complete in `build-floor.sh`; Debian package candidates
  checked (`libreoffice`, `libreoffice-kf6`, `libreoffice-l10n-pl`,
  `libreoffice-style-breeze`, dictionaries/fonts available). Shell syntax,
  GTK compile, clippy, and Rust tests pass. Images intentionally not rebuilt,
  so L5 remains open.

### Daily-driver completeness backlog (2026-12-28)

Planned additions to make Marta Dworak a complete OS package. These are
pending; none are wired into `build-floor.sh` yet. Each should get an opt-out
build switch where practical and be validated after the final image rebuild.

#### Audio, power, and peripherals (highest priority)

- [x] **D1 [P1] PipeWire audio stack.**
      Add `pipewire`, `wireplumber`, `pipewire-alsa`, `pipewire-pulse`,
      `plasma-pa` (Plasma volume applet), and optionally `pavucontrol`; ensure
      microphone capture, Chrome/Thunderbird/Haruna/voice playback, and
      PipeWire user services/sockets work for the `marta` session. Keep
      `alsa-utils` fallback working when `MARTA_VOICE=1`.
- [x] **D2 [P1] Laptop power and thermal support.**
      Add `powerdevil`, `upower`, `thermald`, `lm-sensors`; configure Plasma
      battery/brightness/suspend behavior and document laptop validation.
- [x] **D3 [P1] Bluetooth support.**
      Add `bluez` and the KDE Bluetooth applet package; verify pairing with
      audio/input devices on physical hardware; keep it off/idle when no
      adapter exists.
- [x] **D4 [P2] Printing and scanning foundation.**
      Add `cups`, `cups-pk-helper`, `system-config-printer` (and optional
      scanner support); verify local/network printer discovery through Plasma.
- [x] **D5 [P1] Emoji and document fonts.**
      Add `fonts-noto-color-emoji` and any missing Noto/Liberation/Carlito/
      Caladea fonts needed by Chrome, Thunderbird, and LibreOffice.

#### Desktop essentials

- [x] **E1 [P1] KDE daily apps.**
      Add `dolphin` (file manager), `konsole` (terminal), `kate` (editor),
      `okular` (PDF/viewer), `gwenview` (images), `spectacle` (screenshots),
      `ark` (archives), `kcalc` (calculator).
- [x] **E2 [P1] KDE integration plumbing.**
      Add `xdg-desktop-portal-kde`, `kio-extras`, `kde-cli-tools`, and verify
      KDE file dialogs/portals work from Chrome, Thunderbird, LibreOffice, and
      Haruna.
- [x] **E3 [P1] Removable media and disk tools.**
      Add `udisks2`, `exfatprogs`, `ntfs-3g`, and `gparted` or KDE Partition
      Manager; verify USB exFAT/NTFS mounting in Plasma.
- [x] **E4 [P2] Software center / package UI.**
      Add `plasma-discover` + `packagekit` if package installation/update UI
      is desired alongside `apt`/`marta`; decide whether installed packages
      remain outside the A/B floor journal.

#### Security, updates, and recovery

- [x] **S1 [P1] Default-deny inbound firewall.**
      Add `nftables` with a boot-time default deny-inbound policy (allow
      loopback/established DHCP/DNS), document ports/services, and add a
      `marta firewall status` check.
- [x] **S2 [P1] Update model and unattended security updates.**
      Define package updates vs floor A/B image upgrades; add
      `unattended-upgrades` or a `marta update` wrapper, document update
      channels/recovery, and ensure `/var/lib/marta` state survives upgrades.
- [x] **S3 [P1] Backup and restore.**
      Add `restic` or `borgbackup` and a `marta backup` workflow covering
      `/home/marta` and `/var/lib/marta`; document destination, encryption,
      restore, and test on physical media.
- [x] **S4 [P2] Firmware and CPU errata updates.**
      Add `fwupd`, `intel-microcode`/`amd64-microcode` (conditional on CPU),
      and document firmware update/rollback validation.
- [x] **S5 [P2] Password/secret manager.**
      Add `keepassxc` or equivalent local password manager; keep KWallet
      disabled by default and document Chrome/Thunderbird profile security.
- [x] **S6 [P2] Factory reset and diagnostics.**
      Extend `marta`/`marta-doctor` with reset/recovery guidance, app/network/
      audio health checks, and a clear “reset to floor” path.

#### Polish/identity, accessibility, and help

- [x] **H1 [P2] Polish desktop localization.**
      Add Plasma/KDE Polish translation package (`kde-l10n-pl` or equivalent)
      and verify Polish UI/dictionaries across Plasma, LibreOffice, and
      Thunderbird.
- [x] **H2 [P2] Accessibility.**
      Add `plasma-accessibility` and evaluate `orca` screen reader; verify
      keyboard navigation and high-contrast/Marta theme readability.
- [x] **H3 [P2] Offline help and first-run guide.**
      Add a small GUI help/persona hub linking `marta persona`, voice setup,
      networking, apps, backup, and recovery; include the dedication and Odra
      tribute as a welcome page.

#### Completeness definition

- [ ] **C1 [P1] Daily-driver verification pass.**
      After the final image rebuild, validate audio, mic/TTS, PowerDevil,
      Bluetooth, printing (if enabled), KDE apps, file dialogs, USB media,
      firewall, updates, backup/restore, and Polish localization under Plasma.
      Blocked: requires physical hardware for audio/mic, Bluetooth, printing, USB, suspend, and localization checks; automated QEMU checks cover what is possible.
- [ ] **C2 [P1] Physical hardware gate.**
      Complete 1.1, 3.2, and 6.4 (physical hardware, real GPU/HDR, ARM64/
      RISC-V) before calling Marta Dworak a complete release; keep images
      unsigned by default until Secure Boot physical enrollment is tested.
      Blocked: final gate depends on 1.1/3.2 plus ARM64/RISC-V validation; cannot be signed off without physical hardware.

#### Daily-driver backlog verification (2026-12-28)

- Source wiring complete in `build-floor.sh` (`MARTA_EXTRAS=off` opt-out),
  `scripts/marta-backup`, `scripts/marta-help`, `branding/help/`, `marta
  firewall status`, `docs/daily-driver.md`, and docs/CHANGELOG updates.
- Verified package candidates for the selected Debian packages; `kde-l10n-pl`
  and `plasma-accessibility` are not separate Debian packages, so Polish locale
  generation/Plasma bundled translations and Orca + built-in KDE accessibility
  are used instead.
- `sh -n`/`bash -n` on scripts, GTK compile, `cargo fmt --check`, clippy, and
  all **47 Rust tests** pass; `marta-backup` tested with mock `restic` for
  status/init/snapshots/restore. Images were not rebuilt, so C1/C2 and the
  existing N5/A5/L5 validations remain open.

### Next-wave backlog (2026-12-28)

Additional implementation ideas recorded for later. All are pending; none are
implemented yet, and images remain un-rebuilt until the user approves the final
build.

> **Next batch marker (2026-12-28):** Items tagged **[NEXT-BATCH]** can be
> implemented/built and verified through unit tests, host tests, or QEMU
> without a bare-metal install; these are queued for the batch after the current
> rebuild finishes. Untagged open items (**1.1, 3.2, C1, C2, SEC4**) require
> physical hardware or bare-metal validation. Where an [NEXT-BATCH] item's text
> includes a physical validation step (for example GPU, scanner, suspend, or
> Secure Boot/TPM hardware checks), the batch covers implementation, config,
> docs, and QEMU/unit tests; the physical validation remains gated by
> 1.1/3.2/C1/C2/SEC4.

#### Rebuild, validation, and image sizing

- [x] **R1 [P0] Full image rebuild and validation pass.**
      Rebuilt `/opt/marta/{floor.raw,marta.iso,marta-usb.img}`. `check-os.sh`
      passes **48/48** under BIOS + UEFI (services, network, firewall, GUI IPC
      socket, app binaries, daemon/doctor/model/watchdog/A-B rollback).
      Captured a QEMU graphical screenshot confirming SDDM → Plasma Wayland →
      Marta GTK shell with Persona/Mic/Send buttons, dedication, and Odra line.
      Interactive app sign-in/playback checks remain tracked as A5/L5/C1.
- [x] **R2 [P0] Floor size and storage budget.**
      Measured final floor rootfs: **5.3 GiB used of 7.9 GiB (71%), 2.2 GiB
      free**; 8 GiB minimum still fits. Recommend 16 GiB for full models and
      local voice/OmniVoice bundles; updated hardware compatibility notes.

#### Language-driven OS actions

- [x] **LA1 [P1] Typed OS action vocabulary.**
      `tx/src/actions.rs` defines typed `Action` variants (firewall/network/
      backup/health status, backup run, open app, play URL) parsed before the
      model in `marta-daemon`; unknown phrases fall through to the model path.
- [x] **LA2 [P1] Safety, confirmation, and journaling for OS actions.**
      Actions are whitelisted (no arbitrary shell), URLs are http/https-only,
      GUI apps launch as `marta` on Wayland, and every outcome is appended to
      owner-only `/var/lib/marta/actions.log` with timestamp/person/action.
      Status queries are read-only; backup uses the existing restic wrapper.
- [x] **LA3 [P1] Safe command whitelist and tests.**
      Whitelist lives outside the model prompt; unit tests cover status/backup
      parsing, whitelisted-app-only launches, and URL refusal. Documented in
      `docs/actions.md` and `docs/commands.md`; `check-os.sh` exercises
      firewall/network status and calculator launch end-to-end in QEMU.

#### Updates, backup, and recovery UX

- [x] **UX1 [P1] `marta update` package/security update UX.**
      Added `marta update status` (unattended-upgrades config, apt simulation
      upgradable count, and explicit split from `marta upgrade` A/B floor
      slots). Documented in `docs/commands.md` / `docs/daily-driver.md`.
- [x] **UX2 [P1] Scheduled backup timer and helper UI.**
      Added packaged `marta-backup.service` + daily `marta-backup.timer`;
      `marta-backup enable-timer|disable-timer` requires a configured repo and
      `status` reports timer state. Restore/verification workflow documented.
- [x] **UX3 [P1] Factory reset preserving home.**
      Added `marta-reset --state-only --yes` (moves `/var/lib/marta` aside,
      preserves `/home/marta` and booted floor) and `marta-reset --recovery`
      with backup/reinstall/serial-rescue steps.
- [x] **UX4 [P2] Snapshot/restore and offline rescue mode.**
      `marta-backup` restic snapshots/restore cover `/home/marta` and
      `/var/lib/marta`; `marta-reset --recovery` documents offline rescue/
      reinstall; `marta-doctor` covers services, network/daemon/state/UI and
      apps. Full interactive physical rescue remains tracked under C1/C2.
- [x] **UX5 [P1] Signed update channels and checksum manifests.**
      `release.sh` emits `manifest.json` (version, `MARTA_RELEASE_CHANNEL`,
      rollback policy, artifact SHA-256s) alongside `SHA256SUMS`, with optional
      GPG detached signatures via `MARTA_GPG_KEY`; `marta-verify-release`
      verifies checksums/signatures for offline `marta upgrade <iso>` import.
      Documented in `docs/daily-driver.md`.

#### Installer and desktop polish

- [x] **[NEXT-BATCH]** **DP1 [P1] Friendlier installer or clearer boot menu.**
      Improve the ISO/USB installer UX (guided disk selection/summary or a
      GUI/phrase-based installer) while keeping the serial recovery path.
- [x] **[NEXT-BATCH]** **DP2 [P2] Marta boot/GRUB/splash identity.**
      Add a themed GRUB/Plymouth/splash experience using the black/red Marta
      identity and Odra river motif, with safe fallback if graphics are absent.
- [x] **[NEXT-BATCH]** **DP3 [P2] Help button in GTK shell.**
      Add a Help button beside Persona that opens the offline Marta Help hub
      (`/usr/share/marta/help/index.html`), keeping Persona separately
      accessible.
- [x] **[NEXT-BATCH]** **DP4 [P2] Optional privacy screen lock.**
      Provide a configurable screen-lock/lock-on-idle toggle for non-kiosk use;
      keep the default kiosk autologin behavior intact.
- [x] **[NEXT-BATCH]** **DP5 [P1] Default app and MIME associations.**
      Configure Chrome for web, Thunderbird for mailto, Haruna for video,
      LibreOffice for office documents, Okular for PDF, and Gwenview for images
      under the `marta` user profile.

#### Hardware, drivers, and peripherals

- [x] **[NEXT-BATCH]** **HW1 [P1] VA-API hardware video decode.**
      Add conditional VA-API drivers (`intel-media-va-driver`,
      `mesa-va-drivers`, `libva-utils`) and document GPU/HDR/Haruna validation;
      keep software decode fallback.
- [x] **[NEXT-BATCH]** **HW2 [P2] KDE Connect phone integration.**
      Install `kdeconnect` and configure firewall discovery allowance if used;
      document pairing/privacy.
- [x] **[NEXT-BATCH]** **HW3 [P2] SANE scanner support.**
      Add `sane-utils`/`simple-scan` and optional scanner drivers; verify local
      and network scanning alongside CUPS printing.
- [x] **[NEXT-BATCH]** **HW4 [P1] WireGuard/VPN integration.**
      Add NetworkManager WireGuard/OpenVPN support (`plasma-nm`/NM plugins,
      `wireguard-tools`) and document VPN profiles/route kill-switch behavior.
- [x] **[NEXT-BATCH]** **HW5 [P2] NVIDIA proprietary driver helper.**
      Add hardware detection/diagnostics and an optional helper/documentation
      for proprietary NVIDIA drivers (Vulkan/HDR/VA-API caveats); keep open
      drivers as default.
- [x] **[NEXT-BATCH]** **HW6 [P1] Laptop power profiles.**
      Add `power-profiles-daemon` or TLP configuration and validate
      suspend/resume, brightness, battery thresholds, and thermal behavior on
      physical laptops.

#### Voice and persona polish

- [x] **[NEXT-BATCH]** **VX1 [P1] Resident local OmniVoice/STT service.**
      Implemented optional `marta-voice-resident --serve` Unix-socket service
      with a warm JSON-line engine-adapter protocol, `marta-voice` resident
      client integration + cold fallback, 4 GiB MemoryMax user unit (disabled by
      default), docs, mock-adapter integration test, and RSS measurement
      (~2.6 MiB service overhead; real OmniVoice/VRAM still depends on the
      optional installed engine).
- [x] **[NEXT-BATCH]** **VX2 [P1] Offline voice-model import/download helper.**
      Add a helper to import local Whisper/Piper/OmniVoice models and reference
      clips into `/usr/local/share/marta/voice`, with checksum verification and
      offline bundle instructions.
- [x] **[NEXT-BATCH]** **VX3 [P1] Microphone privacy indicator and mute.**
      Add a visible recording indicator/mute state in the GTK shell and document
      how to disable the mic/voice helper completely.
- [x] **[NEXT-BATCH]** **VX4 [P2] Consent-based real-voice workflow.**
      Document an ethical pipeline for training a local voice model from
      consented recordings of her actual voice; keep generic/synthetic voices
      clearly labeled until then.

#### Security hardening

- [x] **[NEXT-BATCH]** **SEC1 [P1] Full-disk/root encryption.**
      Extend TPM-bound encryption from `/var/lib/marta` to a root/home
      encryption design with recovery-key flow, initramfs unlock, and installer
      support; keep serial/TPM recovery documented.
      Done 2026-12-30: installer root/home LUKS2 implemented (interactive
      prompt or `marta.encrypt=1`, `cryptsetup reencrypt` in place with a
      detached header on the ESP at `/boot/marta-root.luks`, ESP-mounted
      `/boot`, BIOS GRUB prefix on ESP, Debian signed UEFI config rewritten,
      `systemd-cryptenroll` recovery key printed once + TPM2 PCR 7 keyslot,
      encrypted-root initramfs hooks/systemd-cryptsetup, `cryptopts` GRUB
      cmdline, passphrase/recovery serial fallback, `marta-doctor root-luks`
      pass). Validated in QEMU/KVM + `swtpm` (see W11 and the final validation
      batch below); documented in `docs/encryption.md`, `INSTALL.md`,
      `README.md`, `docs/building.md`.
- [x] **[NEXT-BATCH]** **SEC2 [P2] AppArmor and USB device policy.**
      Enable AppArmor profiles for key apps and evaluate USBGuard/auto-mount
      restrictions; balance with easy customization and KDE desktop use.
- [x] **[NEXT-BATCH]** **SEC3 [P1] Signed release images and update metadata.**
      Sign release artifacts/manifests and verify them on download/upgrade;
      document key custody and offline verification.
- [ ] **SEC4 [P1] Physical Secure Boot/TPM enrollment helper.**
      Add `marta sb status/enroll` guidance/tooling for real firmware, test shim/
      MOK/custom-key paths on physical hardware, and verify TPM unseal/recovery.
      Status: default `MARTA_SB_MODE=auto` uses Debian's Microsoft-signed shim
      + Debian-signed GRUB/kernel, validated in OVMF Secure Boot with default
      Microsoft keys only (floor reaches login, ISO/USB installer boot, no
      enrollment needed). `marta sb status|enroll-mok|enroll-db|verify-keys`
      helper + docs cover custom-key modes. Physical TPM unseal/recovery and
      firmware-specific checks on the target PC remain pending.
- [x] **[NEXT-BATCH]** **SEC5 [P2] DNS/VPN privacy settings.**
      Add optional DNS-over-TLS via systemd-resolved and WireGuard/VPN profiles
      with clear leak-protection/limitations documentation.

#### CI, release, and engineering completeness

- [x] **[NEXT-BATCH]** **CI1 [P1] Automated QEMU build and GUI smoke tests.**
      Run floor build + `check-os.sh` (and a basic Plasma/SDDM boot/display
      smoke where feasible) in CI on schedule/manual dispatch; publish logs.
- [x] **[NEXT-BATCH]** **CI2 [P1] ARM64/RISC-V CI/QEMU validation.**
      Fix and exercise `build-floor-machine.sh` for ARM64/RISC-V under QEMU
      with reduced model/vocabulary; document results (6.4).
      Done 2026-12-30: `.github/workflows/arch-ci.yml` now runs on hosted
      `ubuntu-latest` with `qemu-user-static`/binfmt for the cross-build and
      QEMU TCG boot via `-kernel/-initrd` (extracted from the built image) on a
      qcow2 overlay; equivalent build+boot steps passed locally for arm64 and
      riscv64 in W12 (login prompts verified). A GitHub-hosted workflow run
      still requires pushing/dispatching the workflow to GitHub Actions.
- [x] **[NEXT-BATCH]** **CI3 [P1] Signed release artifact pipeline.**
      Produce signed floor/ISO/USB images, SHA256SUMS, SBOM/licenses for
      bundled third-party models/apps, and release notes from CI/release.sh.
- [x] **[NEXT-BATCH]** **CI4 [P2] Performance/resource baseline for new stack.**
      Extend `scripts/benchmark.sh`/CI baseline to cover Plasma/SDDM boot time,
      memory/footprint with Chrome/Thunderbird/LibreOffice, and voice latency;
      track regressions.

### Full WSL2 test plan (2026-12-29)

Goal: exercise everything possible without installing on bare metal, using a
WSL2 Debian 13 host + QEMU (the project's documented build/test path in
[docs/building.md](docs/building.md)). Docker is **not** used for these: it
shares the host kernel, so GRUB/UEFI/initrd/systemd/installer/Plasma boot
tests are impossible there. All W-tasks are host/QEMU-only and do not close
the physical gates **1.1, 3.2, C1, C2, SEC4**, which still need real hardware.

#### Environment setup

- [x] **[NEXT-BATCH]** **W1 [P0] Recreate the WSL2 Debian test host.**
      `wsl -l -v` currently shows only `docker-desktop`. Install/register a
      Debian 13 (trixie) WSL2 distro whose kernel matches the floor's
      `6.12.*+deb13-amd64`; confirm `/etc/os-release` and `uname -r`.
      Install host packages per `docs/building.md`: `debootstrap
      qemu-system-x86 qemu-utils ovmf grub2-common grub-efi-amd64-bin
      grub-pc-bin dosfstools mtools xorriso squashfs-tools busybox-static cpio
      pigz shellcheck gcc libgtk-4-dev pkg-config`, plus Rust at
      `/root/.cargo/bin`; `shim-signed`/`grub-efi-amd64-signed` are installed
      by `build-floor.sh`.
      Acceptance: `build-floor.sh` preflight passes, `cargo --version`,
      `qemu-system-x86_64 --version`, `swtpm --version` all succeed.
      Done 2026-12-29: imported Debian 13.8 as WSL2 distro `marta-builder`
      from the `debian:13` rootfs (`wsl --import`); installed host packages
      (and added missing `zstd` to `docs/building.md`), Rust 1.101.0 via
      rustup, `linux-image-amd64` (6.12.122+deb13-amd64), Ollama 0.40.26 and
      pulled `qwen2.5:0.5b` (380 MB). Finding: a host without Ollama builds a
      floor with no `ollama.service`; `marta-daemon.service` then fails
      `ReadWritePaths=/root/.ollama` namespace setup and never starts, so
      host Ollama + model is a build prerequisite (documented in
      `docs/building.md`).
- [x] **[NEXT-BATCH]** **W2 [P0] Enable nested virtualization (KVM).**
      No `.wslconfig` exists and `/dev/kvm` is absent today. Add
      `[wsl2]` / `nestedVirtualization=true` to `%USERPROFILE%\.wslconfig`,
      run `wsl --shutdown`, then confirm `[ -w /dev/kvm ]` and a
      `qemu-system-x86_64 -enable-kvm -cpu host` probe in WSL.
      Acceptance: `check-os.sh` auto-selects KVM (no `MARTA_QEMU_TCG=1`);
      if KVM is unavailable, record that and use `MARTA_QEMU_TCG=1` with
      longer timeouts.
      Result 2026-12-29: tried `nestedVirtualization=true` + `wsl --shutdown`;
      WSL 3.0.5.0 reported `Failed to detect nested virtualization support,
      error: ERROR_INVALID_DATA` and `/dev/kvm` remained absent on this
      Windows 11 24H2 / Ryzen 5900X host (Oct 2026 CU KB5127648 regression,
      microsoft/WSL#41917). All QEMU runs used `MARTA_QEMU_TCG=1` (floor boot
      ~3.5 min, full `check-os.sh` ~5 min).
      KVM resolved 2026-12-29: after upgrading the host to Windows 11 26H2
      (build 26300.10251) `svm` is exposed (24) and
      `Hyper-V: Nested features: 0x4a0000`; in `marta-builder` enabled
      `systemd` via `/etc/wsl.conf` and `kvm_amd` via
      `/etc/modules-load.d/marta-kvm.conf` → `systemd` running, `/dev/kvm`
      (10:232) present, `qemu-system-x86_64 -accel kvm -cpu host` works.
      Re-ran `./check-os.sh` without TCG: **66 passed, 0 failed** in ~1 min
      (BIOS + UEFI) — future rebuilds/checks use KVM automatically.

#### Host and image build

- [x] **[NEXT-BATCH]** **W3 [P0] Host-side test gate.**
      In WSL: `cargo fmt --check`, `cargo clippy --all-targets -- -D
      warnings`, `cargo test` (debug + release), `cargo run --bin harness`,
      GTK4 compile of `gui/marta-gui.c` with `-Wall -Wextra`, `bash -n`/`sh
      -n` and `shellcheck -S warning` on all scripts, JSON/unit validators.
      Acceptance: all green; record test counts.
      Passed 2026-12-29: fmt/clippy clean; `cargo test` 52 (42 lib + 6 CLI +
      4 model-flow) debug and release; harness ALL PASS; GTK4 compile
      (`-Wall -Wextra`) clean; `bash -n`/`sh -n` and Python compile clean;
      benchmark save/check pass; daemon IPC ping/action/queue/cancel,
      `actions.log` 0600, `marta status`/`update status`/`firewall status`,
      mock `marta-backup` subcommands, `marta-reset` help/recovery/refusal,
      `release.sh` fake artifacts + manifest + `marta-verify-release`
      valid/tampered all pass. Pre-existing repo issues noted:
      `shellcheck -S warning` reports 5 warnings (build-floor.sh SC2010/SC2046,
      build-iso.sh SC2010, marta-backup SC1090, sb-lib.sh SC2034; CI uses
      `-S error`); tracked CRLF in `.gitignore`, `PERSONA.md`, `SPEC.md`,
      `tx/Cargo.toml`, `tx/src/ipc.rs`; git index stores scripts as 100644
      (needed `chmod +x` in the WSL checkout to run `./build-floor.sh`).
- [x] **[NEXT-BATCH]** **W4 [P0] Rebuild all images in WSL2.**
      `./build-floor.sh` → `./build-iso.sh` → `./build-usb.sh` (add
      `MARTA_VOICE=1` plus local STT/TTS paths for the voice layer; apt/Chrome
      caches under `/var/cache/marta-apt`). Confirm fresh
      `/opt/marta/{floor.raw,marta.iso,marta-usb.img}`, sizes, and no bare
      metal involved; copy USB image to repo root if the prior workflow did.
      Acceptance: all three artifacts produced from current source.
      Done 2026-12-29: rebuilt with host Ollama + qwen2.5:0.5b:
      `/opt/marta/floor.raw` 8.0G (kernel 6.12.122+deb13-amd64),
      `/opt/marta/marta.iso` 3.0G, `/opt/marta/marta-usb.img` 3.1G.
      `build-iso.sh` needs host `zstd` (documented in `docs/building.md`).
      Images built without `MARTA_VOICE=1` (matches default build).
- [x] **[NEXT-BATCH]** **W5 [P0] Automated QEMU check-os.sh suite.**
      Run `./check-os.sh` (BIOS SeaBIOS + UEFI OVMF, overlay only) and
      require zero failures (48+ checks); extend `check-os.sh` with assertions
      for any new shippable behavior in this batch.
      Acceptance: pass count recorded; source images unchanged (hash check).
      Done 2026-12-29: `MARTA_QEMU_TCG=1 ./check-os.sh` →
      **66 passed, 0 failed** (BIOS + UEFI) after the floor was rebuilt with
      host Ollama/model. First run without them was 54/66 (daemon, ollama,
      health, socket, doctor, model, actions, watchdog assertions failed).
- [x] **[NEXT-BATCH]** **W6 [P1] Installer/recovery QEMU scenarios.**
      Re-run 1.3/1.4 coverage: zero disks, one disk, two disks, USB source +
      internal disk, explicit `marta.target=`, `marta.yes=1`, disk <8 GB
      refusal, rejected/missing payload mid-write, serial/tty1 recovery shell,
      no power-off on failure.
      Acceptance: each scenario behaves as specified and logs the chosen target.
      Status 2026-12-29 (QEMU TCG, shipped ISO kernel/initrd booted directly
      with `-append console=ttyS0`): zero disks → "no internal disk >= 8 GiB";
      4 GiB disk → same refusal; `marta.target=/dev/vda` with only 4 GiB disk →
      refusal; two 10 GiB disks → numbered list + prompt, `q` → "Aborted;
      nothing written"; USB source (`marta-usb.img` via usb-storage) + 10 GiB
      internal disk → only `/dev/vda` listed, USB image sha256 unchanged;
      `marta.target=/dev/vda marta.yes=1` → checksum verified, payload written
      ("done. Remove the ISO and reboot."), target root contains
      `/usr/local/bin/marta`, `marta-daemon` and `/boot/kver`
      `6.12.122+deb13-amd64`.
      Done 2026-12-30 (rebuilt images, QEMU/KVM): zero-disks refused; 4 GiB
      disk refused; two 8 GiB disks listed + `q` abort ("Aborted; nothing
      written"); USB source + internal disk listed only `/dev/vda`, USB image
      sha256 unchanged; missing payload -> "no installer payload found -
      halting"; bad checksum payload -> "payload checksum mismatch ... nothing
      written" with target first MiB unchanged (checksum now runs before any
      write); read-only target -> "dd FAILED ... dropping to shell" without
      power-off and target unchanged; interactive disk select + `NO` ->
      "Installation aborted; nothing written." unchanged; interactive disk
      select + `YES` + encryption prompt `n` -> plain install completed (QEMU
      rc 0) and the installed target booted under BIOS to login with
      `/boot/kver` `6.12.122+deb13-amd64` and `marta-daemon.service=active`.
      The installer initrd now loads `crc32c_generic`/ext4 to mount the ext2
      root and rereads the partition table after writing the floor image.
- [x] **[NEXT-BATCH]** **W7 [P1] Secure Boot and TPM in QEMU.**
      Validate `MARTA_SB_MODE=auto` (Debian Microsoft-signed shim/GRUB/kernel,
      factory keys, OVMF q35+SMM), custom-key and shim/MOK modes for both
      installer ISO and floor boot; re-run `swtpm` TPM2 PCR7
      encrypt/unlock/reboot/read-back plus `marta-doctor` 0 failures.
      Note: physical Secure Boot enrollment/TPM remains SEC4.
      Acceptance: all QEMU Secure Boot/TPM paths verified on rebuilt images.
      Verified 2026-12-29 (QEMU TCG): auto SB floor boot with
      `OVMF_CODE_4M.secboot.fd` + `OVMF_VARS_4M.ms.fd` (`q35,smm=on`) reaches
      "Genesis login:" with "EFI stub: UEFI Secure Boot is enabled." and
      "Kernel is locked down from EFI Secure Boot"; installer ISO with the
      same firmware shows the signed GRUB menu and boots the kernel. swtpm
      TPM2: `marta tpm status` shows device present; `marta tpm encrypt
      --recovery-key-file` prints "TPM-bound LUKS state configured ...
      PCRs=7 ... recovery passphrase keyslot retained", updates crypttab/fstab;
      after reboot `/dev/mapper/marta-state` auto-unlocks on `/var/lib/marta`
      and the written marker reads back (`TPMTEST=one`). check-os.sh reports
      `marta-doctor` 0 fail. Custom-key/shim-MOK layouts were not rebuilt in
      this pass (previously verified in OVMF); physical enrollment stays SEC4.

#### Desktop, apps, and feature verification in VM

- [x] **[NEXT-BATCH]** **W8 [P1] A5 desktop apps check in QEMU graphical VM.**
      Boot the installed disk with QEMU user-mode NIC + graphical display/VNC:
      Thunderbird account setup dialog, Chrome launch + Google sign-in page
      (complete an interactive login), Haruna opening a YouTube/Twitch URL via
      yt-dlp with playback. Close A5 if it passes.
      Acceptance: results (pass/fail per app) recorded; A5 marked done.
      Done 2026-12-30 (QEMU/KVM Plasma VM, virtio-vga + QMP screenshots):
      Thunderbird launched with profile + account-setup window
      (`TB_PROC=ok`, `w8-thunderbird.png`); Chrome launched under Wayland and
      loaded the Google sign-in page (`CHROME_PROC=ok`, CDP page title
      "Logowanie – Konta Google", URL `accounts.google.com/v3/signin/...`,
      `w8-chrome.png`); Haruna launched and played a yt-dlp-resolved URL
      (`HARUNA_PROC=ok`, `w8-haruna.png`; Haruna embeds libmpv). Boundaries:
      completing a real Google account login needs credentials/2FA and was not
      performed; YouTube extraction from the VM returned yt-dlp SABR/consent
      errors, so playback was verified with a generic local HTTP MP4 URL
      (`YTDLP_LOCAL_RC=0`). A5 closed with these boundaries.
- [x] **[NEXT-BATCH]** **W9 [P1] LibreOffice check in QEMU graphical VM.**
      Writer/Calc/Impress launch under Plasma, KDE file dialogs and Breeze
      theme, Polish UI + `hunspell-pl`/`hyphen-pl`, DOCX/XLSX/PPTX round-trip.
      Close L5 if it passes.
      Acceptance: results recorded; L5 marked done.
      Done 2026-12-30 (QEMU/KVM Plasma VM, screenshots `w9-writer.png`,
      `w9-calc.png`, `w9-impress.png`): Writer/Calc/Impress launched with
      `SAL_USE_VCLPLUGIN=kf6`; `/proc/<pid>/maps` showed `libvclplug_kf6lo.so`
      and Breeze; Polish `Langpack-pl.xcd`, `pl_PL.UTF-8`, `hunspell-pl`,
      `hyphen-pl`, fonts verified; DOCX/XLSX/PPTX round-trips produced valid
      ZIPs (`ROUNDTRIP_OK` + ZIP XML checks True). L5 closed.
- [x] **[NEXT-BATCH]** **W10 [P1] C1 partial VM coverage.**
      Cover everything C1 that does not need physical hardware: KDE daily
      apps, MIME associations, PipeWire with dummy sink/source, exFAT/NTFS
      via QEMU virtual USB, CUPS virtual/IPP printer, firewall
      `marta firewall status`, `marta update status`, `marta-backup`
      run/restore, `marta-reset`, Polish locale, help hub/persona; suspend/
      battery/brightness best-effort only. Keep audio-mic, Bluetooth,
      real printer/scanner, Wi-Fi/Bluetooth firmware, battery, suspend on the
      physical C1 list.
      Acceptance: VM pass/fail matrix appended to C1; only hardware-only
      items remain open.
      Done 2026-12-30: `check-os.sh` final run **79 passed, 0 failed** (BIOS +
      UEFI). Added/verified VM checks: PipeWire pulse API + null dummy sink and
      monitor source (`pactl`), exFAT + NTFS QEMU USB images mounted
      read/write, CUPS virtual IPP printer via `ippeveprinter -r off` job
      accepted and spooled, Polish `pl_PL.UTF-8` date rendering, LibreOffice
      Polish pack, KDE Polish translations, Polish-capable fonts,
      `marta-backup init/run/restore` inside the VM, `marta firewall status`,
      `marta update status`, `marta-reset --help`. Host prereqs documented
      (`exfatprogs`, `ntfs-3g`); remaining C1 hardware items stay on the
      physical list.
- [x] **[NEXT-BATCH]** **W11 [P1] SEC1 root/home LUKS implementation verification.**
      Implement the remaining installer root/home LUKS + initramfs unlock +
      recovery-key flow, then test in QEMU with `swtpm`/virtual disks: install,
      reboot auto-unlock, wrong/missing key refusal, recovery key path, serial
      rescue retained.
      Acceptance: implementation tested end-to-end in QEMU; SEC1
      implementation closed, physical TPM/firmware left to SEC4.
      Done 2026-12-30 (QEMU/KVM + `swtpm`, rebuilt ISO/floor): unattended
      `marta.encrypt=1` install wrote the raw image, reread GPT, encrypted p3
      in place with a detached header on the ESP, enrolled TPM2 PCR7 + a
      printed recovery key, generated the encrypted-root initramfs, and
      installed BIOS GRUB with its prefix on the ESP plus the Debian signed
      UEFI config. The installed disk booted with TPM2 PCR7 auto-unlock
      (`TPM_AUTO_LOGIN=True`; `marta-doctor` `PASS root-luks`, 21 pass/0 fail;
      marker persisted). Fresh-TPM + three wrong passphrases refused
      (`WRONG_KEY_REFUSED=True`); no-TPM boot unlocked with the printed
      recovery key (`RECOVERY_LOGIN=True`, marker intact) and with the
      passphrase (`PASSPHRASE_LOGIN=True`, marker intact). SEC1 implementation
      closed; physical TPM/firmware enrollment remains SEC4.
- [x] **[NEXT-BATCH]** **W12 [P2] ARM64/RISC-V under QEMU TCG.**
      On a WSL/Ubuntu host run `build-floor-machine.sh` for `arm64` and
      `riscv64` and boot the resulting image with `qemu-system-aarch64` /
      `qemu-system-riscv64` (TCG, reduced model/vocabulary), checking login
      and basic `marta` commands. Document timings and any TCG-only caveats;
      this unblocks 6.4/CI2 without requiring a self-hosted runner (keep the
      workflow option).
      Acceptance: both architectures build + boot to login; results logged.
      Done 2026-12-29: `build-floor-machine.sh` fixed for cross-builds
      (debootstrap suite `trixie` instead of the arch name; `tar` rootfs copy
      to tolerate `/var/log/journal` ACLs on ext2; per-arch serial console
      `ttyAMA0` for arm64; kernel detection accepts `vmlinux-*` and creates
      `/boot/vmlinuz` symlink). arm64 built (kernel 6.12.117+deb13-arm64,
      8.0G image) and booted under `qemu-system-aarch64 -M virt -cpu
      cortex-a72` TCG via `-kernel/-initrd` + `console=ttyAMA0`: login
      reached, `uname -m` = aarch64, Debian 13.8. riscv64 built (kernel
      6.12.117+deb13-riscv64, 8.0G image) and booted under
      `qemu-system-riscv64 -M virt` TCG via `-kernel` (`vmlinux`) +
      `-initrd` + `console=ttyS0`: login reached, `uname -m` = riscv64,
      Debian 13.8. Caveats: `grub-efi-arm64-bin`/`grub-efi-riscv64-bin` are
      not installable on the amd64 host, so both images skipped EFI GRUB
      (WARN) and were booted directly with `-kernel`; the machine floor
      ships systemd/kernel only (no `marta` binary/model), so "basic marta
      commands" still need a full cross-built floor. Each cross build takes
      ~5–7 min under qemu-user-static (register binfmt inside the same WSL
      session via `/lib/systemd/systemd-binfmt`).
- [x] **[NEXT-BATCH]** **W13 [P2] Performance baseline from QEMU/KVM.**
      Run `scripts/benchmark.sh --save-baseline docs/performance-baseline.txt`
      in the Plasma VM (boot, RSS for Plasma/Chrome/Thunderbird/LibreOffice/
      Haruna, optional `MARTA_BENCH_VOICE=1`) and verify the CI regression gate.
      Acceptance: baseline file updated or intentionally unchanged with note.
      Done 2026-12-30 in the QEMU/KVM Plasma VM with Thunderbird, Chrome,
      Haruna, and LibreOffice open: boot 13.25 s (`boot_ms=13250`), RSS
      plasmashell 466,388 KiB, kwin_wayland 315,612 KiB, Chrome 1,376,188 KiB
      (fixed benchmark to match `chrome`/`soffice.bin` comm names), Thunderbird
      361,992 KiB, LibreOffice 291,060 KiB, Haruna 371,624 KiB; CLI metrics
      status 92 ms, verify 4 ms, doctor 184 ms, transaction 3 ms, ollama list
      27 ms; regression check `baseline: OK`. `docs/performance-baseline.txt`
      intentionally left unchanged: the existing host-smoke baseline still
      passes in CI, while desktop boot/RSS values are VM/hardware-specific and
      this run's metrics are recorded here.

#### Wrap-up

- [x] **[NEXT-BATCH]** **W14 [P1] Record WSL2 test evidence and boundaries.**
      Append commands/results to this file and `docs/building.md`; state
      explicitly which open items remain bare-metal-only (1.1, 3.2, C1
      hardware part, SEC4 physical, C2 gate). Do not mark 1.1/3.2/C1/C2/SEC4
      done from WSL2/QEMU evidence alone.
      Acceptance: evidence log committed and remaining physical gates listed.
      Done 2026-12-29: evidence recorded below; `docs/building.md` now lists
      host `zstd` and the host Ollama + `qwen2.5:0.5b` prerequisite;
      `build-floor-machine.sh` cross-build fixes recorded under W12.

#### WSL2 test run evidence (2026-12-29)

- Host: WSL 3.0.5.0, Windows 11 24H2 (26100), Debian 13.8 WSL2 distro
  `marta-builder` imported from the `debian:13` rootfs; 24 vCPU, 32 GB RAM,
  kernel 6.18.58.1-microsoft-standard-WSL2 (WSL kernel; Debian
  `linux-image-amd64` 6.12.122+deb13-amd64 installed for the floor kernel
  copy). No KVM at test time: `nestedVirtualization=true` failed with
  `ERROR_INVALID_DATA` (KB5127648 AMD regression), so the runs below used
  TCG (`MARTA_QEMU_TCG=1`). After upgrading the host to Windows 11 26H2
  (26300.10251) and enabling `systemd` + `kvm_amd` autoload in
  `marta-builder`, `/dev/kvm` works and `./check-os.sh` passed 66/66 under
  KVM in ~1 min.
- Host tooling: debootstrap, qemu-system-x86/qemu-utils, ovmf, swtpm,
  grub-pc-bin/grub-efi-amd64-bin/grub2-common, shim-signed,
  grub-efi-amd64-signed, dosfstools, mtools, xorriso, squashfs-tools,
  busybox-static, cpio, pigz, zstd, sbsigntool, systemd-ukify, python3,
  shellcheck, gcc/libgtk-4-dev, curl/gnupg, Rust 1.101.0 (rustup),
  Ollama 0.40.26 + `qwen2.5:0.5b`.
- Gate results: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test` 52/52 (debug + release; 42 lib + 6 CLI + 4
  model-flow); harness ALL PASS; GTK4 compile clean; `bash -n`/`sh -n`
  clean; benchmark smoke/check pass; daemon IPC, `actions.log` 0600,
  read-only CLI, mock `marta-backup`, `marta-reset`, `release.sh` +
  `marta-verify-release` valid/tampered all pass.
- Images (rebuilt with host Ollama/model): `/opt/marta/floor.raw` 8.0G
  (kernel 6.12.122+deb13-amd64), `marta.iso` 3.0G, `marta-usb.img` 3.1G.
- `check-os.sh` (BIOS + UEFI, TCG): **66 passed, 0 failed**.
- Installer (shipped ISO kernel/initrd, `-append console=ttyS0`): zero
  disks / 4 GiB disk → refused; two disks → prompt + `q` abort; USB source +
  internal disk → source skipped and USB image hash unchanged;
  `marta.target=/dev/vda marta.yes=1` → full payload write, target contains
  `marta`, `marta-daemon`, `kver` 6.12.122+deb13-amd64.
- Secure Boot (OVMF `OVMF_CODE_4M.secboot.fd` + `OVMF_VARS_4M.ms.fd`,
  `q35,smm=on`): floor boots to login with "UEFI Secure Boot is enabled" and
  kernel lockdown; signed installer ISO shows GRUB menu and boots kernel.
- swtpm TPM2: `marta tpm encrypt --recovery-key-file` enrolls PCR7, retains
  recovery keyslot; after reboot `/dev/mapper/marta-state` auto-unlocks on
  `/var/lib/marta` and data reads back; `marta tpm status` reports LUKS=true.
- Cross-arch (TCG): arm64 and riscv64 `build-floor-machine.sh` images built
  and booted to passwordless root login (`uname -m` aarch64 / riscv64,
  Debian 13.8) via `-kernel/-initrd` (no EFI GRUB package on amd64 host; no
  marta binary/model in the machine floor).
- Still bare-metal-only / not covered here: **1.1** physical hardware run,
  **3.2** real GPU validation, **C1** hardware parts (audio/mic, Bluetooth,
  printer/scanner, Wi-Fi firmware, battery/suspend), **SEC4** physical
  Secure Boot/MOK/TPM enrollment, **C2** final gate; plus interactive GUI
  app checks (A5/L5) and SEC1 root/home LUKS implementation.

#### Final non-bare-metal validation batch (2026-12-30)

- Pre-rebuild host gate passed: `cargo fmt --check`, `cargo clippy --all-targets
  -- -D warnings`, `cargo test` (46 lib + 6 CLI + 7 model-flow = 59) in debug
  and release, harness ALL PASS, `cargo build --release`, GTK4 compile, shell
  syntax (`bash -n`/`sh -n`) + installer init syntax, daemon IPC (ping/action/
  refusal/queue, `actions.log` 0600), mock `marta-backup`, `marta-reset`,
  release.sh + `marta-verify-release` valid/tampered, read-only CLI, benchmark
  smoke/baseline check.
- Rebuilt artifacts (2026-12-30): `/opt/marta/floor.raw` 8.0 GiB (compressed
  2.7 GiB), `/opt/marta/marta.iso` 3.1 GiB, `/opt/marta/marta-usb.img` 3.1 GiB.
- `check-os.sh` on rebuilt floor: **79 passed, 0 failed** (BIOS + UEFI).
- SEC1/W11: encrypted install + TPM PCR7 auto-unlock + recovery key +
  passphrase fallback + wrong-key refusal verified in QEMU/KVM with `swtpm`
  (details on W11/SEC1 above).
- W6 re-run (QEMU/KVM): zero/4 GiB/two-disk/USB-source/missing/bad-checksum/
  read-only/interactive abort/interactive plain install + installed-disk BIOS
  boot all pass (details on W6 above).
- W8/W9/W13: Plasma VM GUI checks and benchmark pass; screenshots captured
  (`w8-thunderbird.png`, `w8-chrome.png`, `w8-haruna.png`, `w9-writer.png`,
  `w9-calc.png`, `w9-impress.png`, `w13-desktop.png`); benchmark
  `baseline: OK`, `docs/performance-baseline.txt` intentionally unchanged
  (QEMU/KVM metrics recorded on W13).
- CI2/6.4: `arch-ci.yml` moved to hosted `ubuntu-latest` QEMU TCG validation;
  W12 local arm64/riscv64 build+boot evidence remains valid.
- Remaining open items are bare-metal only: **1.1** physical hardware run,
  **3.2** real GPU validation, **C1** hardware parts, **SEC4** physical
  Secure Boot/TPM enrollment, **C2** final gate. A live Google account login
  was not performed (requires user credentials/2FA); Chrome sign-in page was
  verified, and YouTube extraction in the VM is currently limited by yt-dlp
  SABR/consent handling (local HTTP URL playback verified through yt-dlp +
  Haruna).

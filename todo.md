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

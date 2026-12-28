# Working rules — token-efficient

Keep replies short: what changed, the result, the next step. Never re-narrate file contents.

## Rebuild minimization — primary objective
Minimize rebuilds to save time. Rebuilds are expensive; treat them as a last
step after a complete tested batch, never as an iterative dev tool.

- Default to **no rebuild**. Batch every pending source, package, config,
  branding, installer, script, and documentation change into one batch, then
  rebuild once after the mandatory pre-rebuild exhaustive test gate passes.
- Never rebuild per task, for documentation-only changes, or while tests are
  failing. Prefer host tests, mocks, unit tests, and QEMU/overlay checks first.
- Do not edit shipped source while a rebuild is running; it would invalidate the
  artifacts. Queue follow-up changes for the next batch instead.
- Use incremental caches: Cargo target dir, persistent apt/Chrome caches under
  `/var/cache/marta-apt`, cached compressed floor, and `pigz -3 -p <nproc>`.
  Never pass `-T0` to pigz (that parses as no-time + compression level 0).
- After a rebuild, run `check-os.sh` once; report results and defer any new
  source work to the next batch rather than triggering another rebuild.

## Tool use
- Batch independent reads (multiple `view`/`grep`) in one turn.
- Large files: `view_range` or `grep -n -C`; never dump whole files or `cat`.
- Don't re-read files or re-run commands whose result is already in context.

## Shell / WSL
- Run scripts in WSL Debian via base64: `echo $b64 | base64 -d > /tmp/x.sh; sh /tmp/x.sh`.
  This avoids PowerShell→wsl quoting mangling.
- Long builds (floor/ISO/QEMU): one async call, read output once on completion — no polling.
- Chain with `;`; gate with `if ($?)`.

## Mandatory pre-rebuild exhaustive test gate
Never start or ask for a rebuild (`build-floor.sh`, `build-iso.sh`, `build-usb.sh`)
until every check below that can run on the host/QEMU without a bare-metal
install has passed, however slow the build is. Fix every failure, then rerun
the whole applicable suite — not just the failing test. Report the pass/fail
results and any truly untestable hardware-only items before rebuilding.

### Host-side checks (all applicable)
1. **Rust / binaries**
   - `cargo fmt --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test` and `cargo test --release`
   - `cargo build --release`, then confirm `tx/target/release/{marta,daemon,doctor,watchdog}`
     are freshly rebuilt and contain the new code (mtime/hash/strings check).
   - Never let a build script silently fall back to stale release binaries;
     confirm Cargo was found at `/root/.cargo/bin` or `PATH`.
2. **GUI**
   - `gcc -Wall -Wextra -fsyntax-only $(pkg-config --cflags gtk4) gui/marta-gui.c`
     (when GTK4 dev is installed), plus a full link compile if practical.
3. **Shell / scripts**
   - Normalize new or edited scripts to LF and confirm executable bits.
   - `bash -n` for bash scripts and `sh -n` for POSIX scripts covering
     `build-floor.sh`, `build-iso.sh`, `build-usb.sh`, `check-os.sh`,
     `release.sh`, `install.sh`, `build-floor-machine.sh`, and every executable
     under `scripts/`.
   - Run `shellcheck -S warning` when installed.
   - Validate JSON with `python3 -m json.tool` and generated systemd units with
     `systemd-analyze verify` when available; check `nft -c -f` for firewall
     config when available.
4. **Language actions / daemon IPC**
   - Unit-test whitelist parsing, shell-injection refusal, URL safety, and
     app whitelist coverage.
   - Start the freshly built `marta-daemon` against a temporary `MARTA_ROOT`/
     socket; send status/action requests over the Unix socket; assert non-empty
     responses, `queued=false`, and action intercept before model availability.
   - Assert `/var/lib/marta/actions.log` is written with mode `0600`, correct
     person/action/outcome lines, and that risky/refused actions never execute.
5. **Helper scripts / release flow**
   - Test `marta-backup` with mock `restic` and `systemctl`: `status`, `init`,
     `run`, `snapshots`, `restore`, `enable-timer`, `disable-timer`, including
     repository/password arguments.
   - Test `marta-reset` `--help`, `--recovery`, and missing-`--yes` refusal
     without touching real `/var/lib/marta`.
   - Test `marta-verify-release` on valid and tampered directories.
   - Test `release.sh` in a temporary fake-artifact directory; validate
     `manifest.json`, `SHA256SUMS`, channel/version/hashes.
   - Test `marta update status`, `marta firewall status`, and other read-only
     CLI commands that can run on the host.
6. **Build-script and image wiring review**
   - Verify every new script/unit/asset/config is actually installed/copied by
     `build-floor.sh`/`build-iso.sh`/`build-usb.sh` (no dead source files).
   - Verify package lists, cache mounts, cleanup/unmount paths, and generated
     boot/GRUB/initrd snippets by static inspection and syntax checks.
   - Update `check-os.sh` with assertions for each new shippable behavior.

### After the gate passes
- Rebuild in order: `build-floor.sh` → `build-iso.sh` → `build-usb.sh`.
- Copy the USB image to the repo-root `marta-usb.img` if the prior workflow
  did so; remove staging directories and clean mounts.
- Run `./check-os.sh` and require zero failures (report pass count).
- Report artifact sizes, validation results, and remaining hardware-only
  checks. Any source edit after the gate invalidates it: rerun affected checks
  and the full applicable suite before rebuilding again.

## Facts — do not re-derive
- Latest verified Rust baseline: `cargo test` = **52** (42 lib + 6 CLI + 4
  model-flow), passed in debug and release; update this count when tests change.
- Host kernel = `6.12.122+deb13-amd64`; `vmlinuz` is at `/boot/vmlinuz-$KVER`.
- Floor rootfs is minbase-only: needs `systemd systemd-sysv initramfs-tools kmod` (+`linux-image-amd64`).
- `build-floor.sh` finds Cargo at `/root/.cargo/bin` or `PATH` and fails if the
  release build fails; apt/Chrome caches live under `/var/cache/marta-apt`.
- Secure Boot defaults to `MARTA_SB_MODE=auto` (Debian Microsoft-signed shim +
  Debian-signed GRUB/kernel; boots with factory Microsoft keys, no enrollment).
  Host packages `shim-signed` + `grub-efi-amd64-signed` are installed by
  `build-floor.sh`; custom modes remain `off|uki|shim|both`.
- Never boot `floor.raw` directly for verification: guest writes on ext2 corrupt
  it. Always use a qcow2 overlay (`build-floor.sh` and `check-os.sh` do this).
- `check-os.sh` waits 25s before login because signed UKI/shim boot is slower;
  keep the initial wait aligned with signed boot timing.
- Fix plan lives in [todo.md](todo.md); follow it. Items tagged `[NEXT-BATCH]`
  are queued until the current rebuild finishes.

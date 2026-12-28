# Working rules — token-efficient

Keep replies short: what changed, the result, the next step. Never re-narrate file contents.

## Tool use
- Batch independent reads (multiple `view`/`grep`) in one turn.
- Large files: `view_range` or `grep -n -C`; never dump whole files or `cat`.
- Don't re-read files or re-run commands whose result is already in context.

## Shell / WSL
- Run scripts in WSL Debian via base64: `echo $b64 | base64 -d > /tmp/x.sh; sh /tmp/x.sh`.
  This avoids PowerShell→wsl quoting mangling.
- Long builds (floor/ISO/QEMU): one async call, read output once on completion — no polling.
- Chain with `;`; gate with `if ($?)`.

## Validation — smallest covering command
- Rust changes → `cargo test` in `tx/`.
- Build-script changes → re-run that script, then one QEMU boot to verify.
- Re-run full floor/ISO build only when build scripts or shipped binaries changed.

## Facts — do not re-derive
- `cargo test` = 19/19; harness = 9/9; release `marta`/`daemon` are current ELF.
- Host kernel = `6.12.122+deb13-amd64`; `vmlinuz` is at `/boot/vmlinuz-$KVER`.
- Floor rootfs is minbase-only: needs `systemd systemd-sysv initramfs-tools kmod` (+`linux-image-amd64`).
- Fix plan lives in [todo.md](todo.md); follow it.

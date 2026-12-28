## Summary

## Why / linked roadmap item or issue

## Test checklist

- [ ] `cd tx && cargo fmt --check`
- [ ] `cd tx && cargo clippy --all-targets -- -D warnings`
- [ ] `cd tx && cargo test`
- [ ] `make harness`
- [ ] `bash -n` / `shellcheck -S error` on changed scripts
- [ ] `./check-os.sh` (for boot/floor/installer/model/service changes)
- [ ] Physical hardware report added if hardware behavior changed

## Invariants

- [ ] I1: model only emits intent; effects go through the transaction layer
- [ ] I2: text console/serial remains usable without the model
- [ ] I3: journal remains the truth; recovery/revert paths updated

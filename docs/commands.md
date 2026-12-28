# `marta` command reference

All commands honor `MARTA_ROOT` (default `/var/lib/marta`) and `MARTA_USER`
(default: `name=` in `wizard.conf`, else `marta`).

| Command | What it does |
| --- | --- |
| `marta` | interactive language loop (`marta> ` prompt, Ctrl-D exits cleanly) |
| `marta wizard` | first-run setup: name, model, mode tier |
| `marta persona` | print the Marta Dworak covenant persona (same text installed at `/usr/share/marta/PERSONA.md`) |
| `marta status` | person, requested/effective mode, model availability, hardware tier, journal size, queue depth, daemon online/offline |
| `marta cancel` | clear queued utterances (asks daemon via IPC, or clears queue directly if offline) |
| `marta transcript [show [n]\|export <file>\|clear]` | local session transcript under `<root>/session.log`; set `MARTA_REDACT=1` on export to mask emails/IPv4; disable writes with `MARTA_TRANSCRIPT=0` |
| `marta tpm status` | show TPM device, encrypted state file, crypttab/fstab configuration |
| `marta tpm encrypt [--recovery-key-file <file>]` | create LUKS2 state volume, enroll TPM2 PCR 7, migrate `/var/lib/marta`, configure boot unlock (recovery keyslot retained) |
| `marta tpm unlock` | manually attach via TPM2 and mount the encrypted state volume |
| `marta mode` | show mode; `marta mode cautious\|normal\|bold` persists tier in `wizard.conf` |
| `marta model status` | backend diagnostics: selected/requested model, fallback, Vulkan/CUDA runner, ICDs, GPU devices, model list |
| `marta model list` | compact effective model plus `ollama list` |
| `marta model full` | preflight RAM/disk, then `ollama pull` 7B model (progress on terminal) |
| `marta model reduced` | pull reduced 0.5B model |
| `marta model import <gguf> [name]` | offline import via temporary `Modelfile`; set `MARTA_MODEL_SHA256` to verify first |
| `marta why-model` | explain hardware detection and fallback decision |
| `marta bind list` / `show <name>` / `set <name> <value>` / `unset <name>` | manage persistent bindings (journaled in `.marta/`) |
| `marta assert list` / `add <rule>` / `remove <n>` / `test` | manage assertions; `test` checks `exists:`, `absent:`, `is_file:`, `is_dir:` rules, others advisory |
| `marta revert` | restore preimages of the last applied transaction |
| `marta log [n]` / `marta history [n]` | journal tail |
| `marta explain` | last transaction with pre/post diff preview |
| `marta preview <utterance>` | resolve through the model and print planned ops without applying anything |
| `marta transact` ops | model/resolver maps write, append, copy, rename/move, remove, mkdir, chmod (mode from octal content/intent, `executable`, or `read-only`), and recursive directory delete (explicit cost; full tree snapshot journaled for restore) |
| `marta verify` | validate journal warning, sequence, digests, and disk agreement |
| `marta export <file>` | export journal as JSON array |
| `marta import <file>` | validate JSON array (increasing seq, 64-hex digests) and atomically install as JSONL |
| `marta prune <n>` | keep newest `n` entries (default 100); pruned entries can no longer be reverted |
| `marta upgrade <image>` | stage A/B versioned image stash, keeping previous slot and `floor.prev.raw`; health confirms after reboot (`MARTA_UPGRADE_GRACE_SECS`, default 120) |
| `marta upgrade --status` / `--confirm` / `--rollback` | inspect slot state, confirm new slot, or manually restore previous slot image |
| `marta uninstall` | remove OS data/journal files under root |
| `marta why` | provenance and outcome of last decision |

## Preconditions

Transactions may include `exists:<path>`, `absent:<path>`, `is_file:<path>`,
`is_dir:<path>`, `size_lt:<bytes>:<path>`, and `sha256:<hex>:<path>`. Unknown
or failing preconditions refuse the transaction and record the refusal in the
journal.

## Modes

- `cautious` → Reduced: vocabulary `resolve`, `transact`; irreversible acts
  need confirmation.
- `normal` / `bold` → Full: vocabulary `resolve`, `bind`, `assert`, `transact`.

If the full model is requested but absent locally, the resolver transparently
falls back to the bundled reduced model and announces it.

# Architecture

```text
 SDDM → Plasma Wayland → GTK4 shell / ttyS0 / serial console
              │  natural language or direct marta commands
              ▼
        marta CLI ─── local Unix socket (newline JSON) ──► marta-daemon
              │                                                │
              │ (fallback if daemon offline)                  │ queue.jsonl backlog
              ▼                                                ▼
        resolver (local model)   marta-daemon (control plane, persistent)
              │  JSON Proposal (intent only — I1)
              ▼
      Transaction layer (tx crate)
        • safe relative paths under MARTA_ROOT
        • preconditions (exists/absent/is_file/is_dir/size_lt/sha256)
        • atomic apply, pre/post images, rollback
        • append-only JSONL journal + fsync
              │
              ▼
        files under /var/lib/marta (truth — I3)
              │
              ▼
        marta-watchdog reconciles journal ↔ disk
```

## Invariants

- **I1 — model produces intent, never effect.** `resolver.rs` returns a
  `Proposal`; `to_transaction` maps it to typed operations; only `TxLayer`
  applies them. Off-vocabulary or malformed output is refused.
- **I2 — floor usable without the model.** Text console and serial login work
  without ollama; intents queue in `queue.jsonl` and replay when the model
  returns. Serial ttyS0 drops to passwordless root login; the text-only build
  (`MARTA_GUI=off`) uses the tty1 `marta` session with the same fallback.
- **I3 — journal is truth.** Each applied transaction records digest, intent,
  outcome, provenance, affected paths, preimages and postimages. `marta
  verify` and `marta-watchdog` detect divergence and restore journal state.

## Journal format

`<root>/<person>.journal.json` is JSON Lines, one `JournalEntry` per line,
appended and fsynced per transaction. Loading tolerates a torn final line by
truncating to the valid prefix and reporting a warning. Legacy single-object
`Journal` files are accepted and rewritten on the next write.

```json
{"seq":1,"digest":"…64 hex…","intent":"write hello into note.txt","outcome":"Applied","provenance":"resolver:qwen2.5:0.5b conf:0.90","paths":["note.txt"],"preimages":["Absent"],"postimages":[{"File":{"content":[104,101,108,108,111]}}]}
```

## Boot and services

- `marta-daemon.service` — persistent control plane, queue replay, bind/assert
  replay, variance log; `Restart=always`.
- `sddm.service` — display manager; autologins user `marta` into
  `plasma.desktop` (Plasma 6 Wayland/KWin). Plasma autostarts the full-screen
  GTK4 shell, which talks to the daemon socket as the `marta` user. Plasma and
  System Settings remain beneath it for customization; logout returns to the
  styled SDDM greeter.
- `marta-console.service` — fallback interactive `marta` on tty1 used when the
  GUI layer is unavailable or built with `MARTA_GUI=off`; on exit/Ctrl-C execs
  `agetty` for passwordless recovery.
- `serial-getty@ttyS0.service` — stock serial recovery login.
- `ollama.service` — local model server bound to loopback, single model,
  memory limits (`MemoryHigh=75%`, `MemoryMax=85%`).
- `marta-watchdog.service`/`.timer` — periodic per-person journal
  reconciliation.

## Storage layout (`MARTA_ROOT`, default `/var/lib/marta`)

| Path | Purpose |
| --- | --- |
| `wizard.conf` | name, model, mode tier |
| `persist.json` | bindings and assertions (mirrored as files in `.marta/`) |
| `variance.json` | records differing resolutions for an utterance |
| `queue.jsonl` | durable utterances waiting for the model |
| `<person>.journal.json` | per-person journal (JSONL) |
| `.marta/<name>.bind` | materialized binding |
| `.marta/assert-<n>.rule` | materialized assertion |

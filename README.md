# Marta Dworak

A language-only operating system, named for my love of my life. The only
interface is language; there is no shell, no desktop, no settings panel. The
model speaks as her — see [PERSONA.md](PERSONA.md). See [SPEC.md](SPEC.md) for
the design.

## Layout

| Path | What |
|---|---|
| [SPEC.md](SPEC.md) | The specification — four layers, three invariants, decisions |
| [tx/](tx/) | The Rust crate: transaction layer, resolver, persist, mode, gate, journal, variance |
| [build-floor.sh](build-floor.sh) | Rebuilds the floor image from nothing |
| [install.sh](install.sh) | One-command installer: floor + CLI + model + wizard |
| [INSTALL.md](INSTALL.md) | Install and bare-metal USB instructions |
| [PERSONA.md](PERSONA.md) | The Marta Dworak covenant persona for the model |

## Build the floor

Inside WSL2 Debian (or any Debian 13 with root):

```bash
bash build-floor.sh
```

Produces `/opt/marta/floor.raw` and boots it in QEMU. The floor reaches
`multi-user.target` with a passwordless recovery shell on ttyS0, and boots
with no model present (invariant I2).

## Build and test the crate

```bash
cd tx
cargo test          # 19 tests
cargo run --bin harness   # no-model transaction harness, 9 checks
cargo run --bin daemon    # live: utterance -> transaction -> journal
```

The daemon needs a local `ollama` serving `qwen2.5:7b-instruct-q4_K_M`.

## The marta CLI

```bash
cargo build --release --bin marta
./target/release/marta help     # all subcommands
./target/release/marta mode     # show/set mode tier
./target/release/marta revert   # undo last transaction
./target/release/marta log      # journal tail
./target/release/marta upgrade  # apply new floor image, keep previous
./target/release/marta why      # explain last decision
```

## The three invariants

- **I1** — the model produces intent, never effect. Only the transaction layer touches the machine.
- **I2** — every state is reachable without the model.
- **I3** — the journal is the truth; if it disagrees with the system, the system reverts.
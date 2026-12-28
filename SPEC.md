# Marta Dworak — a language-first operating system

**Status:** built. Floor boots, transaction layer runs, CLI ships, ISO wraps.
**Base:** Debian GNU/Linux. **Model:** local weights only (qwen2.5:7b). **Target:** x86-64, ARM64, RISC-V.
**Persona:** the model speaks as Marta Dworak — see [PERSONA.md](PERSONA.md).
**Modes:** full and reduced vocabulary tiers — see [tx/src/mode.rs](tx/src/mode.rs).
**Install:** [install.sh](install.sh); bootable ISO via [build-iso.sh](build-iso.sh).

---

## 0. The claim

An operating system is a machine for answering *what do you want, and make it so*. Every
conventional OS answers it through a surface it inherited rather than chose: the shell, the
file browser, the window, the menu. Those surfaces are not neutral. They force every intent
through a shape designed for a human hand and a human eye.

Marta Dworak removes the command surface. The core interface is language. You say what you want;
the system resolves it against a model of the machine and acts. There is no shell language to
learn. The shipped personal build presents this through a minimal full-screen GTK4 shell on KDE
Plasma Wayland (SDDM autologin), with Plasma/System Settings underneath for customization and the
serial/ttyS0 text console for recovery; the graphical client is only a thin front-end over the
daemon socket. There is a kernel, a deterministic floor, a model, and a transaction layer.

This is not "Linux with a chatbot bolted on." The difference is structural: in Marta Dworak the
language surface is *load-bearing*. Remove it and there is no OS left, only a kernel.

---

## 1. The four layers

```mermaid
graph TD
  U[Intent — natural language, any language] --> M
  M[Model — local LLM, the resolver] --> T
  T[Transaction layer — intent becomes a signed, atomic diff] --> F
  F[Floor — Debian base, real init, boots with the model dead] --> H[Hardware — x86-64, ARM64, RISC-V]
  T -.rollback.-> F
  M -.reads.-> J[Journal — log and policy, append-only]
  J -.constrains.-> M
```

### 1.1 The Floor

Real Debian. Real systemd or a minimal equivalent. It boots, mounts, and reaches a usable
state **with the model powered off**. The floor is the answer to the only question that kills
this design: *what happens when the LLM is wrong, slow, or absent?*

The floor provides:

- a boot chain that does not consult the model,
- a recovery shell reachable by a physical key, no password, no network,
- a watchdog that reverts to the last known-good transaction if the system fails to declare
  itself healthy within a bounded window,
- the transaction layer itself, running as a normal supervised service.

The floor is deliberately boring. All novelty lives above it.

### 1.2 The Model

Local weights. No cloud round trip is permitted for control decisions; the network may be used
for retrieval, never for authority. Consequences accepted up front:

- the hardware floor is a GPU or NPU, not a CPU. A Marta Dworak machine without an accelerator runs
  a reduced model and a reduced vocabulary, and says so.
- latency is bounded by the local model, so the system must be designed for *speculative*
  resolution — act on the cheap reading, confirm or undo — rather than for perfect first-pass
  accuracy.
- privacy is structural, not a policy. Nothing leaves the box unless you send it.

The model's job is narrow and stated as an invariant: **it produces intent, never effect.** It
never writes a file, spawns a process, or edits a config. It emits a structured proposal. The
transaction layer is the only thing that touches the machine.

### 1.3 The Transaction Layer

The heart of the system. Every change is:

```
Transaction := { intent, preconditions, diff, rollback, cost, provenance }
```

- **intent** — the human-readable reason, in the user's own words.
- **preconditions** — assertions that must hold or the transaction is refused, not retried.
- **diff** — the change, expressed as a pure function over system state.
- **rollback** — the inverse, always present, always tested by construction.
- **cost** — declared before application when irreversible.
- **provenance** — which utterance produced it, which model, which journal entry.

Transactions are atomic, ordered, and reversible. The system is therefore not "an AI that
sometimes breaks things" but "a state machine that an AI proposes transitions for." That is the
whole trick, and everything else is detail.

### 1.4 The Journal

Append-only. It is simultaneously the log of what happened and the policy of what may happen.
Each entry carries the utterance, the resolved intent, the transaction, the outcome, and the
model's stated confidence. The journal is the model's only persistent memory, and it is read
back into context on every resolution — which means the system's behavior is a function of its
history, not just its weights.

---

## 2. What replaces the shell

The shell is a language for *paths and processes*. Marta Dworak needs a language for *intent and
state*. Four constructs cover nearly everything:

| Construct | Replaces | Example utterance |
|---|---|---|
| **Resolve** | `find`, `grep`, `which` | "the log where nginx complained about the cert" |
| **Bind** | `export`, env, config | "from now on, builds go to the fast disk" |
| **Assert** | `systemctl`, cron, units | "if the backup fails, tell me and stop the job" |
| **Transact** | everything else | "move my photos off the laptop, keep originals" |

`Resolve` is the load-bearing one. Conventional systems make you know the name; Marta Dworak makes
you know the *description* and finds the name. This is where the model earns its place, and it
is the only construct that genuinely cannot be done by a shell.

`Bind` and `Assert` are persistent: they outlive the session and are re-applied at boot from
the journal. `Transact` is the only one that mutates, and it is the only one that can be
irreversible, so it is the only one that requires a cost declaration.

---

## 3. The three invariants

Everything else in this spec is negotiable. These three are not.

**I1 — The model has no write access.** Not by convention, not by sandbox policy, but
structurally: the model's output is data, and only the transaction layer interprets it. A
hallucinating model produces a bad proposal, which is refused or rolled back. It cannot produce
a bad state.

**I2 — Every state is reachable without the model.** Any transaction can be applied, listed,
and reverted from the recovery shell. The AI is an optimizer of the interface, never a
dependency of the machine.

**I3 — The journal is the truth.** If the journal and the running system disagree, the system
is wrong and reverts. Not the other way round.

---

## 4. Failure model

| Failure | Behavior |
|---|---|
| Model absent / crashed | Floor serves; recovery shell; queued intents replay on return |
| Model wrong | Transaction refused at precondition, or rolled back; journal records it |
| Model ambiguous | One sharp question, then the most probable reading, labeled as the system's |
| Transaction half-applied | Atomicity or rollback; never a partial state |
| Boot with bad journal | Last known-good transaction wins; watchdog enforces |
| Irreversible act | Cost declared in one line before application; never a petition |

The design accepts that the model will be wrong often. It is built so that being wrong is
cheap, visible, and reversible — not so that it is rare.

---

## 5. Hardware

One image, three architectures, one reduced-vocabulary mode.

- **x86-64** — full model, full vocabulary.
- **ARM64** — full model on 8GB+; reduced vocabulary below.
- **RISC-V** — reduced model, reduced vocabulary, no speculative resolution.

"Reduced vocabulary" is a real, named mode, not a degradation: fewer constructs, no
speculative transactions, explicit confirmation on anything irreversible. The system announces
which mode it is in at boot, because a user who does not know the vocabulary has no way to
know what the machine can do.

---

## 6. Decisions (amended 2026-12-28)

1. **Init system** — systemd. Decided: boring, proven, already boots the floor.
2. **Model size and family** — qwen2.5:7b-instruct-q4_K_M, local, WSL. Reduced mode for weak
   hardware (§5).
3. **Concurrency** — **serialize**. One transaction at a time. Safe beats fast; a conflict
   rule is not written until merging is demanded.
4. **Multi-user** — **one journal per person**. The journal is the policy, and policy is
   personal; a shared journal would make one person's bind another's law.
5. **Determinism of resolution** — **feature**. The same utterance may resolve differently
   twice; the journal records the variance rather than pinning it. The transaction layer's
   contract therefore admits nondeterministic proposals, and I3 (journal outranks system) is
   what keeps that safe.

---

## 7. Build order

Smallest complete version first, each step bootable:

1. **Floor** — Debian image, recovery shell, watchdog. Boots with no model.
2. **Transaction layer** — apply, list, revert. Tested without any model at all.
3. **Journal** — append, replay, revert-to-known-good.
4. **Resolver** — local model, emits proposals only. Still no writes.
5. **Resolve construct** — the first real capability, read-only, therefore safe.
6. **Bind and Assert** — persistence, re-applied at boot.
7. **Transact** — the first mutating construct, and the first cost declaration.
8. **Vocabulary modes** — reduced mode for weak hardware.

Steps 1–3 contain no AI. They must be correct before step 4 exists, because a transaction
layer that is wrong is worse than no AI at all.

---

## 8. The one-line test

Marta Dworak is working when: a person who has never read a man page, never typed a command, and
never seen a file manager can run a machine — and when that machine is still correct with the
model switched off.
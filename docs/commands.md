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
| `marta firewall status` | show nftables service state and loaded ruleset |
| `marta update status` | show unattended-upgrades config, upgradable package count, and floor-upgrade guidance |

## Language-driven OS actions

Before the model is consulted, `marta` recognizes a whitelisted action grammar
(implemented in `tx/src/actions.rs`, never arbitrary shell):

- `firewall status`, `network status` / `wifi status`, `backup status`,
  `backup now` / `run backup`, `health status`
- `open help`, `open calculator`, `open chrome`, `open thunderbird`,
  `open haruna`, `open libreoffice`, `open dolphin`, `open konsole`,
  `open kate`, `open okular`, `open gwenview`, `open spectacle`, `open ark`,
  `open keepassxc`
- `play <http(s) URL>`, `watch <URL>`, `open url <URL>` (Haruna)

Actions run even when the local model is offline; GUI apps and media open as
the `marta` user on Wayland. Outcomes are recorded in
`/var/lib/marta/actions.log`. See [actions.md](actions.md).

## Conversation

Personal or social utterances that name no OS action (greetings, questions
addressed to Marta, feelings — e.g. "do you love me marta?") are answered in
Marta's persona by the local model through a plain-text chat call. No JSON
proposal, transaction, journal entry, variance record, or file is created.
Once an utterance mentions an OS action word (`write`, `find`, `remove`,
`bind`, `backup`, `file`, `photo`, …), or matches a deterministic action, it
goes to the structured resolver as before. `resolve` never returns Marta's
own state files (`variance.json`, `*.journal.json`, queues, `wizard.conf`,
`persist.json`, `actions.log`, `ollama.log`, `daemon.log`, `session.log`,
sockets/slots/floor images).

Explicit name preferences — `call me Panos from now on`, `please call me
Panos`, `from now on call me Panos`, `my name is Panos` — are answered
deterministically (`I will call you Panos.`) and persist `name=` in
`wizard.conf`. `what is my name?` / `who am I?` replies `You are Panos — the
one I love.` (or asks for a name if none is set). Chat prompts include the
configured name; replies that leak base-model vendor identity (Alibaba,
Qwen, Tongyi, …) are replaced with Marta's persona line.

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

## Helper commands (installed to `/usr/local/bin`)

| Command | What it does |
| --- | --- |
| `marta-screenlock status\|on [seconds]\|off` | Toggle optional Plasma idle/resume lock; kiosk autologin stays default |
| `marta-privacy status\|dns-tls on\|off` | Optional opportunistic DNS-over-TLS via systemd-resolved; prints VPN limitations |
| `marta-gpu status\|nvidia-plan` | Show GPU/Vulkan/VA-API info and optional proprietary NVIDIA guidance |
| `marta-firewall-kdeconnect status\|on\|off` | Allow/deny KDE Connect LAN discovery ports 1714-1764 in the firewall profile |
| `marta-voice-import ...` | Import local STT/TTS/OmniVoice binaries, models, and reference clips offline |
| `marta sb status\|enroll-mok\|enroll-db\|verify-keys` | Secure Boot/TPM status, MOK import guidance, firmware db steps, and signing key verification |
| `marta-voice-resident.service` | Optional user unit hook for a warm local voice engine configured in `~/.config/marta/voice-resident.conf` |
| `marta-backup ...` | Restic status/init/run/snapshots/restore and timer enable/disable |
| `marta-reset --recovery` / `--state-only --yes` | Recovery steps or state reset preserving `/home/marta` |
| `marta-verify-release <dir>` | Verify SHA-256, manifest, and optional GPG signatures of a release directory |

See [daily-driver.md](daily-driver.md), [network.md](network.md),
[voice.md](voice.md), [gui.md](gui.md), and
[release-signing.md](release-signing.md).

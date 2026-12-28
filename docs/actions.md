# Language-driven OS actions

Marta recognizes a deterministic, whitelisted set of OS actions before the
language model runs. Actions are parsed in `tx/src/actions.rs` — never as
arbitrary shell — and are executed by `marta-daemon` as the dedicated `marta`
desktop user where a GUI/application is involved.

| Say / type | Effect |
| --- | --- |
| `firewall status` | `systemctl is-active nftables` + `nft list ruleset` |
| `network status` / `wifi status` | `nmcli` state and device list |
| `backup status` | `marta-backup status` |
| `backup now` / `run backup` | `marta-backup run` (restic snapshot) |
| `health status` | `marta-doctor` report |
| `open help` / `launch help` | offline Marta Help hub |
| `open calculator` (or chrome, thunderbird, haruna, libreoffice, dolphin, konsole, kate, okular, gwenview, spectacle, ark, keepassxc) | launch whitelisted app as `marta` on the Wayland session |
| `play https://...` / `watch <url>` / `open url <url>` | open http/https URL in Haruna |

Safety properties:

- Only http/https URLs without whitespace, quotes, or control characters are
  accepted for `PlayUrl`.
- Applications come from a fixed binary map; unknown requests are refused by
  the parser and fall through to the model path, which cannot execute shell.
- Status queries and backup/health actions are read-only or non-destructive;
  backup runs through the configured restic repository.
- Each action result is appended to `/var/lib/marta/actions.log` with Unix
  timestamp, person, action variant, and outcome (owner-only permissions).

Examples:

```bash
echo "firewall status" | marta
echo "network status" | marta
echo "open calculator" | marta
echo "play https://www.youtube.com/watch?v=..." | marta
```

See `docs/commands.md` for the full CLI reference.

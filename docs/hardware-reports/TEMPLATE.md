# Hardware validation report — YYYY-MM-DD

- **Machine:** vendor/model (redact serial)
- **CPU / RAM:**
- **Firmware:** BIOS or UEFI version, Secure Boot state
- **Storage:** controller and disk model
- **GPU:** vendor/model, driver, Vulkan/CUDA status
- **Image:** USB/ISO version or commit tested
- **Boot mode tested:** BIOS / UEFI

## Checklist results

| Step | Result | Notes |
| --- | --- | --- |
| Boot to installer / language console | | |
| Install to internal disk | | |
| Reboot into installed floor | | |
| SDDM autologin → Plasma Wayland → Marta GUI, and ttyS0 passwordless recovery login | | |
| `marta-doctor` (0 fail) | | |
| Model resolution writes/reads a file | | |
| Queue while model stopped, replay on restart | | |
| Reboot persistence of mode/bind/journal | | |
| GPU acceleration (if present) | | |

## Captured data (redacted)

```text
uname -a:
lsblk:
lspci -nn:
marta-doctor:
```

## Failures / workarounds / follow-ups

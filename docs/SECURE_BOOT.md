# Secure Boot signing

**Default (`MARTA_SB_MODE=auto`, automatic Secure Boot):** the floor, installer
ISO, and USB image use the **Debian signed boot chain** that firmware already
trusts out of the box: the Microsoft-signed Debian **shim**
(`/usr/lib/shim/shimx64.efi.signed`), Debian-signed **GRUB**
(`/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed`), and the Debian-signed
**kernel** (`linux-image-amd64`). The ESP carries `EFI/BOOT/BOOTX64.EFI`
(shim), `EFI/BOOT/grubx64.efi` (signed GRUB), and `EFI/debian/grub.cfg` (plus
`vmlinuz`/`initrd-inst.img` for installers). **No MOK/db enrollment is needed**
on a PC with factory Microsoft Secure Boot keys, so Secure Boot can stay ON
permanently (including while booting Windows).

Validated in QEMU/OVMF with only the default Microsoft keys (`OVMF_VARS_4M.ms.fd`
+ `--sb`, no custom certs): signed floor boots to the login prompt with
`EFI stub: UEFI Secure Boot is enabled` and kernel lockdown; installer ISO and
USB image boot the installer kernel/initrd under Secure Boot.

Optional custom-key modes remain available with `MARTA_SB_MODE`:

- **`uki`** - custom-key signed Unified Kernel Image (kernel+initrd+cmdline in
  one PE) as `EFI/BOOT/BOOTX64.EFI`; firmware must trust the `db` certificate
  (`/opt/marta/sb/db.crt`). BIOS boot is unchanged GRUB.
- **`shim`** - Microsoft-signed shim as `BOOTX64.EFI`; the second stage is a
  MOK-signed UKI (stock Debian shim probes `fbx64.efi`/`grubx64.efi` in
  `EFI/BOOT`), with `mmx64.efi` for MOK management. Enroll the MOK certificate
  (`/opt/marta/sb/mok.der`) via `mokutil --import` or firmware MOK management.
- **`both`** - shim/MOK is the default UEFI path, and the db-signed UKI is also
  shipped at `EFI/marta/marta-db.efi` for firmware that trusts only the custom
  db key.
- **`off`** - unsigned development image (requires Secure Boot off).

## Build images

Auto Secure Boot is the default (needs host packages `shim-signed` and
`grub-efi-amd64-signed`; `build-floor.sh` installs them if missing):

```bash
./build-floor.sh
./build-iso.sh
./build-usb.sh
```

Custom-key signed modes:

```bash
scripts/sb-keys.sh                 # creates /opt/marta/sb/{db,mok}.{key,crt,der}
MARTA_SB_MODE=both ./build-floor.sh
MARTA_SB_MODE=both ./build-iso.sh
MARTA_SB_MODE=both ./build-usb.sh
```

Keys live outside the repo (`/opt/marta/sb`, mode 0700, private keys 0600).
Use `MARTA_SB_DIR` / `MARTA_SB_KEY` / `MARTA_SB_CERT` / `MARTA_MOK_KEY` /
`MARTA_MOK_CERT` for another key location.

## Enrollment

- **MOK path (stock Secure Boot):** run `mokutil --import /opt/marta/sb/mok.der`
  from a trusted Linux environment, reboot, enroll in MokManager. Firmware must
  trust the Microsoft-signed shim (default firmware db normally does).
- **Custom db / UKI path:** enroll `db.der` (and PK/KEK/db) in firmware setup,
  or pre-enroll in QEMU vars with `virt-fw-vars`.

## QEMU verification

Secure Boot OVMF needs SMM: use `OVMF_CODE_4M.secboot.fd` with
`-machine q35,smm=on -global driver=cfi.pflash01,property=secure,value=on`.

```bash
virt-fw-vars -i /usr/share/OVMF/OVMF_VARS_4M.ms.fd -o /tmp/sb-vars.fd \
  --add-db 11111111-2222-3333-4444-555555555555 /opt/marta/sb/mok.crt \
  --add-mok 11111111-2222-3333-4444-555555555555 /opt/marta/sb/mok.crt \
  --sb
qemu-system-x86_64 -enable-kvm -cpu host -machine q35,smm=on \
  -global driver=cfi.pflash01,property=secure,value=on -m 2G -smp 4 -nographic \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd \
  -drive if=pflash,format=raw,file=/tmp/sb-vars.fd \
  -cdrom /opt/marta/marta.iso
```

Verified in QEMU: custom-key UKI installer ISO and floor boot; shim/MOK
installer ISO and floor boot; both show `EFI stub: UEFI Secure Boot is enabled`
and `Kernel is locked down from EFI Secure Boot`. Physical hardware validation
still needs a real machine (Secure Boot off remains the fallback requirement
for unsigned images).

## Enrollment helper: `marta sb` / `marta-sb`

```bash
marta sb status                 # Secure Boot state, MOK summary, key files, TPM
marta sb verify-keys            # check /opt/marta/sb/{mok,db}.{key,crt,der}
sudo marta sb enroll-mok        # mokutil --import /opt/marta/sb/mok.der
marta sb enroll-db              # print firmware db enrollment steps
```

`enroll-mok` imports the MOK certificate; choose a one-time password, reboot,
and confirm **Enroll MOK** in MokManager while keeping Secure Boot on. On
dual-boot PCs keep the Microsoft keys installed — do not replace PK/KEK/db with
the custom key unless you are using a dedicated test machine, and have your
BitLocker recovery key ready before changing firmware keys or boot order.
Public certificates for the current signed build are staged (public only) in
`dist/secureboot/` (`mok.der` for shim/MOK, `db.crt` for custom-db firmware);
private keys remain in `/opt/marta/sb` on the build host and must be backed up
offline.
`MARTA_SB_KEY_DIR` overrides `/opt/marta/sb`; `MARTA_SB_DRY_RUN=1` makes
`enroll-mok` print the command without changing MOK state. Firmware db/UKI
enrollment and MokManager confirmation are physical operations and remain
tracked as SEC4 until verified on the target PC.
# Secure Boot

The current images ship an **unsigned** GRUB and kernel. On UEFI machines
with Secure Boot enabled, the firmware will reject the bootloader.

## Recommended path for now

1. Enter firmware setup and disable Secure Boot.
2. Boot the ISO/USB, install, and verify `marta-doctor` reports
   `PASS  secure-boot: Secure Boot is off (expected for unsigned GRUB)`.
3. Record the firmware setting in your hardware report.

If you re-enable Secure Boot later, the installed system will not boot until
you either disable it again or sign the boot chain.

## Signing your own local build (advanced)

You can sign GRUB and the kernel with your own keys and enroll them via MOK:

1. Generate a Machine Owner Key and enroll it with `mokutil --import` from a
   trusted Linux environment.
2. Sign `grubx64.efi`, `shimx64.efi` (if using shim), and `vmlinuz` with
   `sbsign`/`sign-file` using that key.
3. Build the ISO/USB with signed binaries and enable shim/MOK verification in
   firmware.
4. Verify `marta-doctor` shows Secure Boot on and the system still boots.

This is not automated yet (roadmap item 1.7 follow-up). Never disable
verification in firmware as a shortcut; use your own enrolled key.

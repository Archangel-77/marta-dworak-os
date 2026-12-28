#!/usr/bin/env bash
# Shared Secure Boot helpers for build-floor.sh, build-iso.sh, build-usb.sh.
# Modes: auto (default: Debian Microsoft-signed shim + Debian-signed GRUB +
# Debian-signed kernel; boots with factory Microsoft keys, no enrollment),
# off (unsigned), uki (custom-key signed UKI), shim (shim+MOK),
# both (shim default + db-signed UKI present for custom-key firmware).

sb_dir() { echo "${MARTA_SB_DIR:-/opt/marta/sb}"; }
sb_db_key() { echo "${MARTA_SB_KEY:-$(sb_dir)/db.key}"; }
sb_db_cert() { echo "${MARTA_SB_CERT:-$(sb_dir)/db.crt}"; }
sb_mok_key() { echo "${MARTA_MOK_KEY:-$(sb_dir)/mok.key}"; }
sb_mok_cert() { echo "${MARTA_MOK_CERT:-$(sb_dir)/mok.crt}"; }
sb_mode() { echo "${MARTA_SB_MODE:-auto}"; }

sb_debian_files_ok() {
  [ -s /usr/lib/shim/shimx64.efi.signed ] && [ -s /usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed ]
}

# Prepare Debian-signed auto Secure Boot EFI tree for an installer image.
# sb_prepare_debian_efi <destdir> <vmlinuz> <installer-initrd> <cmdline>
sb_prepare_debian_efi() {
  local dest=$1 vmlinuz=$2 initrd=$3 cmdline=$4
  sb_debian_files_ok || {
    echo "missing Debian signed shim/GRUB; install shim-signed grub-efi-amd64-signed" >&2; return 1;
  }
  mkdir -p "$dest/EFI/BOOT" "$dest/EFI/debian"
  cp /usr/lib/shim/shimx64.efi.signed "$dest/EFI/BOOT/BOOTX64.EFI"
  cp /usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed "$dest/EFI/BOOT/grubx64.efi"
  cp "$vmlinuz" "$dest/EFI/debian/vmlinuz"
  cp "$initrd" "$dest/EFI/debian/initrd-inst.img"
  cat > "$dest/EFI/debian/grub.cfg" <<EOF
set timeout=5
set default=0
menuentry "Marta Dworak — guided install to disk (erases selected disk)" {
  linux /EFI/debian/vmlinuz $cmdline
  initrd /EFI/debian/initrd-inst.img
}
EOF
}

sb_require() {
  local mode
  mode=$(sb_mode)
  case "$mode" in off|auto) return 0 ;; uki|shim|both) ;; *) echo "MARTA_SB_MODE must be auto|off|uki|shim|both" >&2; return 1 ;; esac
  command -v sbsign >/dev/null || { echo "missing sbsign (install sbsigntool)" >&2; return 1; }
  command -v sbverify >/dev/null || { echo "missing sbverify (install sbsigntool)" >&2; return 1; }
  command -v ukify >/dev/null || { echo "missing ukify (install systemd-ukify)" >&2; return 1; }
  [ -f "$(sb_db_key)" ] && [ -f "$(sb_db_cert)" ] || {
    echo "missing db key/cert $(sb_db_key) $(sb_db_cert); run scripts/sb-keys.sh" >&2; return 1;
  }
  if [ "$mode" = "shim" ] || [ "$mode" = "both" ]; then
    [ -f "$(sb_mok_key)" ] && [ -f "$(sb_mok_cert)" ] || {
      echo "missing MOK key/cert; run scripts/sb-keys.sh" >&2; return 1;
    }
    [ -f /usr/lib/shim/shimx64.efi.signed ] || {
      echo "missing /usr/lib/shim/shimx64.efi.signed (install shim-signed)" >&2; return 1;
    }
  fi
}

sb_uki() {
  local vmlinuz=$1 initrd=$2 cmdline=$3 key=$4 cert=$5 out=$6
  mkdir -p "$(dirname "$out")"
  ukify build --linux="$vmlinuz" --initrd="$initrd" --cmdline="$cmdline" \
    --output="$out" --secureboot-private-key="$key" --secureboot-certificate="$cert"
  sbverify --cert "$cert" "$out" >/dev/null
}

sb_sign() {
  local key=$1 cert=$2 in=$3 out=$4
  sbsign --key "$key" --cert "$cert" --output "$out" "$in"
  sbverify --cert "$cert" "$out" >/dev/null
}

# sb_prepare_efi <destdir> <vmlinuz> <initrd> <cmdline> [unsigned-grub-efi]
# Populates destdir/EFI/BOOT and destdir/EFI/marta according to MARTA_SB_MODE.
sb_prepare_efi() {
  local dest=$1 vmlinuz=$2 initrd=$3 cmdline=$4 grub_src=${5:-}
  local mode dbk dbc mokk mokc
  mode=$(sb_mode)
  case "$mode" in off|auto) return 0 ;; esac
  dbk=$(sb_db_key); dbc=$(sb_db_cert); mokk=$(sb_mok_key); mokc=$(sb_mok_cert)
  mkdir -p "$dest/EFI/BOOT" "$dest/EFI/marta"
  if [ "$mode" = "uki" ] || [ "$mode" = "both" ]; then
    sb_uki "$vmlinuz" "$initrd" "$cmdline" "$dbk" "$dbc" "$dest/EFI/marta/marta-db.efi"
  fi
  if [ "$mode" = "shim" ] || [ "$mode" = "both" ]; then
    # Debian's shim build probes \EFI\BOOT\fbx64.efi as its second stage;
    # place a MOK-signed UKI there (and at grubx64.efi for standard shims).
    sb_uki "$vmlinuz" "$initrd" "$cmdline" "$mokk" "$mokc" "$dest/EFI/BOOT/fbx64.efi"
    cp "$dest/EFI/BOOT/fbx64.efi" "$dest/EFI/BOOT/grubx64.efi"
    cp /usr/lib/shim/shimx64.efi.signed "$dest/EFI/BOOT/BOOTX64.EFI"
    if [ -f /usr/lib/shim/mmx64.efi.signed ]; then
      cp /usr/lib/shim/mmx64.efi.signed "$dest/EFI/BOOT/mmx64.efi"
    fi
  fi
  if [ "$mode" = "uki" ]; then
    cp "$dest/EFI/marta/marta-db.efi" "$dest/EFI/BOOT/BOOTX64.EFI"
  fi
}

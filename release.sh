#!/usr/bin/env bash
# Assemble release artifacts and checksums. Run on the Debian/WSL build host.
# usage: ./release.sh [version] [--build]
set -euo pipefail
ROOT=$(cd "$(dirname "$0")" && pwd)
VERSION=${1:-$(git -C "$ROOT" describe --tags --always --dirty 2>/dev/null || date +%Y%m%d)}
BUILD=${2:-}
if [ "$BUILD" = "--build" ]; then
  "$ROOT/build-floor.sh"
  "$ROOT/build-iso.sh"
  "$ROOT/build-usb.sh"
fi

OUT="$ROOT/dist/$VERSION"
mkdir -p "$OUT"
ISO=${MARTA_ISO:-/opt/marta/marta.iso}
USB=${MARTA_USB:-/opt/marta/marta-usb.img}
for pair in "$ISO:marta.iso" "$USB:marta-usb.img"; do
  src=${pair%:*}
  dst=${pair##*:}
  if [ ! -f "$src" ]; then
    echo "release: missing $src — run build-floor.sh, build-iso.sh, build-usb.sh first" >&2
    exit 1
  fi
  cp -f "$src" "$OUT/$dst"
done

cp "$ROOT/CHANGELOG.md" "$OUT/CHANGELOG.md"
(
  cd "$OUT"
  sha256sum marta.iso marta-usb.img > SHA256SUMS
)
if [ -n "${MARTA_GPG_KEY:-}" ] && command -v gpg >/dev/null 2>&1; then
  gpg --batch --yes --local-user "$MARTA_GPG_KEY" --armor --detach-sign "$OUT/SHA256SUMS"
fi

cat > "$OUT/RELEASE_NOTES.md" <<EOF
# Marta Dworak OS $VERSION

Built $(date -u +%Y-%m-%dT%H:%M:%SZ).

Artifacts:
- \`marta.iso\` — hybrid BIOS/UEFI installer ISO
- \`marta-usb.img\` — raw USB image for BIOS/UEFI (write to whole device)
- \`SHA256SUMS\` — verify before flashing: \`sha256sum -c SHA256SUMS\`

See CHANGELOG.md and docs/ for usage, Secure Boot notes, and hardware reports.
EOF

echo "release $VERSION -> $OUT"
ls -lh "$OUT"
cat "$OUT/SHA256SUMS"

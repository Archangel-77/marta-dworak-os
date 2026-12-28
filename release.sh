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

CHANNEL=${MARTA_RELEASE_CHANNEL:-stable}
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
ISO_SHA=$(awk '/marta\.iso$/{print $1}' "$OUT/SHA256SUMS")
USB_SHA=$(awk '/marta-usb\.img$/{print $1}' "$OUT/SHA256SUMS")
BUILT_AT=$(date -u +%Y-%m-%dT%H:%M:%SZ)
cat > "$OUT/manifest.json" <<EOF
{
  "product": "Marta Dworak OS",
  "version": "$VERSION",
  "channel": "$CHANNEL",
  "built": "$BUILT_AT",
  "rollback": "A/B floor slots with watchdog health confirmation",
  "artifacts": {
    "marta.iso": { "sha256": "$ISO_SHA" },
    "marta-usb.img": { "sha256": "$USB_SHA" }
  }
}
EOF
cat > "$OUT/SBOM.json" <<EOF
{
  "bomFormat": "Marta-SBOM/1",
  "product": "Marta Dworak OS",
  "version": "$VERSION",
  "channel": "$CHANNEL",
  "built": "$BUILT_AT",
  "license": "MIT (project code); third-party components under their own licenses",
  "components": [
    { "name": "Marta Dworak OS integration scripts and Rust tx layer", "license": "MIT", "role": "OS core" },
    { "name": "Debian GNU/Linux 13 (trixie) base", "license": "Various free-software licenses", "role": "base system" },
    { "name": "KDE Plasma 6, KWin, SDDM, KDE apps", "license": "GPL-2.0-or-later / LGPL-2.0-or-later", "role": "desktop" },
    { "name": "GTK4 Marta shell", "license": "MIT", "role": "GTK shell" },
    { "name": "Ollama runtime", "license": "MIT", "role": "local model runtime" },
    { "name": "Qwen2.5-0.5B-Instruct model (reduced bundle)", "license": "Apache-2.0", "role": "bundled model" },
    { "name": "Mozilla Thunderbird", "license": "MPL-2.0", "role": "email" },
    { "name": "Google Chrome", "license": "Proprietary (Google Chrome Terms of Service)", "role": "web browser" },
    { "name": "Haruna / mpv / yt-dlp / ffmpeg", "license": "GPL / LGPL / Unlicense / GPL", "role": "media playback" },
    { "name": "LibreOffice", "license": "MPL-2.0 / LGPL-3.0-or-later", "role": "office suite" },
    { "name": "restic", "license": "BSD-2-Clause", "role": "backup" },
    { "name": "power-profiles-daemon, NetworkManager, nftables, restic, fwupd", "license": "GPL-2.0-or-later / LGPL / BSD", "role": "system services" },
    { "name": "OmniVoice and Wilga reference clip (optional, not bundled)", "license": "Apache-2.0 / CC BY-NC 4.0", "role": "optional voice" }
  ]
}
EOF
cat > "$OUT/THIRD_PARTY.md" <<EOF
# Third-party components and licenses — Marta Dworak OS $VERSION

This release includes Debian GNU/Linux 13 (trixie) packages plus the
components listed in [SBOM.json](SBOM.json). Each component remains under its
own license; Marta Dworak's original scripts, integration code, and Rust
transaction layer are MIT-licensed.

Notable components:
- KDE Plasma 6 / KWin / KDE apps — GPL/LGPL
- GTK4 shell — MIT (this repository)
- Ollama — MIT; bundled Qwen2.5-0.5B-Instruct model — Apache-2.0
- Thunderbird — MPL-2.0; Google Chrome — proprietary Google terms
- Haruna, mpv, ffmpeg, yt-dlp — GPL/LGPL/Unlicense
- LibreOffice — MPL-2.0/LGPL
- restic — BSD-2-Clause
- OmniVoice / Wilga are opt-in and NOT bundled; see docs/voice.md for their
  non-commercial licensing (Apache-2.0 / CC BY-NC 4.0).

Full Debian package license texts are under /usr/share/doc/<package>/copyright
on the installed system.
EOF
if [ -n "${MARTA_GPG_KEY:-}" ] && command -v gpg >/dev/null 2>&1; then
  for f in "$OUT/SHA256SUMS" "$OUT/manifest.json" "$OUT/SBOM.json" "$OUT/marta.iso" "$OUT/marta-usb.img"; do
    gpg --batch --yes --local-user "$MARTA_GPG_KEY" --armor --detach-sign "$f"
  done
else
  echo "release: MARTA_GPG_KEY not set — artifacts are checksummed but unsigned" >&2
fi

cat > "$OUT/RELEASE_NOTES.md" <<EOF
# Marta Dworak OS $VERSION

Built $(date -u +%Y-%m-%dT%H:%M:%SZ).

Artifacts:
- \`marta.iso\` — hybrid BIOS/UEFI installer ISO
- \`marta-usb.img\` — raw USB image for BIOS/UEFI (write to whole device)
- \`SHA256SUMS\` — verify before flashing: \`sha256sum -c SHA256SUMS\`
- \`manifest.json\` — version, channel (\`$CHANNEL\`), rollback policy, artifact hashes
- \`SBOM.json\` / \`THIRD_PARTY.md\` — component/license inventory
- optional \`*.asc\` — GPG detached signatures for checksums, manifest, SBOM,
  and images when built with \`MARTA_GPG_KEY\`

Verify a release directory with \`marta-verify-release <dir>\`.

Update channels: set \`MARTA_RELEASE_CHANNEL=stable|beta|nightly\` when releasing;
the same A/B slot rollback applies on every channel. Offline import: verify
the release directory, copy it to the target, then run \`marta upgrade <iso>\`.

See CHANGELOG.md and docs/ for usage, Secure Boot notes, and hardware reports.
EOF

echo "release $VERSION -> $OUT"
ls -lh "$OUT"
cat "$OUT/SHA256SUMS"

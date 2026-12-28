#!/bin/sh
# Fetch the synthetic Wilga "marta" Polish reference clip for OmniVoice cross-lingual cloning.
# Source: https://huggingface.co/lion-ai/wilga (CC BY-NC 4.0, synthetic voice; no real person).
set -eu

DEST=${1:-/usr/local/share/marta/voice/pl-reference.wav}
URL=${MARTA_OMNIVOICE_REF_URL:-https://huggingface.co/lion-ai/wilga/resolve/main/samples/pl/marta.wav}
REF_TEXT="Dzień dobry! Nazywam się Wilga. Spotkanie przeniesiono na 14:30, więc mamy jeszcze ok. 45 minut."

mkdir -p "$(dirname "$DEST")"
tmp=$(mktemp "${DEST}.XXXXXX") || exit 1
trap 'rm -f "$tmp"' EXIT

if command -v curl >/dev/null 2>&1; then
  curl -fsSL --max-time 120 "$URL" -o "$tmp"
elif command -v wget >/dev/null 2>&1; then
  wget -q -T 120 -O "$tmp" "$URL"
else
  echo "fetch-omni-reference: need curl or wget" >&2
  exit 1
fi

size=$(wc -c < "$tmp" | tr -d ' ')
[ "$size" -gt 1000 ] || { echo "fetch-omni-reference: download too small ($size bytes)" >&2; exit 1; }
[ "$(dd if="$tmp" bs=4 count=1 2>/dev/null)" = "RIFF" ] || { echo "fetch-omni-reference: not a WAV file" >&2; exit 1; }

mv "$tmp" "$DEST"
chmod 644 "$DEST"
trap - EXIT
cat > "$(dirname "$DEST")/NOTICE-wilga-marta.txt" <<'EOF'
Wilga "marta" Polish reference voice
Source: https://huggingface.co/lion-ai/wilga (samples/pl/marta.wav)
License: CC BY-NC 4.0
Synthetic voice designed from a text description; it does not belong to any real person.
Reference text:
Dzień dobry! Nazywam się Wilga. Spotkanie przeniesiono na 14:30, więc mamy jeszcze ok. 45 minut.
Used as a Polish-language reference for OmniVoice cross-lingual English synthesis.
EOF
echo "reference: $DEST"
echo "text: $REF_TEXT"

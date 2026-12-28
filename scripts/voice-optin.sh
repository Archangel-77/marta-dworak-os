#!/usr/bin/env bash
# Optional local push-to-talk voice layer. Not installed by default; text stays canonical.
# Requires local arecord + whisper-cli (+ piper or espeak-ng) and on-box models.
set -u
STT=${MARTA_STT_MODEL:-}
TTS=${MARTA_TTS_MODEL:-}
if ! command -v arecord >/dev/null 2>&1; then
  echo "voice: missing arecord (install alsa-utils) — use text marta instead" >&2
  exit 1
fi
if ! command -v whisper-cli >/dev/null 2>&1; then
  echo "voice: missing whisper-cli (build/install whisper.cpp locally) — text mode remains canonical" >&2
  exit 1
fi
if [ -z "$STT" ] || [ ! -f "$STT" ]; then
  echo "voice: set MARTA_STT_MODEL to a local whisper ggml model" >&2
  exit 1
fi
SPEAK=0
if command -v piper >/dev/null 2>&1 && [ -n "$TTS" ] && [ -f "$TTS" ]; then
  SPEAK=1
elif command -v espeak-ng >/dev/null 2>&1; then
  SPEAK=2
fi
TMP=$(mktemp -d "${TMPDIR:-/tmp}/marta-voice.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
echo "Marta voice (local only). Enter=record/stop, q=quit. Text stays canonical."
while true; do
  printf "voice> "
  IFS= read -r key || break
  [ "$key" = "q" ] && break
  WAV="$TMP/utt.wav"
  echo "recording..."
  if ! arecord -q -f S16_LE -r 16000 -c 1 -t 30 "$WAV"; then
    echo "voice: recorder failed (check microphone permissions)" >&2
    continue
  fi
  TXT="$TMP/utt.txt"
  if ! whisper-cli -m "$STT" -f "$WAV" -otxt -of "${TXT%.txt}" >/dev/null 2>&1; then
    echo "voice: local transcription failed" >&2
    continue
  fi
  UTTERANCE=$(cat "$TXT" 2>/dev/null | tr '\n' ' ')
  [ -z "$UTTERANCE" ] && { echo "voice: no speech recognized"; continue; }
  echo "you: $UTTERANCE"
  REPLY=$(printf '%s\n' "$UTTERANCE" | marta 2>/dev/null | tail -n 1)
  echo "marta: $REPLY"
  if [ "$SPEAK" = "1" ]; then
    printf '%s\n' "$REPLY" | piper --model "$TTS" --output_file "$TMP/reply.wav" >/dev/null 2>&1 \
      && aplay -q "$TMP/reply.wav" 2>/dev/null || true
  elif [ "$SPEAK" = "2" ]; then
    espeak-ng "$REPLY" 2>/dev/null || true
  fi
done

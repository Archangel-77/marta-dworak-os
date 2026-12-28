# Optional local voice layer

Voice is **opt-in and never part of the default image**. Text remains the
canonical interface: every spoken utterance is passed through `marta` (the
same text loop/daemon IPC) and every reply is read back from its text output.
Audio never leaves the machine.

## Voice profile

Marta's voice is soft, warm, unhurried, and gentle. She speaks English with a
Polish accent. Preserve that character when choosing or training a local voice
model: prefer a quiet, steady delivery over a loud or fast one. Using her
actual timbre/accent requires recordings she has consented to use and a local
voice model; generic TTS can sound soft but should not claim to be her exact
voice.

## Requirements (install only if you want voice)

On the target Debian floor, install local STT/TTS tools and on-box models from
your offline package/model bundle:

- push-to-talk recorder: `arecord` (alsa-utils) or `parecord` (pulseaudio-utils)
- local STT: `whisper-cli` (whisper.cpp) with a local `ggml-*.bin` model
- local TTS: `piper` with a local `.onnx` voice, or `espeak-ng` as fallback

No cloud API keys or remote endpoints are supported or configured.

## Usage

Copy [scripts/voice-optin.sh](../scripts/voice-optin.sh) to the machine (or run
it from a checkout) and point it at local models:

```bash
MARTA_STT_MODEL=/path/to/ggml-base.en.bin \
MARTA_TTS_MODEL=/path/to/en_US-amy-medium.onnx \
scripts/voice-optin.sh
```

Hold Enter to record, press Enter again to stop; the transcript is printed and
sent to `marta`, and the reply is spoken with `piper` or `espeak-ng`. Press
`q` to exit. Microphone access is simply the permissions of the invoking user
(no background daemon or always-on listening).

## Privacy

- Local binaries/models only; no network calls in the script.
- Temporary audio lives in a private `mktemp -d` directory removed on exit.
- Session text follows the normal transcript rules (`MARTA_TRANSCRIPT=0`
  disables transcript writing; `marta transcript export` with
  `MARTA_REDACT=1` masks emails/IPs).

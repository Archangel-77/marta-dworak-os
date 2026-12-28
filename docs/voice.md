# Optional local voice layer

Voice is **opt-in**: audio packages, STT/TTS binaries, and models are not part
of the default image unless the floor is built with `MARTA_VOICE=1`. Text
remains canonical: every spoken utterance is transcribed locally and then sent
through the normal `marta` daemon/text path, and every spoken reply is read
from the same text output. Audio never leaves the machine.

## Voice profile

Marta's voice is soft, warm, unhurried, and gentle. She speaks English with a
Polish accent. Preserve that character when choosing or training a local voice
model: prefer a quiet, steady delivery over a loud or fast one. Using her
actual timbre/accent requires recordings she has consented to use and a local
voice model; generic TTS can sound soft but should not claim to be her exact
voice.

## How to talk to her with the microphone

The shipped GTK4 shell has a **Mic** button next to **Persona** and **Send**:

1. Click **Mic** — recording starts (label changes to **Stop**).
2. Speak, then click **Stop** — `marta-voice record` ends and a private temporary
   WAV is transcribed locally.
3. The transcript is placed in the entry and sent automatically through the
   existing `marta-daemon` path, so the reply also goes through the journal.
4. If the input came from the microphone, the reply is spoken locally through
   `piper` when a voice model is configured, otherwise through `espeak-ng`
   when available.
5. Errors (no microphone permission, missing model, no speech) appear as a
   normal message in the shell and never block the text interface.

The helper is `/usr/local/bin/marta-voice`:

```bash
marta-voice available
marta-voice record /tmp/utt.wav      # uses arecord/ALSA
marta-voice transcribe /tmp/utt.wav  # local whisper-cli
marta-voice speak "reply text"       # local piper, or espeak-ng fallback
```

### Runtime configuration

`marta-voice` reads `/etc/marta/voice.conf`, then an optional
`~/.config/marta/voice.conf`, then environment overrides:

```ini
MARTA_VOICE_RECORDER=/usr/bin/arecord
MARTA_VOICE_STT=/usr/local/bin/whisper-cli
MARTA_STT_MODEL=/usr/local/share/marta/voice/whisper.bin
MARTA_VOICE_TTS=/usr/local/bin/piper
MARTA_TTS_MODEL=/usr/local/share/marta/voice/voice.onnx
MARTA_VOICE_TTS_FALLBACK=/usr/bin/espeak-ng
```

`MARTA_STT_MODEL` and the STT binary are required for microphone input. TTS is
optional; without a Piper model/engine the helper falls back to `espeak-ng`.
The `marta` user is added to the `audio` group during the graphical build.

## Building voice auto-provisioning

Packages are opt-in at image-build time:

```bash
MARTA_VOICE=1 \
MARTA_WHISPER_BIN=/path/to/static/whisper-cli \
MARTA_STT_MODEL=/path/to/ggml-base.en.bin \
MARTA_PIPER_BIN=/path/to/static/piper \
MARTA_TTS_MODEL=/path/to/en_US-amy-medium.onnx \
./build-floor.sh
```

This installs `alsa-utils` and `espeak-ng`, copies the supplied local binaries
to `/usr/local/bin/{whisper-cli,piper}`, copies models to
`/usr/local/share/marta/voice/` (`voice.onnx.json` is copied beside the Piper
model automatically when present or via `MARTA_TTS_CONFIG`), and writes
`/etc/marta/voice.conf`. The helper itself is always installed; without a
configured STT engine/model the Mic button reports a clear local error.

`whisper-cli` is the whisper.cpp CLI (`-m model -f wav -otxt -of prefix`);
`piper` is the local Piper TTS binary (`--model … --output_file …`). Prefer
static builds or include any required libraries in the image; no cloud API
keys or remote endpoints are supported.

## Terminal-only voice loop

The older terminal loop remains available as [scripts/voice-optin.sh](../scripts/voice-optin.sh):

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

- Local binaries/models only; no network calls from the helper or GUI.
- Temporary audio lives in a private `mktemp -d` directory removed after the
  request; local queue/transcript rules are unchanged.
- Session text follows the normal transcript rules (`MARTA_TRANSCRIPT=0`
  disables transcript writing; `marta transcript export` with
  `MARTA_REDACT=1` masks emails/IPs).
- There is no wake word or always-on listening; recording only starts when the
  user clicks **Mic**.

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

## Polish-accented English: OmniVoice + Wilga reference

For her soft English with a Polish accent, the chosen local TTS path is
[**OmniVoice**](https://huggingface.co/k2-fsa/OmniVoice) cross-lingual voice
cloning. OmniVoice does not list Polish as a direct English-accent design
preset; instead, its documented cross-lingual behavior carries the accent of a
Polish reference clip into English speech.

The reference voice is **Wilga 0.3.0's `marta`** — a small synthetic Polish
voice (warm woman) designed from a text description; it does not belong to any
real person and needs no recording. Fetch its sample clip with:

```bash
scripts/fetch-omni-reference.sh /usr/local/share/marta/voice/pl-reference.wav
```

The default reference text is:

> Dzień dobry! Nazywam się Wilga. Spotkanie przeniesiono na 14:30, więc mamy jeszcze ok. 45 minut.

(`marta-voice` uses that text by default; override `MARTA_OMNIVOICE_REF_TEXT`
if you use a different reference clip.)

`marta-voice speak` tries the configured OmniVoice backend first, then Piper,
then `espeak-ng` fallback. OmniVoice is heavier than Piper (a 0.6B model; CPU or
GPU via PyTorch) and loads on each `omnivoice-infer` invocation, so it is an
optional high-quality local voice rather than a latency-free wake-word daemon.
Install OmniVoice locally following its project instructions (for example in a
local virtual environment), ensure `omnivoice-infer` is available, and point
`/etc/marta/voice.conf` or `~/.config/marta/voice.conf` at it:

```ini
MARTA_OMNIVOICE_BIN=/home/marta/omnivoice/venv/bin/omnivoice-infer
MARTA_OMNIVOICE_MODEL=/home/marta/omnivoice/model
MARTA_OMNIVOICE_REF_AUDIO=/usr/local/share/marta/voice/pl-reference.wav
MARTA_OMNIVOICE_LANGUAGE=English
MARTA_OMNIVOICE_DEVICE=cpu
MARTA_OMNIVOICE_NUM_STEP=16
MARTA_OMNIVOICE_SPEED=0.95
```

`MARTA_OMNIVOICE_MODEL` may be a local model directory or the Hugging Face repo
id `k2-fsa/OmniVoice`; for an offline OS use a local model directory. If
`omnivoice-infer` is not installed or the reference is missing, speech silently
falls back to Piper/`espeak-ng` without breaking the text shell.

**Licensing:** OmniVoice code is Apache-2.0 and its pretrained weights are
CC BY-NC (non-commercial); Wilga is CC BY-NC 4.0. These are suitable for the
personal, non-commercial Marta Dworak OS with attribution, but not for
commercial redistribution. The helper works with generic Piper voices or
`espeak-ng` under their own licenses too.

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

Optional OmniVoice build variables:

- `MARTA_OMNIVOICE_BIN=/path/to/omnivoice-infer` — copy a self-contained
  launcher into `/usr/local/bin/omnivoice-infer` (a local venv is easier to
  install inside the OS and configure in `/etc/marta/voice.conf` afterwards).
- `MARTA_OMNIVOICE_MODEL=/path/to/model-dir` (or repo id) — local model
  directory is copied to `/usr/local/share/marta/voice/omnivoice-model`.
- `MARTA_OMNIVOICE_REF_AUDIO=/path/to/pl-reference.wav` — copied as
  `/usr/local/share/marta/voice/pl-reference.wav`.
- `MARTA_OMNIVOICE_FETCH_REF=1` — download the Wilga `marta` reference clip
  during the build when no local clip is supplied (requires network).
- `MARTA_OMNIVOICE_DEVICE`, `MARTA_OMNIVOICE_NUM_STEP`,
  `MARTA_OMNIVOICE_SPEED` — written to `/etc/marta/voice.conf` when set.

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

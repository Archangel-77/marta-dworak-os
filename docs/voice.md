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
- **Mute / disable:** the shell shows a red **Stop** indicator while recording
  and a persistent **Muted** state toggled by **Mute mic**
  (`~/.config/marta/mic-muted`). To disable voice completely, set
  `MARTA_VOICE_DISABLED=1` or create `~/.config/marta/voice-disabled`;
  `marta-voice` refuses record/transcribe/speak and the shell shows
  **Voice off**. Remove the file or unset the variable to re-enable.

## Offline model/binary import (`marta-voice-import`)

Use `marta-voice-import` to stage local Whisper/Piper/OmniVoice assets without
network access:

```bash
marta-voice-import status
marta-voice-import stt /media/usb/ggml-base.en.bin
marta-voice-import tts /media/usb/en_US-amy-medium.onnx [/media/usb/config.json]
marta-voice-import ref /media/usb/pl-reference.wav
marta-voice-import binary stt /media/usb/whisper-cli
marta-voice-import binary tts /media/usb/piper
marta-voice-import binary omnivoice /path/to/omnivoice-infer
```

Files install under `/usr/local/share/marta/voice` (binaries under
`/usr/local/bin`) and `/etc/marta/voice.conf` is updated. Set
`MARTA_VOICE_SHA256=<64-hex>` to verify the source file before copying.
`MARTA_VOICE_DIR`, `MARTA_VOICE_CONF`, and `MARTA_VOICE_BIN_DIR` override the
targets for testing or per-user staging. `marta-voice-import status` lists
imported files and runs `marta-voice available`.

## Optional resident voice service (VX1)

OmniVoice/Piper/Whisper CLIs load models per invocation. To keep a local voice
engine warm, an **opt-in** user unit is installed but not enabled:

```bash
mkdir -p ~marta/.config/marta
cat > ~marta/.config/marta/voice-resident.conf <<'EOF'
MARTA_VOICE_RESIDENT_CMD=/path/to/local/voice-server --listen unix:/run/user/1000/marta-voice.sock
EOF
systemctl --user enable --now marta-voice-resident.service
```

The unit runs `/usr/local/bin/marta-voice-resident --serve` only when
`~/.config/marta/voice-resident.conf` exists, with a 4 GiB `MemoryMax` guard.
The service pre-spawns `MARTA_VOICE_RESIDENT_CMD` and keeps it warm, listening
on `$XDG_RUNTIME_DIR/marta-voice.sock` (mode 0600; override with
`MARTA_VOICE_SOCKET`). `marta-voice speak|transcribe` tries the resident client
first and falls back to the cold CLI if the service is absent or fails.

Engine-adapter contract (newline-delimited JSON on stdin/stdout):

```json
{"op":"speak","text":"reply text"}
{"op":"transcribe","path":"/tmp/recording.wav"}
{"op":"ping"}
```

The adapter replies with one JSON line per request:
`{"ok":true,"result":"..."}` (for `transcribe`, `result` is the recognized
text; `speak` plays audio) or `{"ok":false,"error":"..."}`. Implement the
adapter as a small local wrapper around your installed OmniVoice/Whisper
libraries so models load once at service start. The service itself never
downloads models and is optional; test it with a mock adapter on a workstation.

Measure memory/latency with
`systemctl --user status marta-voice-resident.service`,
`ps -o rss,vsz,comm -C <engine>`, and `MARTA_BENCH_VOICE=1 scripts/benchmark.sh`;
disable the unit on low-memory machines. Real OmniVoice/VRAM measurement
depends on the optional installed engine.

## Consent-based real-voice workflow (VX4)

Do not clone or train on a real person's voice without their informed,
recorded consent. Recommended local workflow:

1. Obtain explicit written consent covering purpose, storage, and deletion;
   keep the consent record offline with the recordings.
2. Record in a quiet place; store clips encrypted (`marta-backup`/LUKS) and
   exclude them from images, git, and transcripts.
3. Train/convert the local model offline; label the resulting voice clearly
   (for example "Marta-accent local voice") and never present a generic
   synthetic voice as her actual voice.
4. Keep a revocation path: delete recordings/models and rebuild the voice
   profile on request; retain only the license/consent record needed for audit.
5. Check the engine/model licenses (OmniVoice/Wilga are non-commercial) before
   redistribution.

# Graphical interface

Marta Dworak boots by default into a standard KDE Plasma 6 Wayland session,
with SDDM autologin and the full-screen black/red Marta GTK4 shell started on
top. The language core and text recovery remain intact.

## Boot path

1. **SDDM** is the system display manager (`display-manager.service`). Its
   X11 greeter is used for reliability; it autologins the dedicated `marta`
   user (`UID 1000`) into the `plasma.desktop` Wayland session. `Relogin=false`,
   so logging out returns to the styled SDDM greeter instead of looping.
2. **Plasma 6 Wayland** (`plasma-workspace` + `plasma-desktop`, compositor
   KWin Wayland) starts as a normal logind/PAM user session. Plasma provides
   HDR-capable KWin, KScreen, System Settings, panels, shortcuts, and all the
   standard customization tools.
3. **Marta shell autostart** (`~marta/.config/autostart/marta-gui.desktop` →
   `/usr/local/bin/marta-gui-session`) applies the Marta color scheme and
   wallpaper, then launches `gui/marta-gui.c` full-screen. If the GTK app exits
   or crashes, Plasma remains usable; if Plasma exits, SDDM returns.
4. **Recovery:** ttyS0 still runs the stock serial getty and passwordless root
   login. Text-only builds use `marta-console.service` on tty1.

## Components

- **SDDM theme:** `/usr/share/sddm/themes/marta/` — black/red background and
  dedication, built on the tested Debian Maui theme assets. Configured in
  `/etc/sddm.conf.d/10-marta.conf`.
- **Plasma identity:** `/usr/share/color-schemes/MartaRed.colors`,
  `/usr/share/marta/marta-wallpaper.png` (with the quiet Odra river ribbon),
  and `~marta/.config/kdeglobals`. KWallet prompts and screen locking are
  disabled for the kiosk experience. The SDDM theme and GTK4 shell also show
  the river-blue line `For the Odra — because a river is a person too.`; see
  [odra.md](odra.md).
- **GTK4 client:** `gui/marta-gui.c` has the dedication and a chat history/input
  layout. It sends utterances to `marta-daemon` over `/run/marta.sock`, so all
  changes still go through the transaction/journal layer (I1/I3). The
  **Persona** button beside Send opens a scrollable reader for
  `/usr/share/marta/PERSONA.md`; the same text is available from `marta
  persona` and is installed into the image by `build-floor.sh`. The adjacent
  **Mic** button is local push-to-talk: it records via `marta-voice`/`arecord`,
  transcribes with local whisper.cpp, sends the transcript through the same
  daemon path, and optionally speaks the reply; see [voice.md](voice.md).
  Microphone packages/models are opt-in via `MARTA_VOICE=1` at image build.
- **IPC permissions:** the `marta-ipc` group owns the daemon socket (mode
  `0660`); `marta` is a member. The daemon runs as root with
  `Group=marta-ipc`. If the daemon is offline, the GUI queues locally in
  `~/.local/state/marta/queue.jsonl` (0600) and flushes it when the daemon
  returns.

## Customizing

- Open **System Settings** from Plasma (Meta key opens the overview/launcher)
  or run `systemsettings` from a terminal.
- Change global colors with `plasma-apply-colorscheme <Name>` and wallpaper
  with `plasma-apply-wallpaperimage <path>`. Edit
  `/usr/share/color-schemes/MartaRed.colors` for a system-wide change.
- SDDM theme QML lives in `/usr/share/sddm/themes/marta/Main.qml`; the
  autologin user/session/theme is in `/etc/sddm.conf.d/10-marta.conf`.
- Autostart behavior lives in `~marta/.config/autostart/marta-gui.desktop`.
- Display/HDR settings: use System Settings → Display & Monitor or
  `kscreen-doctor -o` / `kscreen-doctor output.<name>.hdr.enable`.

## Build controls

- Default: `MARTA_GUI=plasma`; build host needs `gcc` and `libgtk-4-dev`
  (`pkg-config gtk4`). The floor installs Plasma, KWin, SDDM, KScreen,
  System Settings, Xorg for the SDDM greeter, and GTK4. If the GUI cannot
  compile or Plasma/SDDM are missing, the build falls back to the text console
  service with a warning.
- Text-only image: `MARTA_GUI=off ./build-floor.sh` (skips Plasma/SDDM and
  enables `marta-console.service` on tty1).

## HDR notes

KWin Wayland is the HDR-capable compositor; HDR output needs a real
HDR-capable GPU/display and driver support (AMD/Intel/NVIDIA as applicable).
QEMU cannot validate HDR. Configure per-display HDR with KDE's KScreen
(`kscreen-doctor`) or System Settings.

## Help button, microphone privacy, and screen lock

- **Help** sits beside **Persona** and opens the offline hub
  (`/usr/share/marta/help/index.html`) through `/usr/local/bin/marta-help`.
- **Mic** changes to a red **Stop/Wait…** indicator while recording. The
  **Mute mic** button toggles a persistent mute state stored at
  `~/.config/marta/mic-muted` (`Muted` indicator); a voice-disabled session
  (`MARTA_VOICE_DISABLED=1` or `~/.config/marta/voice-disabled`) shows
  **Voice off** and disables recording. See [voice.md](voice.md).
- **Screen lock** is off by default to preserve kiosk autologin. Enable an
  optional idle/resume lock for non-kiosk use with
  `marta-screenlock on [timeout-seconds]`, disable with
  `marta-screenlock off`, and inspect with `marta-screenlock status`. It writes
  `~marta/.config/kscreenlockerrc`; log out/in for Plasma to reload it.
- **GRUB theme:** the floor boots with a black/red Marta GRUB theme
  (`/boot/grub/themes/marta`, Odra wallpaper) when graphics are available, with
  automatic text-console fallback.


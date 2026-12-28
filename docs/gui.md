# Graphical interface

Marta Dworak now boots by default into a minimal full-screen graphical chat
while keeping the language core and text recovery intact.

## Stack

- **Compositor:** KWin Wayland (KDE Plasma 6), chosen for mature HDR /
  color-management support. No login manager and no panel/desktop shell are
  started; KWin runs a single full-screen client session on tty1.
- **Client:** `gui/marta-gui.c`, a small GTK4 application with a black/red
  theme, the dedication, and a chat-style history/input layout. It sends
  utterances to `marta-daemon` over the Unix socket (`/run/marta.sock` or
  `<MARTA_ROOT>/marta.sock`), so every change still goes through the
  transaction/journal layer (I1/I3). If the daemon is offline it queues the
  utterance.
- **Session wrapper:** `/usr/local/bin/marta-gui-session` starts
  `kwin_wayland --no-lockscreen --exit-with-session /usr/local/bin/marta-gui`;
  exiting the GUI drops to passwordless tty1 login (I2). Serial ttyS0 remains
  a stock recovery getty.

## Build controls

- Default: `MARTA_GUI=kwin`; build host needs `gcc` and `libgtk-4-dev`
  (`pkg-config gtk4`). If missing, the build falls back to the text console
  service with a warning.
- Text-only image: `MARTA_GUI=off ./build-floor.sh` (enables
  `marta-console.service` on tty1).
- Disable at runtime by setting `MARTA_GUI=off` in the service environment or
  using the serial/ttyS0 console.

## HDR notes

KWin Wayland is the HDR-capable compositor; HDR output needs a real
HDR-capable GPU/display and driver support (amd/Intel/NVIDIA as applicable).
QEMU cannot validate HDR. Configure per-display color/HDR settings with KDE's
KScreen (`kscreen-doctor`/systemsettings when installed) or KWin config.

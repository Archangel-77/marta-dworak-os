#!/usr/bin/env bash
# Install SDDM + Plasma configuration and Marta identity into a mounted floor root.
set -euo pipefail

ROOT="${1:-/mnt/floor}"
REPO="$(cd "${2:-$(dirname "$0")/..}" && pwd)"
MARTA_UID="$(chroot "$ROOT" id -u marta)"
MARTA_GID="$(chroot "$ROOT" id -g marta)"

install -d -m 755 \
  "$ROOT/usr/share/marta" \
  "$ROOT/usr/share/color-schemes" \
  "$ROOT/etc/sddm.conf.d" \
  "$ROOT/etc/systemd/system/sddm.service.d"

install -m 644 "$REPO/branding/marta-wallpaper.png" "$ROOT/usr/share/marta/marta-wallpaper.png"
install -m 644 "$REPO/branding/MartaRed.colors" "$ROOT/usr/share/color-schemes/MartaRed.colors"

# Build the custom SDDM theme from the tested Debian Maui theme assets.
rm -rf "$ROOT/usr/share/sddm/themes/marta"
cp -a "$ROOT/usr/share/sddm/themes/maui" "$ROOT/usr/share/sddm/themes/marta"
install -m 644 "$REPO/branding/sddm/Main.qml" "$ROOT/usr/share/sddm/themes/marta/Main.qml"
install -m 644 "$REPO/branding/sddm/theme.conf" "$ROOT/usr/share/sddm/themes/marta/theme.conf"
install -m 644 "$REPO/branding/sddm/metadata.desktop" "$ROOT/usr/share/sddm/themes/marta/metadata.desktop"
install -m 644 "$REPO/branding/marta-wallpaper.png" "$ROOT/usr/share/sddm/themes/marta/background.png"

cat > "$ROOT/etc/sddm.conf.d/10-marta.conf" <<'EOF'
[Autologin]
User=marta
Session=plasma.desktop
Relogin=false

[Theme]
Current=marta
EnableAvatars=false

[General]
DisplayServer=x11
Numlock=on

[Users]
MinimumUid=1000
MaximumUid=65000
RememberLastSession=false
EOF

cat > "$ROOT/etc/systemd/system/sddm.service.d/10-marta.conf" <<'EOF'
[Unit]
After=marta-daemon.service ollama.service
Wants=marta-daemon.service
EOF

ln -sf /usr/lib/systemd/system/sddm.service "$ROOT/etc/systemd/system/display-manager.service"
rm -f "$ROOT/etc/systemd/system/multi-user.target.wants/marta-gui.service" \
  "$ROOT/etc/systemd/system/multi-user.target.wants/marta-console.service" \
  "$ROOT/etc/systemd/system/marta-gui.service" \
  "$ROOT/etc/systemd/system/marta-console.service" \
  "$ROOT/etc/systemd/system/getty.target.wants/getty@tty1.service"

CONF="$ROOT/home/marta/.config"
install -d -m 755 "$CONF" "$CONF/autostart" "$CONF/environment.d" "$ROOT/home/marta/.local/state"

cat > "$CONF/kdeglobals" <<'EOF'
[General]
ColorScheme=MartaRed

[Icons]
Theme=breeze-dark

[KDE]
widgetStyle=Breeze
EOF

cat > "$CONF/mimeapps.list" <<'EOF'
[Default Applications]
text/html=google-chrome.desktop
x-scheme-handler/http=google-chrome.desktop
x-scheme-handler/https=google-chrome.desktop
x-scheme-handler/about=google-chrome.desktop
x-scheme-handler/mailto=thunderbird.desktop
message/rfc822=thunderbird.desktop
video/mp4=org.kde.haruna.desktop
video/x-matroska=org.kde.haruna.desktop
video/webm=org.kde.haruna.desktop
video/quicktime=org.kde.haruna.desktop
audio/mpeg=org.kde.haruna.desktop
application/pdf=okularApplication_pdf.desktop
image/jpeg=org.kde.gwenview.desktop
image/png=org.kde.gwenview.desktop
image/gif=org.kde.gwenview.desktop
image/webp=org.kde.gwenview.desktop
application/vnd.oasis.opendocument.text=libreoffice-writer.desktop
application/vnd.oasis.opendocument.spreadsheet=libreoffice-calc.desktop
application/vnd.oasis.opendocument.presentation=libreoffice-impress.desktop
application/msword=libreoffice-writer.desktop
application/vnd.openxmlformats-officedocument.wordprocessingml.document=libreoffice-writer.desktop
application/vnd.ms-excel=libreoffice-calc.desktop
application/vnd.openxmlformats-officedocument.spreadsheetml.sheet=libreoffice-calc.desktop
application/vnd.ms-powerpoint=libreoffice-impress.desktop
application/vnd.openxmlformats-officedocument.presentationml.presentation=libreoffice-impress.desktop

[Added Associations]
text/html=google-chrome.desktop;
x-scheme-handler/http=google-chrome.desktop;
x-scheme-handler/https=google-chrome.desktop;
x-scheme-handler/mailto=thunderbird.desktop;
video/mp4=org.kde.haruna.desktop;
video/x-matroska=org.kde.haruna.desktop;
video/webm=org.kde.haruna.desktop;
application/pdf=okularApplication_pdf.desktop;
image/jpeg=org.kde.gwenview.desktop;
image/png=org.kde.gwenview.desktop;
EOF

cat > "$CONF/kwalletrc" <<'EOF'
[Wallet]
Enabled=false
First Use=false
EOF

cat > "$CONF/kscreenlockerrc" <<'EOF'
[Daemon]
Autolock=false
LockOnResume=false
EOF

cat > "$CONF/environment.d/10-marta.conf" <<'EOF'
MARTA_USER=marta
MARTA_SOCKET=/run/marta.sock
OLLAMA_HOST=127.0.0.1:11434
GDK_BACKEND=wayland
QT_QPA_PLATFORM=wayland
EOF

cat > "$CONF/autostart/marta-gui.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Marta Dworak
Comment=Full-screen Marta language shell
Exec=/usr/local/bin/marta-gui-session
Icon=applications-system
Terminal=false
Hidden=false
X-KDE-autostart-phase=2
X-GNOME-Autostart-enabled=true
EOF

chown -R "$MARTA_UID:$MARTA_GID" "$ROOT/home/marta"

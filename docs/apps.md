# Desktop apps

The default graphical build adds everyday apps on top of Plasma:
Thunderbird, official Google Chrome, Haruna (with yt-dlp/mpv/ffmpeg) for
YouTube, Twitch, and local media, and the full LibreOffice office suite. They
are installed only when the graphical layer is built (`MARTA_GUI` not `off`);
use `MARTA_APPS=off` to omit them.

## Launching apps

The Marta GTK shell starts full-screen on top of Plasma. Press **Meta** to open
the Plasma overview/application launcher, or use **Alt+Tab** to reach an open
app. Apps run normally as the `marta` user next to the Plasma desktop.

## Email — Thunderbird

- Package: Debian `thunderbird` (ESR) plus `hunspell-en-us`/`hunspell-pl`
  dictionaries when available.
- Launch: application launcher → **Thunderbird**, or `thunderbird` in a
  terminal.
- On first run, choose **Set up an existing email account** and enter your
  IMAP/SMTP details (or use the provider autoconfig/OAuth flow for Gmail and
  similar services). Thunderbird supports standard email providers and
  Google/Microsoft OAuth where the provider offers it.
- Profiles, mail, and credentials live under `/home/marta/.thunderbird` (or
  the configured profile directory); they are not baked into the image.
- Email requires working networking (see [network.md](network.md)); offline
  reading of already-synced mail still works.

## Browser — official Google Chrome

- Package: **official** `google-chrome-stable` from Google's Debian package,
  not Chromium. Google account sign-in/sync is supported by official Chrome.
- The build downloads
  `https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb`
  by default. For offline/air-gapped builds, pre-download it and set:

  ```bash
  MARTA_CHROME_DEB=/path/to/google-chrome-stable_current_amd64.deb \
  MARTA_CHROME_SHA256=<optional sha256> \
  ./build-floor.sh
  ```

- If the download is unavailable and no local `.deb` is supplied, the build
  prints a warning and continues **without Chrome**; the rest of the OS is
  unaffected.
- Launch: application launcher → **Google Chrome**, or `google-chrome`.
- Chrome is proprietary third-party software under Google's license; the
  repository only contains the build wiring, not Google's binaries. It is
  downloaded from Google's official URL at build time. Chrome contributes its
  own apt repository/keyring on install; signed-in profiles and passwords stay
  on the installed machine under the `marta` home directory.

## Video — Haruna + yt-dlp

- Packages: `haruna` (KDE-native Qt6/QML player built on libmpv), `yt-dlp`,
  `ffmpeg`, and `mpv` (useful command-line fallback and yt-dlp's merge tool).
- Launch: application launcher → **Haruna**, then open a file or paste a URL
  with **Open URL** (or use `mpv <URL>` from a terminal).
- YouTube and Twitch URLs are handed to `yt-dlp` locally; `ffmpeg` merges
  separate audio/video streams for higher resolutions. Nothing is uploaded to
  a third-party service beyond the normal stream request to the site.
- Stream extraction changes over time. If a site stops working, update
  `yt-dlp` (for example with `yt-dlp -U` if using the standalone binary, or
  install a newer packaged version); DRM-protected services such as Netflix
  are not promised.
- Twitch/YouTube chats and account sign-in are not part of the player; use
  Chrome for browser sessions.

## Office — LibreOffice

- Package: the full Debian `libreoffice` metapackage (Writer, Calc, Impress,
  Draw, Base, Math, report builder, UNO Python bindings) plus:
  - `libreoffice-kf6` and `libreoffice-style-breeze` for Plasma/KDE file
    dialogs and theme integration;
  - `libreoffice-l10n-pl`, `hyphen-pl`, `hunspell-pl` for Polish UI and
    spelling/hyphenation;
  - `fonts-liberation`, `fonts-crosextra-carlito`, `fonts-crosextra-caladea`,
    `fonts-noto-core`, `fonts-dejavu` for document fidelity.
- Launch: application launcher → **LibreOffice Writer / Calc / Impress /
  Draw / Base / Math**, or `libreoffice --writer` etc. in a terminal.
- Opens and saves ODF and Microsoft Office formats (DOCX/XLSX/PPTX etc.)
  offline; it is the default office suite. The `marta` user's documents and
  LibreOffice profile live under `/home/marta` and are not baked into the
  image.
- `libreoffice-java-common`/a JRE is not installed by this pass; optional
  database wizards that require Java can be added later if needed.
- OnlyOffice and WPS Office are intentionally not bundled (external repo /
  proprietary-ads tradeoffs); Google Docs remains available through Chrome
  when online.

## Build controls

| Variable | Effect |
| --- | --- |
| `MARTA_APPS=off` | Skip Thunderbird, Chrome, Haruna/yt-dlp/ffmpeg/mpv, and LibreOffice |
| `MARTA_GUI=off` | Apps are skipped because there is no desktop session |
| `MARTA_CHROME_DEB=/path/to.deb` | Use a pre-downloaded official Chrome package (offline builds) |
| `MARTA_CHROME_SHA256=<hex>` | Verify the staged Chrome `.deb` before installing |

Post-rebuild checks (Thunderbird account setup, Chrome Google sign-in, and
Haruna/yt-dlp playback in Plasma) are tracked as item A5 in [todo.md](../todo.md).

## Default apps and MIME associations

The `marta` user profile ships `~/.config/mimeapps.list` so files and links open
in the intended apps without an interactive chooser:

| Content | Default |
| --- | --- |
| Web pages / `http` / `https` | Google Chrome |
| Email / `mailto` | Thunderbird |
| Video and audio files | Haruna |
| PDF | Okular |
| Images | Gwenview |
| Writer/Calc/Impress documents (ODF, DOCX/XLSX/PPTX, legacy Office) | LibreOffice |

Edit `~/.config/mimeapps.list` or use **System Settings → Applications →
File Associations** to override per user.

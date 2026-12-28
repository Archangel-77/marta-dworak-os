# Basic networking

The floor ships a standard local desktop networking stack: **NetworkManager**
for connections, **systemd-resolved** for DNS, and the **Plasma NetworkManager
applet** (`plasma-nm`) in graphical builds. Offline boot remains non-blocking;
Ollama stays bound to loopback, and no SSH or other inbound service is enabled.

## What is installed

- `network-manager` (includes `nmcli`, `nmtui`, dispatcher)
- `plasma-nm` in Plasma builds, for Wi-Fi selection and network settings in
  the desktop / System Settings
- `systemd-resolved`
- `wpasupplicant`, `wireless-regdb`, `iw`, `rfkill`
- common conditional Wi-Fi firmware from Debian `non-free-firmware`
  (`firmware-iwlwifi`, `firmware-realtek`, `firmware-atheros`,
  `firmware-brcm80211`, `firmware-mediatek`, `firmware-misc-nonfree`)
- `iproute2`, `iputils-ping`, `curl`, `ca-certificates`
- `dbus`, `polkitd`, `libpam-systemd`

Build a floor without the network stack with `MARTA_NETWORK=off
./build-floor.sh`.

## Wired

Plug in an Ethernet cable — NetworkManager creates a DHCP connection
automatically. Verify from a terminal or the ttyS0 recovery console:

```bash
nmcli general status
nmcli device status
ip -4 addr show scope global
ip route
ping -c 3 1.1.1.1
```

## Wi-Fi

In Plasma, click the network icon in the system tray and choose a Wi-Fi
network. From a terminal:

```bash
rfkill list
nmcli device wifi list
nmcli device wifi connect "SSID" password "passphrase"
nmcli connection show
```

The `marta` user is in the `netdev` group so NetworkManager's polkit rule
allows desktop network changes without a separate root prompt. Firmware
availability depends on the physical Wi-Fi chipset; wired networking is the
most conservative choice for hardware without supported firmware. The NetworkManager
connectivity probe (`connectivity-check`) is disabled to avoid unsolicited
background HTTP; this does not disable DHCP, DNS, or the network itself.

## DNS and boot behavior

- `/etc/resolv.conf` points to `/run/systemd/resolve/stub-resolv.conf`.
- `NetworkManager.service` and `systemd-resolved.service` are enabled.
- `NetworkManager-wait-online.service` is intentionally **not** enabled, so a
  missing cable/network never blocks multi-user boot or the text/GUI shell.
- NetworkManager uses its internal DHCP client (`dhcp=internal`) and keyfile
  backend; no ifupdown configuration is required.

## QEMU validation

`check-os.sh` attaches an explicit e1000 user-mode NIC
(`-nic user,model=e1000`) to the BIOS and UEFI boots. In the BIOS boot it
checks:

- `NetworkManager.service` and `systemd-resolved.service` are active
- `nmcli -t -f STATE general` reports `connected`
- the e1000 NIC receives the QEMU user-net lease `10.0.2.15/24`
- the default route is via `10.0.2.2`

QEMU user networking does not require host inbound access. Post-rebuild validation
completed: `./check-os.sh` passed **48 checks, 0 failures** across BIOS and
UEFI, including NetworkManager/resolved services, `NM_STATE=connected`, DHCP
`10.0.2.15/24`, and default route via `10.0.2.2`.

## Security notes

- No SSH server, web server, or inbound network listener is installed by this
  pass; Ollama listens on `127.0.0.1:11434` only.
- NetworkManager is controlled through D-Bus/polkit; the `marta` desktop user
  can manage connections via the `netdev` rule, while root/recovery still
  works over ttyS0.
- Wi-Fi passphrases and connection profiles are stored by NetworkManager in
  `/etc/NetworkManager/system-connections` with root-only permissions; do not
  copy them into the image or repository.

## VPN — WireGuard and OpenVPN

The image includes `wireguard-tools` and NetworkManager plugins
(`network-manager-openvpn`, `network-manager-openconnect`,
`network-manager-vpnc`) alongside `plasma-nm`:

1. Open **System Settings → Network → Connections** (or `nmcli connection add`).
2. Add a WireGuard or OpenVPN profile and import/enter your private key or
   certificate; keep secrets out of the repository and transcripts.
3. Activate the profile and verify routes with `ip route` and
   `resolvectl status`.

There is **no automatic VPN kill switch**: while a tunnel is active, some
traffic could leak outside it if routes/DNS change. For stricter isolation,
configure firewall output rules or a dedicated network namespace; document any
kill-switch policy you add. Secrets live in root-only NetworkManager profiles
(KWallet is disabled for the kiosk session).

## DNS-over-TLS privacy toggle

Optional opportunistic DNS-over-TLS via systemd-resolved:

```bash
marta-privacy status
sudo marta-privacy dns-tls on
sudo marta-privacy dns-tls off
```

`on` writes `/etc/systemd/resolved.conf.d/10-marta-privacy.conf` with
`DNSOverTLS=opportunistic` and restarts `systemd-resolved`. Opportunistic mode
uses TLS when the resolver supports it but does not enforce authentication for
every lookup; for stricter privacy use a trusted VPN resolver and verify with
`resolvectl status`. The firewall remains default-deny inbound.

## KDE Connect firewall allowance

KDE Connect is installed but LAN discovery is blocked by the default-deny
firewall. On trusted local networks only:

```bash
sudo marta-firewall-kdeconnect status
sudo marta-firewall-kdeconnect on    # TCP/UDP 1714-1764 for LAN discovery
sudo marta-firewall-kdeconnect off   # return to default-deny
```

Pairing should be confirmed on both devices; do not enable discovery on
untrusted networks.

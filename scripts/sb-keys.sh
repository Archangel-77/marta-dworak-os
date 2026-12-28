#!/usr/bin/env bash
# Generate local Secure Boot signing keys (db for custom-key UKI, mok for shim/MOK).
# Keep private keys offline; default directory is /opt/marta/sb (mode 0700).
set -euo pipefail
DIR=${1:-${MARTA_SB_DIR:-/opt/marta/sb}}
mkdir -p "$DIR"
chmod 700 "$DIR"
if [ ! -f "$DIR/db.key" ] || [ ! -f "$DIR/db.crt" ]; then
  openssl req -new -x509 -newkey rsa:2048 -nodes -sha256 -days 3650 \
    -subj "/CN=Marta Dworak Secure Boot db/" \
    -keyout "$DIR/db.key" -out "$DIR/db.crt"
fi
if [ ! -f "$DIR/mok.key" ] || [ ! -f "$DIR/mok.crt" ]; then
  openssl req -new -x509 -newkey rsa:2048 -nodes -sha256 -days 3650 \
    -subj "/CN=Marta Dworak MOK/" \
    -keyout "$DIR/mok.key" -out "$DIR/mok.crt"
fi
chmod 600 "$DIR/db.key" "$DIR/mok.key"
for n in db mok; do
  openssl x509 -in "$DIR/$n.crt" -outform DER -out "$DIR/$n.der"
done
echo "Secure Boot keys in $DIR:"
ls -l "$DIR/db.crt" "$DIR/db.der" "$DIR/mok.crt" "$DIR/mok.der"
echo "Use MARTA_SB_DIR=$DIR with MARTA_SB_MODE=uki|shim|both (or copy keys to /opt/marta/sb)."

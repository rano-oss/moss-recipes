#!/usr/bin/env bash
# Install daemon + PAM + D-Bus/PolicyKit/systemd (requires root).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=/dev/null
source "$ROOT/.deps/env.sh"
cd "$ROOT"
cargo build --release -p fprintd -p pam-fprintd -p fprintd-tools

install -d /usr/libexec
install -m755 target/release/fprintd /usr/libexec/fprintd-rs

# Prefer lib64 on this distro; fall back to lib.
PAM_DIR=/usr/lib64/security
[ -d "$PAM_DIR" ] || PAM_DIR=/usr/lib/security
install -d "$PAM_DIR"
install -m755 target/release/libpam_fprintd.so "$PAM_DIR/pam_fprintd.so"

# Stock-compatible CLI helpers (replace C fprintd-* when present).
for cli in fprintd-list fprintd-enroll fprintd-verify fprintd-delete; do
  if [[ -x "target/release/$cli" ]]; then
    install -m755 "target/release/$cli" "/usr/bin/$cli"
  fi
done

install -d /usr/share/dbus-1/system.d
install -m644 contrib/dbus/net.reactivated.Fprint.conf /usr/share/dbus-1/system.d/
install -d /usr/share/dbus-1/system-services
# Point activation at our binary
sed 's|/usr/lib/fprintd/fprintd|/usr/libexec/fprintd-rs|' \
  contrib/dbus/net.reactivated.Fprint.service \
  > /usr/share/dbus-1/system-services/net.reactivated.Fprint.service

install -d /usr/share/polkit-1/actions
install -m644 contrib/polkit/net.reactivated.fprint.device.policy \
  /usr/share/polkit-1/actions/

install -d /usr/lib/systemd/system
install -m644 contrib/systemd/fprintd-rs.service /usr/lib/systemd/system/
install -d /usr/lib/tmpfiles.d
install -m644 contrib/tmpfiles/fprintd.conf /usr/lib/tmpfiles.d/

# Keep BMKT awake: autosuspend makes Claim/Open hit disconnect → USB-reset (~3s Preparing).
"$ROOT/scripts/install-synaptics-udev.sh"

systemd-tmpfiles --create /usr/lib/tmpfiles.d/fprintd.conf || true
systemctl daemon-reload
systemctl enable --now fprintd-rs.service

echo "Installed. Enroll with: fprintd-enroll  (or cosmic-settings once wired)"
echo "PAM: see contrib/pam.d/cosmic-greeter-fingerprint.snippet"

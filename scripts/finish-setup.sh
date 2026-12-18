#!/usr/bin/env bash
# Finish system wiring that needs an interactive sudo password.
# Run in a real terminal:  ./scripts/finish-setup.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

echo "==> Reloading PolicyKit so fprint actions register"
sudo systemctl restart polkit
pkaction --action-id net.reactivated.fprint.device.verify
pkaction --action-id net.reactivated.fprint.device.enroll

echo "==> Synaptics udev (disable USB autosuspend)"
sudo "$ROOT/scripts/install-synaptics-udev.sh"

echo "==> Writing /etc/pam.d/cosmic-greeter (password + fingerprint ticket)"
sudo mkdir -p /etc/pam.d
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter" /etc/pam.d/cosmic-greeter
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter-fprint" /etc/pam.d/cosmic-greeter-fprint

echo "==> Installing fingerprint ticket helper + runtime dir"
sudo install -m755 "$ROOT/contrib/pam.d/cosmic-fprint-ticket-check" \
  /usr/libexec/cosmic-fprint-ticket-check
sudo install -d /usr/lib/tmpfiles.d
sudo install -m644 "$ROOT/contrib/tmpfiles/cosmic-fprint.conf" \
  /usr/lib/tmpfiles.d/cosmic-fprint.conf
sudo systemd-tmpfiles --create /usr/lib/tmpfiles.d/cosmic-fprint.conf

echo "==> Installing stock fprintd package (CLI helpers only)"
sudo moss pkg add -y 'name(fprintd)' || true
# Moss blit can remove /usr/libexec/fprintd-rs and our unit — reinstall AFTER the package.
echo "==> Reinstalling fprintd-rs over stock (binary, PAM, unit, D-Bus activation)"
sudo install -d /usr/libexec
sudo install -m755 "$ROOT/target/release/fprintd" /usr/libexec/fprintd-rs
PAM_DIR=/usr/lib64/security
[ -d "$PAM_DIR" ] || PAM_DIR=/usr/lib/security
sudo install -m755 "$ROOT/target/release/libpam_fprintd.so" "$PAM_DIR/pam_fprintd.so"
sudo install -m644 "$ROOT/contrib/systemd/fprintd-rs.service" /usr/lib/systemd/system/fprintd-rs.service
sudo tee /usr/share/dbus-1/system-services/net.reactivated.Fprint.service >/dev/null <<'EOF'
[D-BUS Service]
Name=net.reactivated.Fprint
Exec=/usr/libexec/fprintd-rs
User=root
SystemdService=fprintd.service
EOF
sudo rm -f /etc/systemd/system/fprintd.service
sudo systemctl daemon-reload
sudo systemctl enable --now fprintd-rs.service
sudo systemctl restart fprintd-rs.service

echo "==> Status"
systemctl is-active fprintd-rs
busctl --system call net.reactivated.Fprint /net/reactivated/Fprint/Manager \
  net.reactivated.Fprint.Manager GetDevices
if busctl --system call net.reactivated.Fprint /net/reactivated/Fprint/Device/0 \
  net.reactivated.Fprint.Device ListEnrolledFingers s "${USER}"; then
  :
else
  echo "(list failed or empty — fine before first enroll; try: fprintd-list \$USER)"
fi

# COSMIC often has no polkit auth agent for CLI enroll (auth_self_keep).
if [ -f "$ROOT/contrib/polkit/50-fprint-enroll-active.rules" ]; then
  sudo install -d /etc/polkit-1/rules.d
  sudo install -m644 "$ROOT/contrib/polkit/50-fprint-enroll-active.rules" \
    /etc/polkit-1/rules.d/50-fprint-enroll-active.rules
  sudo systemctl restart polkit || true
fi

echo
echo "Enroll a finger (interactive — touch the sensor when asked):"
echo "  fprintd-enroll"
echo "Rebuild/install cosmic-greeter for parallel password + fingerprint UI."
echo "Then lock (Super+Esc) or log out to test."
echo "PAM file: /etc/pam.d/cosmic-greeter"
echo "Daemon:   systemctl status fprintd-rs"

#!/usr/bin/env bash
# Full local install: fprintd-rs + PAM ticket auth + greeter UI + polkit.
# Run in a real terminal:  ./scripts/install-all.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GREETER_BIN="${GREETER_BIN:-$ROOT/../cosmic-greeter/target/release/cosmic-greeter}"

echo "==> Build fprintd-rs (if needed)"
if [[ ! -x "$ROOT/target/release/fprintd" || ! -e "$ROOT/target/release/libpam_fprintd.so" ]]; then
  # shellcheck source=/dev/null
  [[ -f "$ROOT/.deps/env.sh" ]] && source "$ROOT/.deps/env.sh"
  (cd "$ROOT" && cargo build --release -p fprintd -p pam-fprintd -p fprintd-tools)
fi

if [[ ! -x "$GREETER_BIN" ]]; then
  echo "Build greeter first:"
  echo "  cd ../cosmic-greeter && LIBCLANG_PATH=./.clang cargo build --release"
  exit 1
fi

echo "==> Synaptics udev (disable USB autosuspend — avoids Claim Preparing stall)"
sudo "$ROOT/scripts/install-synaptics-udev.sh"

echo "==> Daemon, PAM module, D-Bus, systemd"
sudo install -d /usr/libexec
sudo install -m755 "$ROOT/target/release/fprintd" /usr/libexec/fprintd-rs
PAM_DIR=/usr/lib64/security
[[ -d "$PAM_DIR" ]] || PAM_DIR=/usr/lib/security
sudo install -m755 "$ROOT/target/release/libpam_fprintd.so" "$PAM_DIR/pam_fprintd.so"
for cli in fprintd-list fprintd-enroll fprintd-verify fprintd-delete; do
  if [[ -x "$ROOT/target/release/$cli" ]]; then
    sudo install -m755 "$ROOT/target/release/$cli" "/usr/bin/$cli"
  fi
done
sudo install -m644 "$ROOT/contrib/systemd/fprintd-rs.service" /usr/lib/systemd/system/fprintd-rs.service
sudo tee /usr/share/dbus-1/system-services/net.reactivated.Fprint.service >/dev/null <<'EOF'
[D-BUS Service]
Name=net.reactivated.Fprint
Exec=/usr/libexec/fprintd-rs
User=root
SystemdService=fprintd.service
EOF
sudo rm -f /etc/systemd/system/fprintd.service
sudo ln -sfn /usr/lib/systemd/system/fprintd-rs.service /etc/systemd/system/fprintd.service
sudo systemctl daemon-reload
sudo systemctl enable --now fprintd-rs.service
sudo systemctl restart fprintd-rs.service

echo "==> Dual-auth PAM + ticket helper + greeter polkit"
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter" /etc/pam.d/cosmic-greeter
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter-fprint" /etc/pam.d/cosmic-greeter-fprint
sudo install -m755 "$ROOT/contrib/pam.d/cosmic-fprint-ticket-check" \
  /usr/libexec/cosmic-fprint-ticket-check
sudo install -d /usr/lib/tmpfiles.d /etc/polkit-1/rules.d
sudo install -m644 "$ROOT/contrib/tmpfiles/cosmic-fprint.conf" \
  /usr/lib/tmpfiles.d/cosmic-fprint.conf
sudo install -m644 "$ROOT/contrib/polkit/50-fprint-greeter.rules" \
  /etc/polkit-1/rules.d/50-fprint-greeter.rules
if [[ -f "$ROOT/contrib/polkit/50-fprint-enroll-active.rules" ]]; then
  sudo install -m644 "$ROOT/contrib/polkit/50-fprint-enroll-active.rules" \
    /etc/polkit-1/rules.d/50-fprint-enroll-active.rules
fi
sudo systemd-tmpfiles --create /usr/lib/tmpfiles.d/cosmic-fprint.conf
sudo systemctl restart polkit || true

echo "==> cosmic-greeter"
sudo cp -a /usr/bin/cosmic-greeter /usr/bin/cosmic-greeter.stock.bak 2>/dev/null || true
sudo install -m755 "$GREETER_BIN" /usr/bin/cosmic-greeter

echo
echo "Installed. Stock fprintd package may remain for CLI helpers"
echo "(fprintd-enroll/list/…); the C daemon is shadowed by fprintd-rs."
echo "Optional: keep name(fprintd) installed, or remove it after you no longer need the CLIs."
echo
systemctl is-active fprintd-rs

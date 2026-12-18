#!/usr/bin/env bash
# Install parallel password + fingerprint auth (PAM ticket + cosmic-greeter UI).
# Run in a real terminal (needs sudo):  ./scripts/install-dual-auth.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GREETER_BIN="${GREETER_BIN:-$ROOT/../cosmic-greeter/target/release/cosmic-greeter}"

if [[ ! -x "$GREETER_BIN" ]]; then
  echo "Missing greeter binary at $GREETER_BIN"
  echo "Build first:  cd ../cosmic-greeter && LIBCLANG_PATH=./.clang cargo build --release"
  exit 1
fi

echo "==> PAM stack (password open; fingerprint via ticket)"
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter" /etc/pam.d/cosmic-greeter
sudo install -m644 "$ROOT/contrib/pam.d/cosmic-greeter-fprint" /etc/pam.d/cosmic-greeter-fprint
sudo install -m755 "$ROOT/contrib/pam.d/cosmic-fprint-ticket-check" \
  /usr/libexec/cosmic-fprint-ticket-check
sudo install -d /usr/lib/tmpfiles.d
sudo install -m644 "$ROOT/contrib/tmpfiles/cosmic-fprint.conf" \
  /usr/lib/tmpfiles.d/cosmic-fprint.conf
sudo systemd-tmpfiles --create /usr/lib/tmpfiles.d/cosmic-fprint.conf

echo "==> PolicyKit: allow cosmic-greeter to verify at login"
sudo install -d /etc/polkit-1/rules.d
sudo install -m644 "$ROOT/contrib/polkit/50-fprint-greeter.rules" \
  /etc/polkit-1/rules.d/50-fprint-greeter.rules
sudo systemctl restart polkit || true

echo "==> cosmic-greeter (lock + login UI)"
sudo cp -a /usr/bin/cosmic-greeter /usr/bin/cosmic-greeter.stock.bak 2>/dev/null || true
sudo install -m755 "$GREETER_BIN" /usr/bin/cosmic-greeter

echo
echo "Done. Lock with Super+Esc to test:"
echo "  • Password field is open immediately"
echo "  • Fingerprint still listens (status under the field)"
echo "  • 'Use password only' stops fingerprint listening"
echo "Log out to test the greeter the same way."
echo
cat /etc/pam.d/cosmic-greeter | head -8
ls -la /etc/polkit-1/rules.d/50-fprint-greeter.rules

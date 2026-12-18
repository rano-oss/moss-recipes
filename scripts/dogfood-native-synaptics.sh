#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Install a release fprintd that drives 06cb:0123 via native BMKT.
#
#   sudo ./scripts/dogfood-native-synaptics.sh           # native-first + shim fallback
#   sudo NATIVE_ONLY=1 ./scripts/dogfood-native-synaptics.sh  # no libfprint (package A)
#
# Revert:
#   sudo rm -f /etc/systemd/system/fprintd.service.d/native-synaptics.conf
#   sudo systemctl daemon-reload && sudo systemctl restart fprintd

set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${ROOT}/target/release/fprintd"
DROP_IN_DIR=/etc/systemd/system/fprintd.service.d
DROP_IN="${DROP_IN_DIR}/native-synaptics.conf"
NATIVE_ONLY="${NATIVE_ONLY:-0}"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "need root" >&2
  exit 1
fi
if [[ ! -x "$BIN" ]]; then
  echo "missing $BIN — build with: source .deps/env.sh && cargo build -p fprintd --release" >&2
  exit 1
fi

echo "==> install fprintd"
install -m755 "$BIN" /usr/libexec/fprintd-rs

"$ROOT/scripts/install-synaptics-udev.sh"

mkdir -p "$DROP_IN_DIR"
if [[ "$NATIVE_ONLY" == "1" ]]; then
  echo "==> enable FPRINT_NATIVE_ONLY=1 (no libfprint shim)"
  cat >"$DROP_IN" <<'EOF'
[Service]
Environment=FPRINT_NATIVE_ONLY=1
EOF
else
  echo "==> enable FPRINT_NATIVE_SYNAPTICS=1 (shim fallback for other readers)"
  cat >"$DROP_IN" <<'EOF'
[Service]
Environment=FPRINT_NATIVE_SYNAPTICS=1
EOF
fi

systemctl daemon-reload
systemctl restart fprintd.service
systemctl is-active fprintd.service
busctl get-property net.reactivated.Fprint /net/reactivated/Fprint/Device/0 \
  net.reactivated.Fprint.Device name 2>/dev/null || true
echo "OK — native Synaptics dogfood active"
echo "Smoke: fprintd-list && fprintd-verify -f right-index-finger"
echo "Any:   fprintd-verify   # greeter-style identify"
echo "Enroll/delete: fprintd-enroll -f … / fprintd-delete -f …"
echo "Revert: rm -f $DROP_IN && systemctl daemon-reload && systemctl restart fprintd"

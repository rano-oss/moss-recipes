#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Install Synaptics 06cb:0123 udev rule and force power/control=on now.
# Needs root. Invoked by dogfood / install-all / install-system / finish-setup.
#
#   sudo ./scripts/install-synaptics-udev.sh

set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RULE_SRC="$ROOT/contrib/udev/99-synaptics-0123-local.rules"
RULE_DST=/etc/udev/rules.d/99-synaptics-0123-local.rules

if [[ "$(id -u)" -ne 0 ]]; then
  echo "need root" >&2
  exit 1
fi
if [[ ! -f "$RULE_SRC" ]]; then
  echo "missing $RULE_SRC" >&2
  exit 1
fi

echo "==> install $RULE_DST"
install -d /etc/udev/rules.d
install -m644 "$RULE_SRC" "$RULE_DST"
udevadm control --reload
udevadm trigger -s usb -c add -c change || true

# ATTR{power/control} is flaky on trigger; write matching sysfs nodes directly.
echo "==> force power/control=on for 06cb:0123"
found=0
for vend in /sys/bus/usb/devices/*/idVendor; do
  [[ -f "$vend" ]] || continue
  [[ "$(cat "$vend")" == "06cb" ]] || continue
  base="$(dirname "$vend")"
  [[ "$(cat "$base/idProduct")" == "0123" ]] || continue
  if [[ -w "$base/power/control" ]]; then
    echo on >"$base/power/control"
    echo "  $base -> $(cat "$base/power/control")"
    found=1
  fi
done
if [[ "$found" -eq 0 ]]; then
  echo "  (no 06cb:0123 sysfs node yet — rule will apply on next plug/enum)" >&2
fi

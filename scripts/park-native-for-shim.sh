#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Temporarily disable native BMKT dogfood so login uses the libfprint shim.
#   sudo ./scripts/park-native-for-shim.sh
# Restore later with: sudo ./scripts/dogfood-native-synaptics.sh

set -euo pipefail
DROP_IN=/etc/systemd/system/fprintd.service.d/native-synaptics.conf
if [[ "$(id -u)" -ne 0 ]]; then
  echo "need root" >&2
  exit 1
fi
if [[ -f "$DROP_IN" ]]; then
  mv -f "$DROP_IN" "${DROP_IN}.parked"
  echo "parked $DROP_IN"
else
  echo "native drop-in already absent"
fi
systemctl daemon-reload
systemctl restart fprintd.service
systemctl is-active fprintd.service
echo "OK — shim owns 06cb:0123 (fingerprint login should work)"

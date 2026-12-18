#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Recover a wedged Synaptics 06cb:0123 after sleep/resume or a stuck Claim.
# Prefer leaving this to the daemon (bring_up firmware wait + one USB bus reset);
# use this script when the process itself is stuck.
#
#   sudo ./scripts/reset-fingerprint-reader.sh
#   sudo KEEP_NATIVE=1 ./scripts/reset-fingerprint-reader.sh   # keep FPRINT_NATIVE_SYNAPTICS

set -euo pipefail
if [[ "$(id -u)" -ne 0 ]]; then
  echo "need root" >&2
  exit 1
fi

DROP_IN=/etc/systemd/system/fprintd.service.d/native-synaptics.conf
KEEP_NATIVE="${KEEP_NATIVE:-1}"

systemctl stop fprintd.service || true
sleep 0.3

# Prefer USBDEVFS_RESET (reboots BMKT firmware) over sysfs authorized thrash.
reset_ok=0
if python3 - <<'PY'
import fcntl
import os
import pathlib
import sys
import time

# USBDEVFS_RESET = _IO('U', 20)
USBDEVFS_RESET = (ord("U") << 8) | 20

def targets():
    root = pathlib.Path("/sys/bus/usb/devices")
    for d in root.iterdir():
        try:
            if (d / "idVendor").read_text().strip() != "06cb":
                continue
            if (d / "idProduct").read_text().strip() != "0123":
                continue
        except OSError:
            continue
        yield d

found = False
for d in targets():
    found = True
    try:
        bus = int((d / "busnum").read_text().strip())
        dev = int((d / "devnum").read_text().strip())
    except OSError as e:
        print(f"USB reset skip {d}: {e}", file=sys.stderr)
        continue
    path = f"/dev/bus/usb/{bus:03d}/{dev:03d}"
    print(f"USBDEVFS_RESET {path} ({d.name})", file=sys.stderr)
    try:
        fd = os.open(path, os.O_WRONLY)
    except OSError as e:
        print(f"open {path}: {e}", file=sys.stderr)
        sys.exit(1)
    try:
        fcntl.ioctl(fd, USBDEVFS_RESET, 0)
    except OSError as e:
        print(f"ioctl RESET {path}: {e}", file=sys.stderr)
        os.close(fd)
        sys.exit(1)
    os.close(fd)

if not found:
    print("no Synaptics 06cb:0123 node found", file=sys.stderr)
    sys.exit(1)

# Wait for re-enumeration
deadline = time.time() + 0.8
while time.time() < deadline:
    if any(True for _ in targets()):
        sys.exit(0)
    time.sleep(0.04)
print("device did not reappear after USB reset", file=sys.stderr)
sys.exit(1)
PY
then
  reset_ok=1
fi

if [[ "$reset_ok" -ne 1 ]]; then
  echo "USBDEVFS_RESET failed — last-resort sysfs authorized cycle" >&2
  for d in /sys/bus/usb/devices/*; do
    if [[ -f "$d/idVendor" && "$(cat "$d/idVendor")" == "06cb" && "$(cat "$d/idProduct")" == "0123" ]]; then
      echo "USB re-auth $d" >&2
      echo on >"$d/power/control" 2>/dev/null || true
      echo 0 >"$d/authorized"
      sleep 0.15
      echo 1 >"$d/authorized"
      sleep 0.2
    fi
  done
fi

if [[ "$KEEP_NATIVE" != "1" ]]; then
  rm -f "$DROP_IN"
  echo "parked native dogfood (KEEP_NATIVE=0)" >&2
fi

systemctl daemon-reload
systemctl start fprintd.service
sleep 0.8
systemctl is-active fprintd.service
busctl get-property net.reactivated.Fprint /net/reactivated/Fprint/Device/0 \
  net.reactivated.Fprint.Device name 2>/dev/null || true
echo "OK — try fingerprint unlock/login again"

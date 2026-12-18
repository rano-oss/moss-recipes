#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Capture BMKT USB traffic for Synaptics 06cb:0123 while the working libfprint
# shim talks to the sensor. Output is a filtered usbmon text log — interoperability
# facts for the native MoC driver, not a port of LGPL sources.
#
# Needs root (usbmon). Usage:
#   sudo ./scripts/capture-bmkt-0123.sh [list|claim|verify|identify|restart|enroll|delete] [finger]
#
# `claim` parks native, Claims via D-Bus (shim may dump on-sensor gallery), then Releases —
# use this when hunting STORAGE_LIST / list_prints wire traffic.
#
# enroll/delete park native dogfood (shim must own the sensor) and restore after:
#   sudo ./scripts/capture-bmkt-0123.sh enroll right-little-finger
#   sudo ./scripts/capture-bmkt-0123.sh delete right-little-finger

set -euo pipefail

ACTION="${1:-restart}"
FINGER="${2:-right-little-finger}"
OUT_DIR="${CAPTURE_OUT:-/tmp}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RAW="${OUT_DIR}/bmkt-0123-${ACTION}-${STAMP}.usbmon"
FILT="${OUT_DIR}/bmkt-0123-${ACTION}-${STAMP}.txt"
DROP_IN=/etc/systemd/system/fprintd.service.d/native-synaptics.conf
DROP_BAK="${DROP_IN}.capture-bak"
MON_PID=""

VID=06cb
PID=0123

if [[ "$(id -u)" -ne 0 ]]; then
  echo "need root for usbmon" >&2
  exit 1
fi

restore_native() {
  if [[ -f "$DROP_BAK" ]]; then
    echo "==> restore native dogfood" >&2
    mv -f "$DROP_BAK" "$DROP_IN"
    systemctl daemon-reload
    systemctl restart fprintd.service || true
  fi
}

park_native() {
  if [[ -f "$DROP_IN" ]]; then
    echo "==> park native dogfood (shim capture)" >&2
    mv -f "$DROP_IN" "$DROP_BAK"
    systemctl daemon-reload
    systemctl restart fprintd.service
    sleep 1
  fi
}

cleanup() {
  if [[ -n "${MON_PID}" ]]; then
    kill "$MON_PID" 2>/dev/null || true
    wait "$MON_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

sysfs=
for d in /sys/bus/usb/devices/*; do
  if [[ -f "$d/idVendor" && "$(cat "$d/idVendor")" == "$VID" && "$(cat "$d/idProduct")" == "$PID" ]]; then
    sysfs=$d
    break
  fi
done
if [[ -z "$sysfs" ]]; then
  echo "06cb:0123 not on the bus" >&2
  exit 1
fi

BUS="$(cat "$sysfs/busnum")"
DEV="$(cat "$sysfs/devnum")"
DEV3="$(printf '%03d' "$DEV")"
echo on >"$sysfs/power/control"

modprobe usbmon 2>/dev/null || true
MON="/sys/kernel/debug/usb/usbmon/${BUS}t"
if [[ ! -r "$MON" ]]; then
  echo "cannot read $MON — is debugfs mounted / usbmon loaded?" >&2
  exit 1
fi

USER_NAME="${SUDO_USER:-${USER:-rano}}"
# Prefer freshly built tools (fprintd-delete -f) over distro /usr/bin.
export PATH="/usr/local/bin:${PATH}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -x "$REPO_ROOT/target/debug/fprintd-delete" ]]; then
  export PATH="$REPO_ROOT/target/debug:$PATH"
fi

start_mon() {
  local secs="$1"
  echo "capturing bus=$BUS dev=$DEV via $MON → $RAW (${secs}s)" >&2
  timeout "$secs" cat "$MON" >"$RAW" &
  MON_PID=$!
  sleep 0.5
}

case "$ACTION" in
  list)
    start_mon 20
    timeout 8 fprintd-list "$USER_NAME" || true
    ;;
  claim)
    # Host ListEnrolledFingers is store-only. Claim/Release must share one D-Bus
    # connection (busctl-per-call drops the claim when the process exits).
    park_native
    trap 'cleanup; restore_native' EXIT
    start_mon 25
    DEV_PATH=/net/reactivated/Fprint/Device/0
    echo "Claim/Release $DEV_PATH as $USER_NAME (one connection; shim gallery probe)…" >&2
    runuser -u "$USER_NAME" -- python3 - "$DEV_PATH" "$USER_NAME" <<'PY' || true
import sys, time
from gi.repository import Gio, GLib
path, user = sys.argv[1], sys.argv[2]
bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
proxy = Gio.DBusProxy.new_sync(
    bus, Gio.DBusProxyFlags.NONE, None,
    "net.reactivated.Fprint", path, "net.reactivated.Fprint.Device", None,
)
proxy.call_sync("Claim", GLib.Variant("(s)", (user,)), Gio.DBusCallFlags.NONE, -1, None)
time.sleep(2)
proxy.call_sync("Release", None, Gio.DBusCallFlags.NONE, -1, None)
print("claim+release ok", flush=True)
PY
    ;;
  verify)
    start_mon 35
    echo "touch the sensor when prompted…" >&2
    timeout 30 fprintd-verify -f "${FINGER}" "$USER_NAME" || true
    ;;
  identify)
    # Greeter-style VerifyStart("any") — capture 1:N / seed+identify wire.
    park_native
    trap 'cleanup; restore_native' EXIT
    start_mon 45
    echo "identify/any — place an enrolled finger when prompted…" >&2
    timeout 35 fprintd-verify "$USER_NAME" || true
    ;;
  restart)
    start_mon 20
    systemctl daemon-reload 2>/dev/null || true
    systemctl restart fprintd.service || true
    sleep 1
    timeout 8 fprintd-list "$USER_NAME" || true
    ;;
  enroll)
    park_native
    trap 'cleanup; restore_native' EXIT
    start_mon 120
    echo "enroll $FINGER — place/lift finger when prompted (multi-stage)…" >&2
    timeout 100 fprintd-enroll -f "$FINGER" "$USER_NAME" || true
    ;;
  delete)
    park_native
    trap 'cleanup; restore_native' EXIT
    start_mon 40
    echo "delete $FINGER…" >&2
    # DeleteEnrolledFinger for one finger (never delete-all during capture).
    if fprintd-delete --help 2>&1 | grep -q -- '--finger'; then
      timeout 30 fprintd-delete -f "$FINGER" "$USER_NAME" || true
    else
      echo "fprintd-delete lacks --finger; using D-Bus DeleteEnrolledFinger" >&2
      DEV_PATH=/net/reactivated/Fprint/Device/0
      runuser -u "$USER_NAME" -- busctl call net.reactivated.Fprint "$DEV_PATH" \
        net.reactivated.Fprint.Device Claim s "$USER_NAME" || true
      runuser -u "$USER_NAME" -- busctl call net.reactivated.Fprint "$DEV_PATH" \
        net.reactivated.Fprint.Device DeleteEnrolledFinger s "$FINGER" || true
      runuser -u "$USER_NAME" -- busctl call net.reactivated.Fprint "$DEV_PATH" \
        net.reactivated.Fprint.Device Release || true
    fi
    ;;
  *)
    echo "unknown action: $ACTION (list|claim|verify|identify|restart|enroll|delete)" >&2
    exit 1
    ;;
esac

sleep 0.5
cleanup
MON_PID=""

grep -E ":[SI] [BCI][oi]:${DEV3}:| [SC] [BCI][oi]:${DEV3}:" "$RAW" >"$FILT" || \
  grep -E ":${DEV3}:" "$RAW" >"$FILT" || true

# Also copy into the repo fixtures tree when CAPTURE_INSTALL=1 (skip empty captures).
if [[ "${CAPTURE_INSTALL:-}" == "1" ]]; then
  FIX_DIR="$(cd "$(dirname "$0")/.." && pwd)/crates/fprint-backend-native/tests/fixtures/synaptics0123"
  mkdir -p "$FIX_DIR"
  if [[ ! -s "$FILT" ]]; then
    echo "skip install: filtered capture empty (action failed?)" >&2
  else
    install -m644 "$FILT" "$FIX_DIR/${ACTION}.usbmon.txt"
    echo "installed fixture: $FIX_DIR/${ACTION}.usbmon.txt" >&2
  fi
fi

echo "raw lines:     $(wc -l <"$RAW")" >&2
echo "device lines:  $(wc -l <"$FILT")" >&2
echo "filtered: $FILT"

echo "==== OUT/IN payloads (from Submit for OUT, Complete for IN) ====" >&2
awk -v dev="$DEV3" '
  $3 ~ "^S Bo:" dev ":" {
    if (match($0, /= .*/)) {
      p = substr($0, RSTART+2); gsub(/ /, "", p); print "OUT", p
    }
  }
  $3 ~ "^C Bi:" dev ":" {
    if (match($0, /= .*/)) {
      p = substr($0, RSTART+2); gsub(/ /, "", p); print "IN ", p
    }
  }
  $3 ~ "^C Ii:" dev ":" {
    if (match($0, /= .*/)) {
      p = substr($0, RSTART+2); gsub(/ /, "", p); print "IRQ", p
    }
  }
' "$RAW"

#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Exclusive live smoke for the native Synaptics 06cb:0123 driver.
# Builds as the invoking user, then stops fprintd briefly for USB claim.
#
#   sudo ./scripts/live-synaptics-smoke.sh           # bring-up only
#   sudo ./scripts/live-synaptics-smoke.sh verify    # bring-up + verify (place finger)
#
# Log: /tmp/live-synaptics-smoke.log

set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="${1:-bringup}"
LOG="${LIVE_SMOKE_LOG:-/tmp/live-synaptics-smoke.log}"

case "$MODE" in
  bringup)
    TEST_NAME="moc::synaptics::device::tests::live_open_bringup_close_smoke"
    ;;
  verify)
    TEST_NAME="moc::synaptics::device::tests::live_verify_enrolled_finger_smoke"
    ;;
  *)
    echo "usage: $0 [bringup|verify]" >&2
    exit 2
    ;;
esac

# Prefer the real user when invoked via sudo so cargo/target stay user-owned.
BUILD_USER="${SUDO_USER:-$(id -un)}"
if [[ "$(id -u)" -eq 0 && -n "${SUDO_USER:-}" ]]; then
  BUILD_HOME="$(getent passwd "$SUDO_USER" | cut -d: -f6)"
else
  BUILD_HOME="${HOME}"
fi
TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/fprintd-rs-live-${BUILD_USER}}"
export CARGO_TARGET_DIR="$TARGET_DIR"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"

run_as_builder() {
  if [[ "$(id -u)" -eq 0 && -n "${SUDO_USER:-}" ]]; then
    runuser -u "$SUDO_USER" -- env \
      "HOME=$BUILD_HOME" \
      "CARGO_TARGET_DIR=$TARGET_DIR" \
      "CARGO_INCREMENTAL=$CARGO_INCREMENTAL" \
      "PATH=$PATH" \
      "$@"
  else
    "$@"
  fi
}

need_root_for_usb() {
  if [[ "$(id -u)" -ne 0 ]]; then
    echo "need root for exclusive USB (stop fprintd + claim device)" >&2
    echo "re-run: sudo $0 $MODE" >&2
    exit 1
  fi
}

pick_enrolled_print() {
  local root="/var/lib/fprint/${BUILD_USER}"
  local preferred="${FPRINT_LIVE_VERIFY_PRINT:-}"
  if [[ -n "$preferred" && -f "$preferred" ]]; then
    echo "$preferred"
    return
  fi
  if [[ ! -d "$root" ]]; then
    echo "no enrolled prints under $root" >&2
    exit 1
  fi
  # Prefer right-index (7), then right-middle (8), then any single-hex finger file.
  local found=""
  local f
  for f in "$root"/*/*/7 "$root"/*/*/8; do
    if [[ -f "$f" ]]; then
      found="$f"
      break
    fi
  done
  if [[ -z "$found" ]]; then
    found="$(find "$root" -type f -regextype posix-extended -regex '.*/[0-9a-f]$' | head -n1 || true)"
  fi
  if [[ -z "$found" || ! -f "$found" ]]; then
    echo "no FP3 print files under $root" >&2
    exit 1
  fi
  echo "$found"
}

exec > >(tee "$LOG") 2>&1
echo "==> log: $LOG"
echo "==> mode: $MODE"
echo "==> target: $TARGET_DIR"
echo "==> builder: $BUILD_USER"

echo "==> build test binary (as $BUILD_USER)"
cd "$ROOT"
if [[ -d /tmp/fprintd-rs-live && "$(stat -c %U /tmp/fprintd-rs-live 2>/dev/null || true)" == "root" ]]; then
  echo "==> note: ignoring stale root-owned /tmp/fprintd-rs-live"
fi

JSON_OUT="$(mktemp)"
run_as_builder cargo test -p fprint-backend-native --features usb --lib \
  --no-run --message-format=json >"$JSON_OUT"

BIN="$(
  python3 - "$JSON_OUT" <<'PY'
import json, sys
path = None
with open(sys.argv[1]) as f:
    for line in f:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("reason") != "compiler-artifact":
            continue
        target = msg.get("target") or {}
        profile = msg.get("profile") or {}
        if target.get("name") != "fprint_backend_native":
            continue
        if not profile.get("test"):
            continue
        exe = msg.get("executable")
        if exe:
            path = exe
print(path or "")
PY
)"
rm -f "$JSON_OUT"

if [[ -z "$BIN" || ! -x "$BIN" ]]; then
  echo "failed to locate built test binary under $TARGET_DIR" >&2
  exit 1
fi
echo "==> binary: $BIN"

need_root_for_usb

PRINT_PATH=""
if [[ "$MODE" == "verify" ]]; then
  PRINT_PATH="$(pick_enrolled_print)"
  echo "==> enrolled print: $PRINT_PATH"
  export FPRINT_LIVE_VERIFY_PRINT="$PRINT_PATH"
fi

cleanup() {
  systemctl start fprintd.service >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "==> stop fprintd"
systemctl stop fprintd.service
sleep 0.5

echo "==> live $MODE"
if [[ "$MODE" == "verify" ]]; then
  export FPRINT_LIVE_VERIFY=1
  echo "==> place the enrolled finger on the sensor when prompted"
else
  export FPRINT_LIVE_SMOKE=1
fi
"$BIN" --exact --nocapture "$TEST_NAME"

echo "==> restart fprintd"
systemctl start fprintd.service
systemctl is-active fprintd.service
trap - EXIT
echo "OK"
echo "==> full log: $LOG"

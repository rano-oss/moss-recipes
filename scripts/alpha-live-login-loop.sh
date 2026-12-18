#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Alpha live test harness for real login/logout cycles.
# Safety goals:
# - Keep production path on libfprint shim (fprintd-rs daemon default).
# - Never disable password login.
# - Collect enough logs to diagnose greeter/login/fingerprint regressions.
#
# Usage:
#   ./scripts/alpha-live-login-loop.sh [minutes]
# Example:
#   ./scripts/alpha-live-login-loop.sh 15
#
# During the window, perform your normal lock/unlock and login/logout cycles.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WINDOW_MIN="${1:-15}"
if ! [[ "$WINDOW_MIN" =~ ^[0-9]+$ ]] || [[ "$WINDOW_MIN" -lt 1 ]]; then
  echo "window must be a positive integer minutes" >&2
  exit 2
fi

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_DIR="${ALPHA_OUT_DIR:-/tmp/fprint-alpha}"
RUN_DIR="${OUT_DIR}/${STAMP}"
mkdir -p "$RUN_DIR"

LOG_JOURNAL="$RUN_DIR/journal.log"
LOG_SUMMARY="$RUN_DIR/summary.txt"

echo "alpha live run: $RUN_DIR"
echo "window: ${WINDOW_MIN}m"

# Preflight: password fallback stays available via PAM include + sufficient ticket gate.
{
  echo "== preflight =="
  date -u
  echo "fprintd service:"
  systemctl is-active fprintd.service || true
  echo "shim daemon path:"
  systemctl cat fprintd.service 2>/dev/null | rg -n "ExecStart=|Alias=" || true
  echo "fingerprint device list:"
  fprintd-list "${USER}" 2>&1 || true
  echo
  echo "pam snippet check (cosmic-greeter):"
  rg -n "pam_exec|include +system-local-login" "$ROOT/contrib/pam.d/cosmic-greeter" || true
  echo
} | tee "$LOG_SUMMARY"

echo "starting journal capture..."
JCURSOR="$(date +%s)"
timeout "$((WINDOW_MIN * 60))" \
  journalctl -f -o short-precise \
    -u fprintd.service \
    -u fprintd-rs.service \
    -u greetd.service \
    -u cosmic-greeter.service \
    -u systemd-logind.service \
  >"$LOG_JOURNAL" 2>&1 || true

{
  echo
  echo "== post-run =="
  date -u
  echo "fprintd service:"
  systemctl is-active fprintd.service || true
  echo
  echo "journal highlights:"
  rg -n "error|fail|panic|timeout|no-match|match|transport|pam|ticket|faillock" "$LOG_JOURNAL" || true
} | tee -a "$LOG_SUMMARY"

echo "done. logs:"
echo "  $LOG_SUMMARY"
echo "  $LOG_JOURNAL"

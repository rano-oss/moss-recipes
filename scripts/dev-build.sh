#!/usr/bin/env bash
# Build daemon + PAM module against the local moss extract (.deps/sysroot).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=/dev/null
source "$ROOT/.deps/env.sh"
cd "$ROOT"
cargo build -p fprintd -p pam-fprintd "$@"
echo "daemon: $ROOT/target/debug/fprintd"
echo "pam:    $ROOT/target/debug/libpam_fprintd.so  (install as pam_fprintd.so)"

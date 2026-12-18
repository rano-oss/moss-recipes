#!/usr/bin/env bash
# Pack local fprintd-rs working tree for the stone upstream.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
SRC="${FPRINTD_RS_SRC:-/home/rano/Public/fprintd-rs}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$SRC" \
  --exclude=target --exclude=.git --exclude=.deps \
  --exclude='*.stone' --exclude=vendor --exclude=vendor.tar \
  --exclude=fuzz/target --exclude=docker \
  -cf - . | tar -C "$TMP/root" -xf -

# Packaging unit/dbus overrides (stock unit name + Rust ExecStart)
mkdir -p "$TMP/root/_packaging"
install -m644 "$RECIPE_DIR/files/fprintd.service" \
  "$TMP/root/_packaging/fprintd.service"
install -m644 "$RECIPE_DIR/files/net.reactivated.Fprint.service" \
  "$TMP/root/_packaging/net.reactivated.Fprint.service"

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"

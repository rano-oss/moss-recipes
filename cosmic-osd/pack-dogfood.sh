#!/usr/bin/env bash
# Pack local cosmic-osd working tree for the stone upstream.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
SRC="${COSMIC_OSD_SRC:-/home/rano/Public/cosmic-osd}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=heaptrack* --exclude=vendor --exclude=vendor.tar \
  -cf - . | tar -C "$TMP/root" -xf -

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"

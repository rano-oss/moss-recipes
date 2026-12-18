#!/usr/bin/env bash
# Pack local cosmic-settings + nmrs working trees for the stone upstream.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
CS_SRC="${CS_SRC:-/home/rano/Public/cosmic-settings}"
NMRS_SRC="${NMRS_SRC:-/home/rano/Public/nmrs}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$CS_SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=heaptrack* --exclude=vendor --exclude=vendor.tar \
  -cf - . | tar -C "$TMP/root" -xf -

mkdir -p "$TMP/root/_nmrs"
tar -C "$NMRS_SRC" \
  --exclude=target --exclude=.git \
  -cf - . | tar -C "$TMP/root/_nmrs" -xf -

# Crate lives at cosmic-settings/; point path dep at bundled sibling.
sed -i \
  's|nmrs = { path = "../../nmrs", optional = true }|nmrs = { path = "../_nmrs", optional = true }|' \
  "$TMP/root/cosmic-settings/Cargo.toml"

# Refresh lock for the rewritten path so boulder `%cargo_fetch` (--locked) succeeds.
(
  export PKG_CONFIG_PATH="${PKG_CONFIG_PATH:-}"
  cd "$TMP/root"
  cargo update -p nmrs
)

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"

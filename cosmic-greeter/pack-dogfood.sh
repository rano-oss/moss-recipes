#!/usr/bin/env bash
# Pack local cosmic-greeter working tree for the stone upstream.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
SRC="${COSMIC_GREETER_SRC:-/home/rano/Public/cosmic-greeter}"
# PAM ticket stack lives in fprintd-rs contrib; bundle a copy for the greeter recipe.
FPRINTD_RS="${FPRINTD_RS_SRC:-/home/rano/Public/fprintd-rs}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=vendor --exclude=vendor.tar --exclude=.cargo \
  -cf - . | tar -C "$TMP/root" -xf -

# vergen needs git SHA/date; tarball has no .git — bake env for boulder.
{
  echo "export VERGEN_GIT_SHA=$(git -C "$SRC" rev-parse HEAD)"
  echo "export VERGEN_GIT_COMMIT_DATE=$(git -C "$SRC" log -1 --format=%cs)"
} > "$TMP/root/_vergen.env"

# Dual-auth PAM + ticket helper references (ticket binary comes from fprintd package).
mkdir -p "$TMP/root/_fprint_pam"
install -m644 "$FPRINTD_RS/contrib/pam.d/cosmic-greeter" \
  "$TMP/root/_fprint_pam/cosmic-greeter"

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"
